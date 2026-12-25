use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{TryRecvError, channel};
use std::thread;

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::json;
use warframe_core::DataStore;
use warframe_core::web_engine::compare::{compare_rivens, riven_has_stats};
use warframe_core::web_engine::model::{
    BuildAnalysis, BuildResult, ExhaustiveProgress, analyze, context, finish, optimize,
    optimize_default, run_exhaustive_with,
};
use warframe_core::web_engine::{WebCatalog, catalog};

use crate::pages;
use crate::state::{
    BuildForm, BuildOutcome, BuildPageState, Page, RivenForm, RivenPageState, WorkerMsg,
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
    pub show_about: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
struct PersistedState {
    page: Page,
    weapons: pages::weapons::WeaponsPageState,
    build_form: Option<BuildForm>,
    riven_form: Option<RivenForm>,
}

impl WarframeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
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
        let mut app = Self {
            weapons: pages::weapons::WeaponsPageState::new(),
            build: BuildPageState::new(web),
            riven: RivenPageState::new(web),
            data,
            web,
            data_error,
            page: Page::Weapons,
            show_about: false,
        };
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
        }
        app
    }

    fn handle_build_result(&mut self, res: Result<BuildOutcome, String>) {
        self.build.rx = None;
        self.build.loading = false;
        self.build.exhaustive_progress = None;
        match res {
            Ok(r) => {
                self.build.result = Some(r);
                self.build.error = None;
            }
            Err(e) => self.build.error = Some(e),
        }
    }

    fn poll_workers(&mut self) {
        if let Some(rx) = self.build.rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::ExhaustiveProgress(p)) => {
                        if self.build.loading {
                            self.build.exhaustive_progress = Some(p);
                        }
                    }
                    Ok(WorkerMsg::Build(res)) | Ok(WorkerMsg::Exhaustive(res)) => {
                        self.handle_build_result(res);
                        break;
                    }
                    Ok(WorkerMsg::Riven(_)) => {}
                    Err(TryRecvError::Empty) => {
                        self.build.rx = Some(rx);
                        break;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.build.loading = false;
                        self.build.exhaustive_progress = None;
                        self.build.error = Some(
                            "El hilo de cálculo terminó sin devolver resultado. Prueba otra vez."
                                .to_owned(),
                        );
                        break;
                    }
                }
            }
        }
        if let Some(rx) = self.riven.rx.take() {
            loop {
                match rx.try_recv() {
                    Ok(WorkerMsg::Riven(res)) => {
                        self.riven.rx = None;
                        self.riven.loading = false;
                        match res {
                            Ok(r) => {
                                self.riven.result = Some(r);
                                self.riven.error = None;
                            }
                            Err(e) => self.riven.error = Some(e),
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
                        self.riven.error = Some(
                            "El hilo de comparación terminó sin devolver resultado. Prueba otra vez."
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
        self.build.error = None;
        self.build.result = None;
        self.build.exhaustive_progress = None;
        let Some(cat) = self.web else {
            self.build.error =
                Some("El catálogo del motor exacto no está disponible.".to_owned());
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
        let started = std::time::Instant::now();
        self.build.started = Some(started);
        self.build.loading = true;
        self.build.rx = Some(rx);
        self.build.exhaustive = exhaustive;
        let job = move || -> Result<BuildOutcome, String> {
            let (weapon, state) = form.to_web_state(cat, exhaustive, budget)?;
            let bctx = context(cat, &weapon, state.idx, &state);
            let result: BuildResult = if exhaustive {
                // Web `startExhaustive`: heuristic build first, then one-by-one combinations with
                // cancellable progress; the exhaustive info is attached by `finish`.
                let heur = optimize_default(&bctx, &bctx.lib);
                let tx_p = tx_progress.clone();
                let ctx_p = ctx_progress.clone();
                let mut on_progress = move |p: ExhaustiveProgress| {
                    let _ = tx_p.send(WorkerMsg::ExhaustiveProgress(p));
                    ctx_p.request_repaint();
                };
                let never_cancel = || false;
                let (mods, info) = run_exhaustive_with(
                    &bctx,
                    &heur,
                    state.budget,
                    &mut on_progress,
                    &never_cancel,
                );
                finish(cat, &bctx, &mods, Some(info))
            } else {
                let mut env = json!({});
                let chosen = optimize(&bctx, &bctx.lib, &mut env, false);
                finish(cat, &bctx, &chosen, None)
            };
            // `fast` only trims the final Monte Carlo run count; the optimizer itself is the exact
            // standard (non-thorough) web flow.
            let runs = if fast { Some(24) } else { None };
            let analysis: BuildAnalysis = analyze(&result, None, runs, None);
            Ok(BuildOutcome { result, analysis })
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
        let Some(cat) = self.web else {
            self.riven.error =
                Some("El catálogo del motor exacto no está disponible.".to_owned());
            return;
        };
        let form = self.riven.form.clone();
        let (weapon, base, a, b) = match form.to_web_compare(cat) {
            Ok(v) => v,
            Err(e) => {
                self.riven.error = Some(e);
                return;
            }
        };
        // Same validation as the web `rivenHasStats`: at least one non-zero RV field.
        if !riven_has_stats(&a) || !riven_has_stats(&b) {
            self.riven.error =
                Some("Cada Riven necesita al menos una estadística distinta de cero.".to_owned());
            return;
        }
        let (tx, rx) = channel();
        let ctx_worker = ctx.clone();
        self.riven.started = Some(std::time::Instant::now());
        self.riven.loading = true;
        self.riven.rx = Some(rx);
        let job = move || -> Result<warframe_core::web_engine::compare::CompareResult, String> {
            compare_rivens(cat, &weapon, &base, &a, &b)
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

    pub fn elapsed_secs(&self, started: Option<std::time::Instant>) -> f64 {
        started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0)
    }

    fn persisted(&self) -> PersistedState {
        PersistedState {
            page: self.page,
            weapons: self.weapons.clone(),
            build_form: Some(self.build.form.clone()),
            riven_form: Some(self.riven.form.clone()),
        }
    }
}

impl eframe::App for WarframeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_workers();
        let loading = self.build.loading || self.riven.loading;
        if loading {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(80));
        }

        egui::Panel::top("top_nav").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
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
                ui.separator();
                for page in [
                    Page::Home,
                    Page::Weapons,
                    Page::Build,
                    Page::Riven,
                    Page::Library,
                    Page::Info,
                    Page::Changelog,
                ] {
                    if ui
                        .selectable_label(self.page == page, page.label())
                        .clicked()
                    {
                        self.page = page;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Acerca de").clicked() {
                        self.show_about = true;
                    }
                    ui.label(
                        egui::RichText::new(format!("v{}", env!("CARGO_PKG_VERSION")))
                            .size(11.0)
                            .color(crate::theme::MUTED),
                    );
                });
            });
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
                                + self.data.melee.len(),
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
                        egui::RichText::new("Datos wiki: 21-dic-2026 · cálculo local")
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

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.persisted());
    }
}
