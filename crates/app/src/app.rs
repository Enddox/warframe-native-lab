use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui;
use serde::{Deserialize, Serialize};
use warframe_core::DataStore;
use warframe_core::optimize::{OptimizeResult, exhaustive_search, optimize};

use crate::pages;
use crate::state::{
    BuildForm, BuildPageState, Page, RivenForm, RivenPageState, WorkerMsg, arcane_by_name,
    fixed_mods, make_optimize_config, weapon_arcane_names,
};
use crate::theme;

pub struct WarframeApp {
    pub data: Arc<DataStore>,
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
        let (data, data_error) = match DataStore::load_embedded() {
            Ok(d) => (Arc::new(d), None),
            Err(e) => (Arc::new(DataStore::empty()), Some(e)),
        };
        let mut app = Self {
            weapons: pages::weapons::WeaponsPageState::new(),
            build: BuildPageState::new(&data),
            riven: RivenPageState::new(&data),
            data,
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
                app.build.form.ensure_weapon(&app.data);
                app.build.result = None;
            }
            if let Some(form) = saved.riven_form {
                app.riven.form = form;
                app.riven.form.ensure_weapon(&app.data);
                app.riven.result = None;
            }
        }
        app
    }

    fn poll_workers(&mut self) {
        // Build/exhaustive worker
        if self.build.rx.is_some() {
            let msg = self.build.rx.as_ref().map(Receiver::try_recv);
            match msg {
                Some(Ok(WorkerMsg::Build(res))) | Some(Ok(WorkerMsg::Exhaustive(res))) => {
                    self.build.rx = None;
                    self.build.loading = false;
                    match res {
                        Ok(r) => {
                            self.build.result = Some(r);
                            self.build.error = None;
                        }
                        Err(e) => self.build.error = Some(e),
                    }
                }
                Some(Err(TryRecvError::Empty)) => {}
                Some(Err(TryRecvError::Disconnected)) => {
                    self.build.rx = None;
                    self.build.loading = false;
                    self.build.error = Some(
                        "El hilo de cálculo terminó sin devolver resultado. Prueba otra vez."
                            .to_owned(),
                    );
                }
                Some(Ok(WorkerMsg::Riven(_))) => {}
                None => {}
            }
        }
        // Riven compare worker
        if self.riven.rx.is_some() {
            let msg = self.riven.rx.as_ref().map(Receiver::try_recv);
            match msg {
                Some(Ok(WorkerMsg::Riven(res))) => {
                    self.riven.rx = None;
                    self.riven.loading = false;
                    match res {
                        Ok(r) => {
                            self.riven.result = Some(r);
                            self.riven.error = None;
                        }
                        Err(e) => self.riven.error = Some(e),
                    }
                }
                Some(Err(TryRecvError::Empty)) => {}
                Some(Err(TryRecvError::Disconnected)) => {
                    self.riven.rx = None;
                    self.riven.loading = false;
                    self.riven.error = Some(
                        "El hilo de comparación terminó sin devolver resultado. Prueba otra vez."
                            .to_owned(),
                    );
                }
                Some(Ok(_)) => {}
                None => {}
            }
        }
        if self.build.loading || self.riven.loading {
            // Workers request a repaint when they finish; this keeps spinners and elapsed timers alive.
        }
    }

    pub fn start_build(&mut self, ctx: &egui::Context, exhaustive: bool) {
        if self.build.loading {
            return;
        }
        self.build.error = None;
        self.build.result = None;
        self.build.loading_label = if exhaustive {
            "Búsqueda exhaustiva y simulación…".to_owned()
        } else {
            "Optimizando build y ejecutando simulación…".to_owned()
        };
        let data = self.data.clone();
        let form = self.build.form.clone();
        let fast = self.build.fast;
        let budget = self.build.exhaustive_budget;
        let (tx, rx) = channel();
        let ctx_worker = ctx.clone();
        let started = std::time::Instant::now();
        self.build.started = Some(started);
        self.build.loading = true;
        self.build.rx = Some(rx);
        self.build.exhaustive = exhaustive;
        let job = move || -> Result<OptimizeResult, String> {
            let weapon = data
                .weapon(form.weapon_slot, &form.weapon_name)
                .cloned()
                .ok_or_else(|| "Selecciona un arma válida.".to_owned())?;
            let attack_idx = form
                .attack_index
                .min(weapon.entries.len().saturating_sub(1));
            let enemy = form.enemy_stats(&data);
            let opts = form.build_options(&data, &enemy);
            let fixed = fixed_mods(&data, &weapon, attack_idx, &form);
            let arcane = arcane_by_name(&data, &form.arcane_name).filter(|a| {
                weapon_arcane_names(&data, &weapon)
                    .iter()
                    .any(|n| n == &a.name)
            });
            let cfg = make_optimize_config(fast);
            if exhaustive {
                Ok(exhaustive_search(
                    &data, &weapon, attack_idx, &enemy, &opts, arcane, &fixed, budget,
                ))
            } else {
                Ok(optimize(
                    &data, &weapon, attack_idx, &enemy, &opts, arcane, &fixed, &cfg,
                ))
            }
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
        if !self.riven.form.a.has_stats() || !self.riven.form.b.has_stats() {
            self.riven.error =
                Some("Cada Riven necesita al menos una estadística distinta de cero.".to_owned());
            return;
        }
        let data = self.data.clone();
        let form = self.riven.form.clone();
        let (tx, rx) = channel();
        let ctx_worker = ctx.clone();
        self.riven.started = Some(std::time::Instant::now());
        self.riven.loading = true;
        self.riven.rx = Some(rx);
        let job = move || -> Result<(OptimizeResult, OptimizeResult), String> {
            let weapon = data
                .weapon(form.weapon_slot, &form.weapon_name)
                .cloned()
                .ok_or_else(|| "Selecciona un arma válida.".to_owned())?;
            let attack_idx = form
                .attack_index
                .min(weapon.entries.len().saturating_sub(1));
            let enemy = form.enemy_stats(&data);
            let opts = form.build_options(&data, &enemy);
            let arcane = arcane_by_name(&data, &form.arcane_name).filter(|a| {
                weapon_arcane_names(&data, &weapon)
                    .iter()
                    .any(|n| n == &a.name)
            });
            let cfg = make_optimize_config(false);
            let a_mods = vec![form.a.to_mod(weapon.slot)];
            let b_mods = vec![form.b.to_mod(weapon.slot)];
            let a = optimize(
                &data, &weapon, attack_idx, &enemy, &opts, arcane, &a_mods, &cfg,
            );
            let b = optimize(
                &data, &weapon, attack_idx, &enemy, &opts, arcane, &b_mods, &cfg,
            );
            Ok((a, b))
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
                            "{} armas · {} mods · {} arcanos · {} enemigos · motor Rust nativo",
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
                        "El motor es una implementación nativa inspirada en el modelo verificado \
                         de la web; algunas mecánicas avanzadas se aproximan (ver pestaña Info).",
                    );
                });
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, &self.persisted());
    }
}
