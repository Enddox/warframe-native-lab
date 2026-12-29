use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{TryRecvError, channel};
use std::thread;

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::json;
use warframe_core::DataStore;
use warframe_core::riven_ranking::{RankingProgress, rank_riven_stats_live};
use warframe_core::web_engine::combat::fight_sim;
use warframe_core::web_engine::compare::{compare_rivens_with_live, riven_has_stats};
use warframe_core::web_engine::marginal::{
    MarginalEstimate, MarginalProgress, MarginalStudyOptions, run_marginal_study_exact,
};
use warframe_core::web_engine::{WebCatalog, catalog};

use crate::pages;
use crate::state::{
    BuildForm, BuildOutcome, BuildPageState, Page, RankingForm, RankingPageState, RivenForm,
    RivenPageState, WorkerMsg, marginal_plan, next_fight_seed, run_build_job,
};
use crate::theme;

pub struct WarframeApp {
    pub data: Arc<DataStore>,
    /// Exact web-engine catalog (weapons, mods, arcanes, enemies, Incarnon).
    pub web: Option<&'static WebCatalog>,
    pub data_error: Option<String>,
    pub page: Page,
    pub weapons: pages::weapons::WeaponsPageState,
    pub build: BuildPageState,
    pub riven: RivenPageState,
    pub ranking: RankingPageState,
    pub show_about: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct PersistedState {
    page: Page,
    weapons: pages::weapons::WeaponsPageState,
    build_form: Option<BuildForm>,
    riven_form: Option<RivenForm>,
    ranking_form: Option<RankingForm>,
}

impl WarframeApp {
    /// Builds the app state without touching eframe storage (used by `new` and by UI tests).
    fn load() -> Self {
        let (data, mut data_error) = match DataStore::load_embedded() {
            Ok(d) => (Arc::new(d), None),
            Err(e) => (Arc::new(DataStore::empty()), Some(e)),
        };
        let web = match catalog() {
            Ok(c) => Some(c),
            Err(e) => {
                if data_error.is_none() {
                    data_error = Some(format!("Catálogo del motor exacto: {e}"));
                }
                None
            }
        };
        Self {
            weapons: pages::weapons::WeaponsPageState::new(),
            build: BuildPageState::new(web),
            riven: RivenPageState::new(web),
            ranking: RankingPageState::new(web),
            data,
            web,
            data_error,
            page: Page::Weapons,
            show_about: false,
        }
    }

    /// Detached constructor for tests: default page/states, embedded data and catalog, no storage.
    pub fn new_detached() -> Self {
        Self::load()
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        // Optional zoom for accessibility / manual visual checks (e.g. WARFRAME_NATIVE_ZOOM=1.5).
        if let Some(z) = std::env::var("WARFRAME_NATIVE_ZOOM")
            .ok()
            .and_then(|raw| raw.trim().parse::<f32>().ok())
            && z.is_finite()
            && (0.5..=3.0).contains(&z)
        {
            cc.egui_ctx.set_zoom_factor(z);
        }
        let mut app = Self::load();
        if let Some(saved) = cc
            .storage
            .and_then(|storage| eframe::get_value::<PersistedState>(storage, eframe::APP_KEY))
        {
            app.page = saved.page;
            app.weapons = saved.weapons;
            if let Some(form) = saved.build_form {
                app.build.form = form;
                if let Some(cat) = app.web {
                    app.build.form.ensure_weapon(cat);
                }
                app.build.result = None;
            }
            if let Some(form) = saved.riven_form {
                app.riven.form = form;
                if let Some(cat) = app.web {
                    app.riven.form.ensure_weapon(cat);
                }
                app.riven.result = None;
            }
            if let Some(form) = saved.ranking_form {
                app.ranking.form = form;
                if let Some(cat) = app.web {
                    app.ranking.form.ensure_weapon(cat);
                }
                app.ranking.report = None;
            }
        }
        app
    }

    fn handle_build_result(&mut self, ctx: &egui::Context, res: Result<BuildOutcome, String>) {
        self.build.rx = None;
        self.build.loading = false;
        self.build.exhaustive_progress = None;
        match res {
            Ok(r) => {
                self.build.live = None;
                self.build.partial = false;
                // Auto modes persist the chosen arcane / progenitor in the form so the selectors
                // show the effective choice (web calls `setState(working)`). Manual arcane
                // conditions are only overwritten by the auto-mode condition state when Auto
                // arcanes is on; the result keeps its own `effective` state for the marginals.
                if r.effective.auto_arc {
                    self.build.form.arcane_name = r.effective.arc.clone();
                    self.build.form.arc_state = r.effective.arc_state.clone();
                }
                if r.effective.auto_elem {
                    self.build.form.progenitor = r.effective.elem_bonus.clone();
                }
                self.build.pending = false;
                self.build.result = Some(r);
                self.build.error = None;
                self.start_marginal(ctx);
            }
            Err(e) => {
                self.build.error = Some(e);
                self.build.partial = self.build.live.is_some();
                self.build.marginal.clear();
                self.build.marginal_running = false;
                self.build.marginal_progress = None;
            }
        }
    }

    /// Stops a running marginal study (it checks the flag between runs).
    fn cancel_marginal(&mut self) {
        if let Some(c) = self.build.marginal_cancel.take() {
            c.store(true, Ordering::Relaxed);
        }
        self.build.marginal_rx = None;
        self.build.marginal_running = false;
        self.build.marginal_progress = None;
    }

    fn cancel_fight(&mut self) {
        self.build.fight_rx = None;
        self.build.fight_running = false;
    }

    /// Paired `% DPS` marginal study for the current result (web `BuildResultView` effect).
    pub fn start_marginal(&mut self, ctx: &egui::Context) {
        self.cancel_marginal();
        let Some(outcome) = self.build.result.clone() else {
            return;
        };
        let Some(cat) = self.web else {
            self.build.marginal.clear();
            self.build.marginal_running = false;
            return;
        };
        let token = self.build.result_token;
        self.build.marginal.clear();
        self.build.marginal_progress = None;
        let (horizon, eval_env, variants) = marginal_plan(cat, &outcome);
        self.build.marginal_horizon = horizon;
        if variants.is_empty() {
            self.build.marginal_running = false;
            return;
        }
        self.build.marginal_running = true;
        let cancel = Arc::new(AtomicBool::new(false));
        self.build.marginal_cancel = Some(cancel.clone());
        let (tx, rx) = channel();
        self.build.marginal_rx = Some(rx);
        let ctx_worker = ctx.clone();
        let result = outcome.result;
        thread::spawn(move || {
            let mut opts =
                MarginalStudyOptions::new(&result.built.cfg, &result.enemy, horizon, variants);
            opts.env = Some(&eval_env);
            opts.warmup_kills = Some(5.0);
            opts.initial_runs = Some(48.0);
            opts.batch_runs = Some(24.0);
            opts.max_runs = Some(192.0);
            opts.seed = Some(1);
            opts.abs_tol = Some(0.5);
            opts.rel_tol = Some(0.02);
            let cancel_c = cancel.clone();
            let is_cancelled = move || cancel_c.load(Ordering::Relaxed);
            let tx_progress = tx.clone();
            let ctx_progress = ctx_worker.clone();
            let mut on_progress = move |data: &BTreeMap<String, MarginalEstimate>,
                                        _p: MarginalProgress| {
                let _ = tx_progress.send(WorkerMsg::Marginal {
                    token,
                    data: data.clone(),
                    horizon,
                    running: true,
                });
                ctx_progress.request_repaint();
            };
            let study = catch_unwind(AssertUnwindSafe(|| {
                run_marginal_study_exact(&opts, is_cancelled, &mut on_progress)
            }));
            if let Ok(Some(data)) = study {
                let _ = tx.send(WorkerMsg::Marginal {
                    token,
                    data,
                    horizon,
                    running: false,
                });
            }
            ctx_worker.request_repaint();
        });
    }

    /// Re-runs the Fight sim panel with the next seed in a worker thread.
    pub fn start_fight_again(&mut self, ctx: &egui::Context) {
        if self.build.fight_running {
            return;
        }
        let Some(outcome) = self.build.result.clone() else {
            return;
        };
        let token = self.build.result_token;
        let seed = next_fight_seed(outcome.fight_seed);
        let t = if outcome.result.t != 0.0 {
            outcome.result.t
        } else {
            60.0
        };
        let runs = if t >= 120.0 { 60 } else { 120 };
        let shield_mech = outcome.result.shield_mech;
        let cfg = outcome.result.built.cfg.clone();
        let enemy = outcome.result.enemy.clone();
        let (tx, rx) = channel();
        self.build.fight_running = true;
        self.build.fight_rx = Some(rx);
        let ctx_worker = ctx.clone();
        thread::spawn(move || {
            let env = json!({"T": t, "shieldMech": shield_mech});
            let start = std::time::Instant::now();
            let res = catch_unwind(AssertUnwindSafe(|| {
                fight_sim(&cfg, &enemy, &env, runs, seed)
            }));
            if let Ok(sim) = res {
                let ms = start.elapsed().as_secs_f64() * 1000.0;
                let _ = tx.send(WorkerMsg::Fight {
                    token,
                    seed,
                    result: sim,
                    ms,
                });
            }
            ctx_worker.request_repaint();
        });
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        if let Some(rx) = self.build.rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::ExhaustiveProgress(p)) => {
                        if self.build.loading {
                            self.build.exhaustive_progress = Some(p);
                        }
                    }
                    Ok(WorkerMsg::BuildLive(l)) => {
                        if self.build.loading {
                            self.build.live = Some(l);
                        }
                    }
                    Ok(WorkerMsg::Build(res)) | Ok(WorkerMsg::Exhaustive(res)) => {
                        self.handle_build_result(ctx, res);
                        break;
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => {
                        self.build.rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.build.loading = false;
                        self.build.exhaustive_progress = None;
                        self.build.partial = self.build.live.is_some();
                        self.build.error = Some(
                            "El hilo de cálculo terminó sin devolver resultado. Prueba otra vez."
                                .to_owned(),
                        );
                        break;
                    }
                }
            }
        }
        if let Some(rx) = self.build.marginal_rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::Marginal {
                        token,
                        data,
                        horizon,
                        running,
                    }) => {
                        if token == self.build.result_token {
                            self.build.marginal = data;
                            self.build.marginal_horizon = horizon;
                            self.build.marginal_running = running;
                            if !running {
                                self.build.marginal_progress = None;
                                self.build.marginal_cancel = None;
                            }
                        }
                        if !running {
                            break;
                        }
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => {
                        self.build.marginal_rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.build.marginal_running = false;
                        break;
                    }
                }
            }
        }
        if let Some(rx) = self.build.fight_rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::Fight {
                        token,
                        seed,
                        result,
                        ms,
                    }) => {
                        if token == self.build.result_token {
                            if let Some(outcome) = self.build.result.as_mut() {
                                outcome.fight = result;
                                outcome.fight_seed = seed;
                                outcome.fight_ms = ms;
                            }
                        }
                        self.build.fight_running = false;
                        break;
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => {
                        self.build.fight_rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.build.fight_running = false;
                        break;
                    }
                }
            }
        }
        if let Some(rx) = self.riven.rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::RivenLive(l)) => {
                        if self.riven.loading {
                            self.riven.live = Some(l);
                        }
                    }
                    Ok(WorkerMsg::Riven(res)) => {
                        self.riven.rx = None;
                        self.riven.loading = false;
                        match res {
                            Ok(r) => {
                                self.riven.result = Some(r);
                                self.riven.error = None;
                                self.riven.live = None;
                                self.riven.partial = false;
                            }
                            Err(e) => {
                                self.riven.error = Some(e);
                                self.riven.partial = self.riven.live.is_some();
                            }
                        }
                        break;
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => {
                        self.riven.rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.riven.rx = None;
                        self.riven.loading = false;
                        self.riven.partial = self.riven.live.is_some();
                        self.riven.error = Some(
                            "El hilo de comparación terminó sin devolver resultado. Prueba otra vez."
                                .to_owned(),
                        );
                        break;
                    }
                }
            }
        }
        if let Some(rx) = self.ranking.rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::RankingProgress(p)) => {
                        if self.ranking.loading {
                            self.ranking.progress = Some(p);
                        }
                    }
                    Ok(WorkerMsg::RankingLive(l)) => {
                        if self.ranking.loading {
                            self.ranking.live = Some(l);
                        }
                    }
                    Ok(WorkerMsg::Ranking(res)) => {
                        self.ranking.rx = None;
                        self.ranking.loading = false;
                        self.ranking.progress = None;
                        self.ranking.cancel = None;
                        match res {
                            Ok(Some(r)) => {
                                self.ranking.report = Some(r);
                                self.ranking.error = None;
                                self.ranking.live = None;
                                self.ranking.partial = false;
                            }
                            Ok(None) => {
                                // Cancelled: keep the last live snapshot labeled as partial.
                                self.ranking.partial = self.ranking.live.is_some();
                            }
                            Err(e) => {
                                self.ranking.error = Some(e);
                                self.ranking.partial = self.ranking.live.is_some();
                            }
                        }
                        break;
                    }
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => {
                        self.ranking.rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.ranking.rx = None;
                        self.ranking.loading = false;
                        self.ranking.progress = None;
                        self.ranking.cancel = None;
                        self.ranking.partial = self.ranking.live.is_some();
                        self.ranking.error = Some(
                            "El hilo del ranking terminó sin devolver resultado. Prueba otra vez."
                                .to_owned(),
                        );
                        break;
                    }
                }
            }
        }
    }

    pub fn start_build(&mut self, ctx: &egui::Context, exhaustive: bool) {
        if self.build.loading {
            return;
        }
        self.cancel_marginal();
        self.cancel_fight();
        self.build.marginal.clear();
        self.build.marginal_progress = None;
        self.build.result_token = self.build.result_token.wrapping_add(1);
        self.build.error = None;
        self.build.result = None;
        self.build.exhaustive_progress = None;
        self.build.live = None;
        self.build.partial = false;
        let Some(cat) = self.web else {
            self.build.error = Some("El catálogo del motor exacto no está disponible.".to_owned());
            return;
        };
        self.build.loading_label = if exhaustive {
            "Búsqueda exhaustiva y simulación exacta…".to_owned()
        } else {
            "Optimizando build y ejecutando simulación exacta…".to_owned()
        };
        let form = self.build.form.clone();
        let fast = self.build.fast;
        let budget = self.build.exhaustive_budget;
        let (tx, rx) = channel();
        let ctx_worker = ctx.clone();
        let tx_progress = tx.clone();
        let ctx_progress = ctx.clone();
        let tx_live = tx.clone();
        let ctx_live = ctx.clone();
        let started = std::time::Instant::now();
        self.build.started = Some(started);
        self.build.loading = true;
        self.build.rx = Some(rx);
        self.build.exhaustive = exhaustive;
        let job = move || -> Result<BuildOutcome, String> {
            let mut on_progress = move |p: warframe_core::web_engine::model::ExhaustiveProgress| {
                let _ = tx_progress.send(WorkerMsg::ExhaustiveProgress(p));
                ctx_progress.request_repaint();
            };
            // Max ~5 live updates/s (phase/current-candidate text included); non-provisional
            // final phase snapshots always pass.
            let mut last_live: Option<std::time::Instant> = None;
            let mut on_live = move |snapshot: crate::state::BuildLive| {
                let force = !snapshot.provisional;
                let now = std::time::Instant::now();
                let due = last_live
                    .map(|t| now.duration_since(t).as_millis() >= 200)
                    .unwrap_or(true);
                if !force && !due {
                    return;
                }
                last_live = Some(now);
                let _ = tx_live.send(WorkerMsg::BuildLive(snapshot));
                ctx_live.request_repaint();
            };
            run_build_job(
                cat,
                &form,
                exhaustive,
                budget,
                fast,
                &mut on_progress,
                &mut on_live,
            )
        };
        thread::spawn(move || {
            let res = catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| {
                Err(
                    "El cálculo falló inesperadamente. Revisa los parámetros e inténtalo de nuevo."
                        .to_owned(),
                )
            });
            let msg = if exhaustive {
                WorkerMsg::Exhaustive(res)
            } else {
                WorkerMsg::Build(res)
            };
            let _ = tx.send(msg);
            ctx_worker.request_repaint();
        });
    }

    pub fn start_riven_compare(&mut self, ctx: &egui::Context) {
        if self.riven.loading {
            return;
        }
        self.riven.error = None;
        self.riven.result = None;
        self.riven.live = None;
        self.riven.partial = false;
        let Some(cat) = self.web else {
            self.riven.error = Some("El catálogo del motor exacto no está disponible.".to_owned());
            ctx.request_repaint();
            return;
        };
        let form = self.riven.form.clone();
        let (weapon, base, a, b) = match form.to_web_compare(cat) {
            Ok(v) => v,
            Err(e) => {
                self.riven.error = Some(e);
                ctx.request_repaint();
                return;
            }
        };
        // Same validation as the web `rivenHasStats`: at least one non-zero RV field.
        if !riven_has_stats(&a) || !riven_has_stats(&b) {
            self.riven.error =
                Some("Cada Riven necesita al menos una estadística distinta de cero.".to_owned());
            ctx.request_repaint();
            return;
        }
        let (tx, rx) = channel();
        let ctx_worker = ctx.clone();
        let tx_live = tx.clone();
        let ctx_live = ctx.clone();
        self.riven.started = Some(std::time::Instant::now());
        self.riven.loading = true;
        self.riven.rx = Some(rx);
        let job = move || -> Result<warframe_core::web_engine::compare::CompareResult, String> {
            let tx_live = Mutex::new(tx_live);
            let last_live = Mutex::new(None::<std::time::Instant>);
            let last_phase = Mutex::new(None::<&'static str>);
            let on_live = move |snap: warframe_core::web_engine::compare::CompareLive| {
                let now = std::time::Instant::now();
                let phase_changed = match last_phase.lock() {
                    Ok(mut p) => {
                        let changed = *p != Some(snap.phase);
                        *p = Some(snap.phase);
                        changed
                    }
                    Err(_) => false,
                };
                if !phase_changed {
                    let mut last = match last_live.lock() {
                        Ok(g) => g,
                        Err(_) => return,
                    };
                    if let Some(t) = *last {
                        if now.duration_since(t).as_millis() < 200 {
                            return;
                        }
                    }
                    *last = Some(now);
                } else if let Ok(mut last) = last_live.lock() {
                    *last = Some(now);
                }
                if let Ok(tx) = tx_live.lock() {
                    let _ = tx.send(WorkerMsg::RivenLive(snap));
                }
                ctx_live.request_repaint();
            };
            compare_rivens_with_live(cat, &weapon, &base, &a, &b, &on_live)
        };
        thread::spawn(move || {
            let res = catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| {
                Err(
                    "La comparación falló inesperadamente. Revisa los Rivens e inténtalo de nuevo."
                        .to_owned(),
                )
            });
            let _ = tx.send(WorkerMsg::Riven(res));
            ctx_worker.request_repaint();
        });
    }

    pub fn start_riven_ranking(&mut self, ctx: &egui::Context) {
        if self.ranking.loading {
            return;
        }
        self.ranking.error = None;
        self.ranking.report = None;
        self.ranking.progress = None;
        self.ranking.live = None;
        self.ranking.partial = false;
        let Some(cat) = self.web else {
            self.ranking.error =
                Some("El catálogo del motor exacto no está disponible.".to_owned());
            ctx.request_repaint();
            return;
        };
        let mode = self.ranking.form.mode;
        let state = match self.ranking.form.to_ranking_state(cat) {
            Ok((_, st)) => st,
            Err(e) => {
                self.ranking.error = Some(e);
                ctx.request_repaint();
                return;
            }
        };
        let (tx, rx) = channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        let tx_progress = Mutex::new(tx.clone());
        let progress_ctx = ctx.clone();
        let on_progress = move |p: RankingProgress| {
            if let Ok(tx) = tx_progress.lock() {
                let _ = tx.send(WorkerMsg::RankingProgress(p));
            }
            progress_ctx.request_repaint();
        };
        let tx_live = Mutex::new(tx.clone());
        let live_ctx = ctx.clone();
        let on_live = move |l: warframe_core::riven_ranking::RankingLive| {
            if let Ok(tx) = tx_live.lock() {
                let _ = tx.send(WorkerMsg::RankingLive(l));
            }
            live_ctx.request_repaint();
        };
        self.ranking.started = Some(std::time::Instant::now());
        self.ranking.loading = true;
        self.ranking.rx = Some(rx);
        self.ranking.cancel = Some(cancel);
        let ctx_worker = ctx.clone();
        let job = move || {
            let cancelled = move || cancel_worker.load(Ordering::Relaxed);
            rank_riven_stats_live(cat, &state, mode, &on_progress, &on_live, &cancelled)
        };
        thread::spawn(move || {
            let res = catch_unwind(AssertUnwindSafe(job)).unwrap_or_else(|_| {
                Err("El ranking de Rivens falló inesperadamente. Prueba otra vez.".to_owned())
            });
            let _ = tx.send(WorkerMsg::Ranking(res));
            ctx_worker.request_repaint();
        });
    }

    pub fn cancel_riven_ranking(&mut self) {
        if let Some(cancel) = &self.ranking.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn elapsed_secs(&self, started: Option<std::time::Instant>) -> f64 {
        started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0)
    }

    fn persisted(&self) -> PersistedState {
        PersistedState {
            page: self.page,
            weapons: self.weapons.clone(),
            build_form: Some(self.build.form.clone()),
            riven_form: Some(self.riven.form.clone()),
            ranking_form: Some(self.ranking.form.clone()),
        }
    }
}

impl WarframeApp {
    /// Draws the whole app (top nav, current page, status bar and About modal).
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.poll_workers(ui.ctx());
        let loading = self.build.loading || self.riven.loading || self.ranking.loading;
        if loading || self.build.marginal_running || self.build.fight_running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }

        egui::Panel::top("top_nav").show(ui, |ui| {
            ui.add_space(4.0);
            // One row on wide windows; on narrow windows / high zoom the tabs wrap to a second row
            // so none of them get clipped or overlap the "Acerca de" button.
            if ui.available_width() >= 1120.0 {
                ui.horizontal(|ui| {
                    nav_brand(ui);
                    ui.separator();
                    nav_tabs(ui, &mut self.page);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        nav_about(ui, &mut self.show_about);
                    });
                });
            } else {
                ui.horizontal(|ui| {
                    nav_brand(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        nav_about(ui, &mut self.show_about);
                    });
                });
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    nav_tabs(ui, &mut self.page);
                });
            }
            ui.add_space(2.0);
        });

        egui::Panel::bottom("status_bar").show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(err) = &self.data_error {
                    ui.colored_label(ui.visuals().error_fg_color, format!("Datos: {err}"));
                } else {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} armas · {} mods · {} arcanos · {} enemigos · motor exacto Rust nativo",
                            self.data.primary.len()
                                + self.data.secondary.len()
                                + self.data.melee.len()
                                + self.data.robotic.len(),
                            self.data.mods.all.len(),
                            self.data.arcanes.len(),
                            self.data.enemies.len()
                        ))
                        .size(11.5)
                        .color(crate::theme::MUTED),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new("Datos armas: 27-dic-2026 · cálculo local")
                            .size(11.0)
                            .color(crate::theme::MUTED),
                    );
                });
            });
        });

        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(err) = &self.data_error {
                ui.add_space(24.0);
                ui.heading("No se pudieron cargar los datos integrados");
                ui.colored_label(ui.visuals().error_fg_color, err);
                ui.label(
                    "Reinstala la aplicación o vuelve a compilar con los archivos de assets/data.",
                );
                return;
            }
            match self.page {
                Page::Home => pages::home::show(self, ui),
                Page::Weapons => pages::weapons::show(self, ui),
                Page::Build => pages::build::show(self, ui),
                Page::Riven => pages::riven::show(self, ui),
                Page::RivenRanking => pages::riven_ranking::show(self, ui),
                Page::Library => pages::library::show(self, ui),
                Page::Info => pages::info::show(self, ui),
                Page::Changelog => pages::changelog::show(self, ui),
            }
        });

        if self.show_about {
            egui::Window::new("Acerca de Warframe Native Lab")
                .id(egui::Id::new("about_window"))
                .open(&mut self.show_about)
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.heading("Warframe Native Lab");
                    ui.label(format!("Versión {}", env!("CARGO_PKG_VERSION")));
                    ui.add_space(6.0);
                    ui.label(
                        "Aplicación de escritorio 100% Rust (egui/eframe) para consultar armas, \
                         optimizar builds y comparar Rivens con un motor de daño local.",
                    );
                    ui.add_space(6.0);
                    ui.label(
                        "Build y Comparador de Rivens usan el port nativo exacto del motor de la \
                         web (analítico, eventos deterministas, fightSim Monte Carlo, optimizador, \
                         marginales y búsqueda exhaustiva). Las mecánicas no modeladas se detallan \
                         en la pestaña Info.",
                    );
                });
        }
    }
}

fn nav_brand(ui: &mut egui::Ui) {
    ui.label(
        egui::RichText::new("WARFRAME")
            .size(20.0)
            .strong()
            .color(egui::Color32::from_rgb(255, 81, 81)),
    );
    ui.label(
        egui::RichText::new("NATIVE LAB")
            .size(12.0)
            .strong()
            .color(egui::Color32::from_rgb(221, 197, 125)),
    );
}

fn nav_tabs(ui: &mut egui::Ui, current: &mut Page) {
    for page in [
        Page::Home,
        Page::Weapons,
        Page::Build,
        Page::Riven,
        Page::RivenRanking,
        Page::Library,
        Page::Info,
        Page::Changelog,
    ] {
        if ui
            .selectable_label(*current == page, page.label())
            .clicked()
        {
            *current = page;
        }
    }
}

fn nav_about(ui: &mut egui::Ui, show_about: &mut bool) {
    if ui.button("Acerca de").clicked() {
        *show_about = true;
    }
    ui.label(
        egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
            .size(11.0)
            .color(crate::theme::MUTED),
    );
}

impl eframe::App for WarframeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.persisted());
    }
}
