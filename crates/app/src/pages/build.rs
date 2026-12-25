use eframe::egui::{self, Color32, RichText, Stroke};
use warframe_core::optimize::{OptimizeResult, eligible_mods};
use warframe_core::{DataStore, Mod, Slot};

use crate::app::WarframeApp;
use crate::state::{BuildForm, weapon_arcane_names};
use crate::theme::{ACCENT, BORDER, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    badge, bar_row, card, combo, combo_index, fmt_num, fmt_pct, fmt_time, primary_button,
    riven_form, stat_line, stat_tile,
};

fn mod_line(m: &Mod) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut pct = |key: &str, label: &str| {
        if let Some(v) = m.num(key) {
            if v != 0.0 {
                parts.push(format!("{label} {:+.0}%", v * 100.0));
            }
        }
    };
    pct("dmg", "daño");
    pct("cc", "crítico");
    pct("cd", "daño crít.");
    pct("sc", "estado");
    pct("ms", "multishot");
    pct("fr", "cadencia");
    pct("mag", "cargador");
    pct("rl", "recarga");
    pct("sdmg", "daño estado");
    pct("dur", "duración");
    pct("wpd", "weak point");
    pct("wpcc", "cc weak point");
    pct("impact", "impacto");
    pct("puncture", "perforación");
    pct("slash", "corte");
    if let (Some(el), Some(elem)) = (m.element(), m.num("elem")) {
        parts.push(format!("{el} {:+.0}%", elem * 100.0));
    }
    if let Some(f) = &m.faction {
        if let Some(v) = m.num("fdmg") {
            parts.push(format!("vs {f} {:+.0}%", v * 100.0));
        }
    }
    if m.force_proc().is_some() {
        parts.push("Slash forzado en crítico".to_owned());
    }
    if m.proc_convert().is_some() {
        parts.push("convierte Impact en Slash".to_owned());
    }
    if parts.is_empty() {
        m.category.clone()
    } else {
        parts.join(" · ")
    }
}

fn weapon_combo(ui: &mut egui::Ui, data: &DataStore, form: &mut BuildForm) -> bool {
    let mut changed_weapon = false;
    egui::ComboBox::from_id_salt("build_weapon_combo")
        .width(280.0)
        .selected_text(form.weapon_name.clone())
        .show_ui(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for w in data.weapons_for(form.weapon_slot) {
                        if ui
                            .selectable_label(form.weapon_name == w.name, &w.name)
                            .clicked()
                        {
                            form.weapon_name = w.name.clone();
                            form.attack_index = w.main_index;
                            form.arcane_name.clear();
                            form.exilus_name.clear();
                            form.progenitor.clear();
                            form.incarnon = [-1, -1, -1];
                            changed_weapon = true;
                        }
                    }
                });
        });
    changed_weapon
}

fn enemy_panel(ui: &mut egui::Ui, data: &DataStore, form: &mut BuildForm) -> bool {
    let mut changed = false;
    let mut preset_options = vec!["Personalizado".to_owned()];
    preset_options.extend(data.enemies.iter().map(|e| e.name.clone()));
    let mut preset_sel = form
        .enemy
        .preset
        .and_then(|i| data.enemies.get(i).map(|e| e.name.clone()))
        .unwrap_or_else(|| "Personalizado".to_owned());
    if combo(ui, "enemy_preset", &mut preset_sel, &preset_options) {
        if preset_sel == "Personalizado" {
            form.enemy.preset = None;
            form.enemy.name = "Custom enemy".to_owned();
        } else if let Some(idx) = data.enemies.iter().position(|e| e.name == preset_sel) {
            let keep_level = form.enemy.level;
            let keep_ex = form.enemy.eximus;
            let keep_sp = form.enemy.steel_path;
            let keep_sg = form.enemy.shield_gate;
            let mut next = warframe_core::enemy::EnemyConfig::from_preset(data, idx);
            next.level = keep_level;
            next.eximus = keep_ex;
            next.steel_path = keep_sp;
            next.shield_gate = keep_sg;
            if let Some(f) = data.factions.iter().find(|f| f.name == next.faction) {
                next.weak_mult = f.weak_mult;
            }
            form.enemy = next;
        }
        changed = true;
    }
    let faction_options: Vec<String> = data.factions.iter().map(|f| f.name.clone()).collect();
    ui.horizontal(|ui| {
        ui.label("Facción");
        let mut faction = form.enemy.faction.clone();
        if combo(ui, "enemy_faction", &mut faction, &faction_options) {
            form.enemy.faction = faction;
            form.enemy.preset = None;
            if let Some(f) = data.factions.iter().find(|f| f.name == form.enemy.faction) {
                form.enemy.weak_mult = f.weak_mult;
                if !f.shield {
                    form.enemy.shield = 0.0;
                }
                if !f.armor {
                    form.enemy.armor = 0.0;
                    form.enemy.armor_cap = 0.0;
                }
            }
            changed = true;
        }
        ui.label(RichText::new(format!("Nivel {}", form.enemy.level.round() as i32)).color(GOLD));
    });
    let faction_shield = data
        .factions
        .iter()
        .find(|f| f.name == form.enemy.faction)
        .map(|f| f.shield)
        .unwrap_or(true);
    let faction_armor = data
        .factions
        .iter()
        .find(|f| f.name == form.enemy.faction)
        .map(|f| f.armor)
        .unwrap_or(true);

    egui::Grid::new("enemy_fields_grid")
        .num_columns(4)
        .spacing(egui::vec2(10.0, 6.0))
        .show(ui, |ui| {
            ui.label("Salud base");
            if ui
                .add(
                    egui::DragValue::new(&mut form.enemy.health)
                        .range(1.0..=1e9)
                        .speed(5.0),
                )
                .changed()
            {
                form.enemy.preset = None;
                changed = true;
            }
            ui.label("Escudo base");
            let resp = ui.add_enabled(
                faction_shield,
                egui::DragValue::new(&mut form.enemy.shield)
                    .range(0.0..=1e9)
                    .speed(5.0),
            );
            if resp.changed() {
                form.enemy.preset = None;
                changed = true;
            }
            ui.end_row();

            ui.label("Armadura base");
            let resp = ui.add_enabled(
                faction_armor,
                egui::DragValue::new(&mut form.enemy.armor)
                    .range(0.0..=1e6)
                    .speed(5.0),
            );
            if resp.changed() {
                form.enemy.preset = None;
                changed = true;
            }
            ui.label("Tope armadura");
            let resp = ui.add_enabled(
                faction_armor,
                egui::DragValue::new(&mut form.enemy.armor_cap)
                    .range(0.0..=100000.0)
                    .speed(5.0),
            );
            if resp.changed() {
                form.enemy.preset = None;
                changed = true;
            }
            ui.end_row();

            ui.label("Nivel base");
            if ui
                .add(
                    egui::DragValue::new(&mut form.enemy.base_level)
                        .range(1.0..=9999.0)
                        .speed(1.0),
                )
                .changed()
            {
                form.enemy.preset = None;
                changed = true;
            }
            ui.label("Nivel");
            if ui
                .add(
                    egui::DragValue::new(&mut form.enemy.level)
                        .range(1.0..=9999.0)
                        .speed(1.0),
                )
                .changed()
            {
                changed = true;
            }
            ui.end_row();
        });
    ui.horizontal_wrapped(|ui| {
        changed |= ui.checkbox(&mut form.enemy.eximus, "Eximus").changed();
        changed |= ui
            .checkbox(&mut form.enemy.steel_path, "Steel Path (+100 niveles)")
            .changed();
        changed |= ui
            .checkbox(&mut form.enemy.shield_gate, "Shield gate enemigo")
            .changed();
    });
    ui.horizontal(|ui| {
        ui.label("Weak point hits");
        changed |= ui
            .add(
                egui::Slider::new(&mut form.weak, 0.0..=100.0)
                    .suffix("%")
                    .step_by(1.0),
            )
            .changed();
        changed |= ui.checkbox(&mut form.cond, "Mods condicionales").changed();
    });
    let enemy = form.enemy_stats(data);
    let stats = ui.vertical(|ui| {
        ui.horizontal_wrapped(|ui| {
            stat_line(ui, "Salud escalada", &fmt_num(enemy.health, 0), GOLD);
            ui.separator();
            stat_line(ui, "Escudo", &fmt_num(enemy.shield, 0), CYAN);
            ui.separator();
            stat_line(ui, "Armadura", &format!("{:.0}", enemy.armor), TEXT);
            ui.separator();
            stat_line(ui, "DR", &fmt_pct(enemy.dr, 1), ACCENT);
            if enemy.overguard > 0.0 {
                ui.separator();
                stat_line(ui, "Overguard", &fmt_num(enemy.overguard, 0), GREEN);
            }
        });
        if let Some(f) = data.factions.iter().find(|f| f.name == form.enemy.faction) {
            if !f.stat_note.is_empty() {
                ui.label(RichText::new(&f.stat_note).size(11.5).color(MUTED));
            }
        }
    });
    let _ = stats;
    changed
}

fn incarnon_panel(ui: &mut egui::Ui, data: &DataStore, form: &mut BuildForm) {
    let Some(inc) = data.incarnon_for(&form.weapon_name) else {
        return;
    };
    ui.separator();
    ui.label(
        RichText::new("Incarnon Genesis · EVO2–EVO4")
            .strong()
            .color(GOLD),
    );
    ui.label(RichText::new(&inc.evo1_note).size(11.5).color(MUTED));
    let labels = ["EVO2", "EVO3", "EVO4"];
    let lists = [&inc.evo2, &inc.evo3, &inc.evo4];
    for (slot, (label, list)) in labels.iter().zip(lists.iter()).enumerate() {
        if list.is_empty() {
            continue;
        }
        let mut options = vec!["(ninguno)".to_owned()];
        options.extend(list.iter().map(|p| p.name.clone()));
        let mut pick = if form.incarnon[slot] < 0 {
            0
        } else {
            (form.incarnon[slot] as usize + 1).min(options.len() - 1)
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(*label).size(12.0).color(MUTED));
            if combo_index(ui, &format!("incarnon_{slot}"), &mut pick, &options) {
                form.incarnon[slot] = if pick == 0 { -1 } else { (pick - 1) as i32 };
            }
        });
        if form.incarnon[slot] >= 0
            && let Some(p) = list.get(form.incarnon[slot] as usize)
            && !p.note.is_empty()
        {
            ui.label(RichText::new(&p.note).size(11.0).color(MUTED));
        }
    }
}

fn config_panel(ui: &mut egui::Ui, data: &DataStore, app: &mut WarframeApp) -> (bool, bool) {
    let mut run = false;
    let mut run_exh = false;
    let mut form = app.build.form.clone();
    card(ui, |ui| {
        ui.label(
            RichText::new("Arma y ataque")
                .size(15.0)
                .strong()
                .color(GOLD),
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label("Slot");
            for s in Slot::all() {
                if ui
                    .selectable_label(form.weapon_slot == s, s.label())
                    .clicked()
                {
                    form.weapon_slot = s;
                    if let Some(w) = data.weapons_for(s).first() {
                        form.weapon_name = w.name.clone();
                        form.attack_index = w.main_index;
                        form.arcane_name.clear();
                        form.exilus_name.clear();
                        form.progenitor.clear();
                        form.incarnon = [-1, -1, -1];
                        app.build.result = None;
                    }
                }
            }
        });
        let weapon_changed = weapon_combo(ui, data, &mut form);
        if weapon_changed {
            app.build.result = None;
        }
        if let Some(w) = data.weapon(form.weapon_slot, &form.weapon_name).cloned() {
            ui.horizontal_wrapped(|ui| {
                badge(ui, &w.class, CYAN);
                badge(ui, w.slot.label(), GOLD);
                if w.incarnon {
                    badge(ui, "Incarnon", GOLD);
                }
                if !w.wiki.is_empty() {
                    ui.hyperlink_to("Wiki ↗", &w.wiki);
                }
            });
            if w.entries.len() > 1 {
                let names: Vec<String> = w.entries.iter().map(|e| e.attack_name.clone()).collect();
                ui.horizontal(|ui| {
                    ui.label("Modo de ataque");
                    if combo_index(ui, "build_attack_combo", &mut form.attack_index, &names) {
                        app.build.result = None;
                    }
                });
            }
            if let Some(e) = w
                .entries
                .get(form.attack_index.min(w.entries.len().saturating_sub(1)))
            {
                ui.label(
                    RichText::new(format!(
                        "{} · daño {} · {} disp/s · cargador {} · recarga {}",
                        e.trigger,
                        fmt_num(e.damage.sum(), 1),
                        fmt_num(e.rate(w.slot), 2),
                        e.magazine
                            .map(|m| format!("{m:.0}"))
                            .unwrap_or_else(|| "—".to_owned()),
                        e.reload
                            .map(|r| format!("{r:.1}s"))
                            .unwrap_or_else(|| "—".to_owned())
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
            }
        }
        incarnon_panel(ui, data, &mut form);
    });
    ui.add_space(8.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Enemigo y escenario")
                .size(15.0)
                .strong()
                .color(GOLD),
        );
        ui.add_space(4.0);
        if enemy_panel(ui, data, &mut form) {
            app.build.result = None;
        }
    });
    ui.add_space(8.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Arcano, progenitor y mods")
                .size(15.0)
                .strong()
                .color(GOLD),
        );
        ui.add_space(4.0);
        if let Some(w) = data.weapon(form.weapon_slot, &form.weapon_name).cloned() {
            let arcanes = weapon_arcane_names(data, &w);
            let mut options = vec!["(ninguno)".to_owned()];
            options.extend(arcanes.iter().cloned());
            let mut sel = if form.arcane_name.is_empty() {
                "(ninguno)".to_owned()
            } else {
                form.arcane_name.clone()
            };
            ui.horizontal(|ui| {
                ui.label("Arcano");
                if combo(ui, "build_arcane_combo", &mut sel, &options) {
                    form.arcane_name = if sel == "(ninguno)" {
                        String::new()
                    } else {
                        sel.clone()
                    };
                    app.build.result = None;
                }
            });
            if !form.arcane_name.is_empty() {
                if let Some(a) = data.arcane_by_name(&form.arcane_name) {
                    ui.label(RichText::new(&a.note).size(11.5).color(MUTED));
                    let resp =
                        ui.checkbox(&mut form.arcane_active, "Condiciones del arcano activas");
                    if resp.changed() {
                        app.build.result = None;
                    }
                }
            }
            let exilus_mods: Vec<_> = data
                .mods_for_weapon(&w)
                .iter()
                .filter(|m| m.exilus)
                .collect();
            if !exilus_mods.is_empty() {
                let mut ex_opts = vec!["(ninguno)".to_owned()];
                ex_opts.extend(exilus_mods.iter().map(|m| m.name.clone()));
                let mut ex_sel = if form.exilus_name.is_empty() {
                    "(ninguno)".to_owned()
                } else {
                    form.exilus_name.clone()
                };
                ui.horizontal(|ui| {
                    ui.label("Exilus");
                    if combo(ui, "build_exilus_combo", &mut ex_sel, &ex_opts) {
                        form.exilus_name = if ex_sel == "(ninguno)" {
                            String::new()
                        } else {
                            ex_sel.clone()
                        };
                        app.build.result = None;
                    }
                });
                if !form.exilus_name.is_empty() {
                    if let Some(m) = exilus_mods.iter().find(|m| m.name == form.exilus_name) {
                        let note = if m.note.is_empty() {
                            "Ranura Exilus informativa: no altera el da?o a un objetivo ?nico."
                        } else {
                            m.note.as_str()
                        };
                        ui.label(RichText::new(note).size(11.0).color(MUTED));
                    }
                }
            }
            if w.name.starts_with("Kuva ")
                || w.name.starts_with("Tenet ")
                || w.name.starts_with("Coda ")
                || w.name.starts_with("Dual Coda ")
            {
                let opts = ["(ninguno)", "Heat", "Cold", "Electricity", "Toxin"]
                    .map(str::to_owned)
                    .to_vec();
                let mut sel = if form.progenitor.is_empty() {
                    "(ninguno)".to_owned()
                } else {
                    form.progenitor.clone()
                };
                ui.horizontal(|ui| {
                    ui.label("Bono Progenitor (60%)");
                    if combo(ui, "build_progenitor_combo", &mut sel, &opts) {
                        form.progenitor = if sel == "(ninguno)" {
                            String::new()
                        } else {
                            sel.clone()
                        };
                        app.build.result = None;
                    }
                });
            }

            ui.separator();
            let mut riven_on = form.use_riven;
            if ui
                .checkbox(&mut riven_on, "Usar Riven personalizado")
                .changed()
            {
                form.use_riven = riven_on;
                app.build.result = None;
            }
            if form.use_riven {
                if riven_form(ui, &mut form.riven) {
                    app.build.result = None;
                }
            }
            ui.separator();
            ui.label(RichText::new("Mods forzados").strong().color(TEXT));
            let weak_rate = (form.weak / 100.0).clamp(0.0, 1.0);
            let eligible = eligible_mods(
                data,
                &w,
                form.attack_index.min(w.entries.len().saturating_sub(1)),
                &warframe_core::BuildOptions {
                    cond: form.cond,
                    weak_rate,
                    ..Default::default()
                },
            );
            let mut names: Vec<String> = eligible.iter().map(|m| m.name.clone()).collect();
            names.sort();
            names.dedup();
            let max_forced = 8usize.saturating_sub(usize::from(form.use_riven));
            let mut remove_idx = None;
            let mut changed_forced = false;
            for (i, name) in form.forced_names.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    combo(ui, &format!("forced_mod_{i}"), name, &names);
                    if ui.small_button("Quitar").clicked() {
                        remove_idx = Some(i);
                    }
                });
            }
            if let Some(i) = remove_idx {
                form.forced_names.remove(i);
                changed_forced = true;
            }
            if form.forced_names.len() < max_forced && ui.button("+ Añadir mod forzado").clicked()
            {
                form.forced_names.push(String::new());
                changed_forced = true;
            }
            if changed_forced {
                app.build.result = None;
            }
        }
    });
    ui.add_space(8.0);

    card(ui, |ui| {
        ui.label(RichText::new("Cálculo").size(15.0).strong().color(GOLD));
        ui.add_space(4.0);
        ui.checkbox(
            &mut app.build.fast,
            "Cálculo rápido (menos runs Monte Carlo)",
        );
        ui.horizontal(|ui| {
            ui.label("Presupuesto exhaustivo");
            ui.add(
                egui::DragValue::new(&mut app.build.exhaustive_budget)
                    .range(100.0..=500_000.0)
                    .speed(1000.0),
            );
        });
        let loading = app.build.loading;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let btn = ui
                .add_enabled_ui(!loading, |ui| primary_button(ui, "Optimizar y simular"))
                .inner;
            if btn.clicked() {
                run = true;
            }
            let exh = ui.add_enabled(
                !loading,
                egui::Button::new(RichText::new("Búsqueda exhaustiva").color(TEXT)),
            );
            if exh.clicked() {
                run_exh = true;
            }
        });
        if loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(&app.build.loading_label).color(GOLD));
                ui.label(
                    RichText::new(format!("{:.1} s", app.elapsed_secs(app.build.started)))
                        .color(MUTED),
                );
            });
        }
        if let Some(err) = &app.build.error {
            ui.colored_label(ui.visuals().error_fg_color, err);
        }
    });
    app.build.form = form;
    if run {
        app.start_build(ui.ctx(), false);
    }
    if run_exh {
        app.start_build(ui.ctx(), true);
    }
    (run, run_exh)
}

fn result_view(ui: &mut egui::Ui, res: &OptimizeResult, loading: bool, elapsed: f64) {
    if loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Calculando…").size(15.0).color(GOLD));
            ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
        });
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new("Resultado").size(15.0).strong().color(GOLD));
        if res.exhaustive {
            badge(ui, "Exhaustiva", CYAN);
        } else {
            badge(ui, "Precisión primero", GREEN);
        }
        if res.budget_hit {
            badge(ui, "Presupuesto agotado", ACCENT);
        }
    });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        stat_tile(ui, "DPS analítico", &fmt_num(res.analytic.dps, 0), CYAN);
        stat_tile(ui, "DPS directo", &fmt_num(res.analytic.direct, 0), GOLD);
        stat_tile(ui, "DPS DoT", &fmt_num(res.analytic.dot, 0), ACCENT);
        stat_tile(
            ui,
            "TTK determinista",
            &fmt_time(res.deterministic.steady_ttk.unwrap_or(f64::INFINITY)),
            TEXT,
        );
        if let Some(mc) = &res.monte_carlo {
            stat_tile(
                ui,
                "TTK Monte Carlo",
                &fmt_time(mc.steady_ttk.unwrap_or(f64::INFINITY)),
                GREEN,
            );
        }
        stat_tile(ui, "Cálculo", &format!("{:.0} ms", res.elapsed_ms), MUTED);
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(RichText::new("Build elegida").strong().color(TEXT));
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{} mods", res.mods.len())).color(MUTED));
            ui.separator();
            ui.label(
                RichText::new(format!("{} candidatas evaluadas", res.candidates_evaluated))
                    .color(MUTED),
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "ρ {} · cc {} · sc {}",
                    fmt_num(res.cfg.p, 2),
                    fmt_pct(res.cfg.cc, 1),
                    fmt_pct(res.cfg.sc, 1)
                ))
                .color(MUTED),
            );
        });
        ui.add_space(4.0);
        egui::Grid::new("build_mods_grid")
            .num_columns(2)
            .spacing(egui::vec2(8.0, 6.0))
            .show(ui, |ui| {
                for (i, m) in res.cfg.mods.iter().enumerate() {
                    ui.push_id(format!("mod_{i}_{}", m.name), |ui| {
                        egui::Frame::NONE
                            .fill(Color32::from_rgb(24, 24, 30))
                            .stroke(Stroke::new(1.0, BORDER))
                            .corner_radius(4.0)
                            .inner_margin(8.0)
                            .show(ui, |ui| {
                                ui.set_min_width(260.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(format!("{}.", i + 1)).size(11.0).color(GOLD),
                                    );
                                    ui.label(RichText::new(&m.name).strong().color(TEXT));
                                });
                                ui.label(RichText::new(mod_line(m)).size(11.0).color(MUTED));
                            });
                    });
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Estadísticas de la build")
                .strong()
                .color(TEXT),
        );
        ui.add_space(4.0);
        egui::Grid::new("build_stats_grid")
            .num_columns(4)
            .spacing(egui::vec2(14.0, 4.0))
            .show(ui, |ui| {
                ui.label(RichText::new("Cadencia").color(MUTED));
                ui.label(format!("{:.2}/s", res.cfg.fire_rate));
                ui.label(RichText::new("Sostenida").color(MUTED));
                ui.label(format!("{:.2}/s", res.cfg.sustained_rate));
                ui.end_row();
                ui.label(RichText::new("Multishot").color(MUTED));
                ui.label(format!("{:.2}", res.cfg.p));
                ui.label(RichText::new("Cargador / recarga").color(MUTED));
                ui.label(format!(
                    "{} / {}",
                    res.cfg
                        .mag
                        .map(|m| m.to_string())
                        .unwrap_or_else(|| "—".to_owned()),
                    res.cfg
                        .reload
                        .map(|r| format!("{r:.2}s"))
                        .unwrap_or_else(|| "—".to_owned())
                ));
                ui.end_row();
                ui.label(RichText::new("Crítico").color(MUTED));
                ui.label(format!("{} / x{:.2}", fmt_pct(res.cfg.cc, 1), res.cfg.cm));
                ui.label(RichText::new("Estado").color(MUTED));
                ui.label(format!(
                    "{} · proc total {:.1}/s",
                    fmt_pct(res.cfg.sc, 1),
                    res.cfg.h * res.cfg.sc
                ));
                ui.end_row();
                ui.label(RichText::new("Armadura x").color(MUTED));
                ui.label(format!("{:.2}", res.analytic.armor_mult));
                ui.label(RichText::new("Viral x").color(MUTED));
                ui.label(format!("{:.2}", res.analytic.viral_mult));
                ui.end_row();
                ui.label(RichText::new("Facción x").color(MUTED));
                ui.label(format!("{:.2}", res.cfg.fm));
                ui.label(RichText::new("Daño crítico esperado").color(MUTED));
                ui.label(format!("{:.2}", res.analytic.crit_eff));
                ui.end_row();
            });
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(RichText::new("Reparto de daño").strong().color(TEXT));
        ui.add_space(4.0);
        let max_direct = res.cfg.a.iter().copied().fold(0.0_f64, f64::max);
        if max_direct > 0.0 {
            ui.label(
                RichText::new("Daño directo por perdigón")
                    .size(12.0)
                    .color(MUTED),
            );
            for (i, name) in warframe_core::types::DAMAGE_TYPES.iter().enumerate() {
                if res.cfg.a[i] > 1e-9 {
                    bar_row(ui, name, res.cfg.a[i], max_direct, GOLD);
                }
            }
        }
        let max_dot = res
            .analytic
            .per_type
            .iter()
            .map(|t| t.dps)
            .fold(0.0_f64, f64::max);
        if max_dot > 0.0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new("DPS de estado (DoT) por tipo")
                    .size(12.0)
                    .color(MUTED),
            );
            for t in &res.analytic.per_type {
                if t.dps > 1e-9 {
                    bar_row(ui, &t.name, t.dps, max_dot, ACCENT);
                }
            }
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Simulación: {} muertes · DPS directo {:.0} · DPS DoT {:.0} · {}",
                res.deterministic.kills,
                res.deterministic.direct_dps,
                res.deterministic.dot_dps,
                if res.deterministic.steady_ttk.is_some() {
                    "TTK estable determinista"
                } else {
                    "sin muerte en el horizonte"
                }
            ))
            .size(11.5)
            .color(MUTED),
        );
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Estados y procs esperados")
                .strong()
                .color(TEXT),
        );
        ui.add_space(4.0);
        egui::Grid::new("build_status_grid")
            .num_columns(5)
            .striped(true)
            .spacing(egui::vec2(12.0, 4.0))
            .show(ui, |ui| {
                for h in ["Estado", "Proc/s", "Bonus DoT", "DPS DoT", "Pilas"] {
                    ui.label(RichText::new(h).color(GOLD));
                }
                ui.end_row();
                for (i, name) in warframe_core::types::DAMAGE_TYPES.iter().enumerate() {
                    let rate = res.analytic.proc_rates[i];
                    if rate <= 1e-9 {
                        continue;
                    }
                    let dot = res.analytic.per_type.iter().find(|t| t.name == *name);
                    ui.label(RichText::new(*name).color(TEXT));
                    ui.label(format!("{rate:.2}"));
                    ui.label(format!("{:+.0}%", res.cfg.proc_bonus[i] * 100.0));
                    ui.label(
                        dot.map(|t| format!("{:.0}", t.dps))
                            .unwrap_or_else(|| "?".to_owned()),
                    );
                    ui.label(
                        dot.map(|t| format!("{:.1}", t.stacks))
                            .unwrap_or_else(|| "?".to_owned()),
                    );
                    ui.end_row();
                }
            });
    });
    ui.add_space(6.0);

    if !res.race.is_empty() {
        card(ui, |ui| {
            ui.label(
                RichText::new("Carrera Monte Carlo (semillas comunes)")
                    .strong()
                    .color(TEXT),
            );
            ui.add_space(4.0);
            egui::Grid::new("race_grid")
                .num_columns(4)
                .striped(true)
                .spacing(egui::vec2(12.0, 4.0))
                .show(ui, |ui| {
                    for h in ["Candidata", "Runs", "TTK medio", "SE"] {
                        ui.label(RichText::new(h).color(GOLD));
                    }
                    ui.end_row();
                    let mut rows: Vec<_> = res.race.iter().collect();
                    rows.sort_by(|a, b| a.mean_ttk.total_cmp(&b.mean_ttk));
                    let winner = rows.first().map(|r| r.mods.clone());
                    for r in rows {
                        let is_winner = winner.as_ref().is_some_and(|w| {
                            w.len() == r.mods.len()
                                && w.iter().zip(r.mods.iter()).all(|(a, b)| a.name == b.name)
                        });
                        ui.horizontal(|ui| {
                            if is_winner {
                                ui.label(RichText::new("★").color(GOLD));
                            }
                            let names: Vec<&str> = r.mods.iter().map(|m| m.name.as_str()).collect();
                            ui.label(
                                RichText::new(names.join(", "))
                                    .size(11.5)
                                    .color(if is_winner { TEXT } else { MUTED }),
                            );
                        });
                        ui.label(format!("{}", r.runs));
                        ui.label(fmt_time(r.mean_ttk));
                        ui.label(if r.se.is_finite() {
                            format!("{:.2} s", r.se)
                        } else {
                            "—".to_owned()
                        });
                        ui.end_row();
                    }
                });
        });
    }
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = app.data.clone();
    let ctx = ui.ctx().clone();
    let loading = app.build.loading;
    let elapsed = app.elapsed_secs(app.build.started);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Build optimizer").size(24.0).color(TEXT));
                ui.label(
                    RichText::new("Precisión primero: analítico + cribado determinista + carrera Monte Carlo")
                        .color(MUTED),
                );
            });
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                egui::ScrollArea::vertical()
                    .id_salt("build_config_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[0], |ui| {
                        config_panel(ui, &data, app);
                    });
                egui::ScrollArea::vertical()
                    .id_salt("build_result_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[1], |ui| {
                        if let Some(res) = app.build.result.clone() {
                            result_view(ui, &res, loading, elapsed);
                        } else if loading {
                            card(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Optimizando build y simulando…").size(15.0).color(GOLD));
                                    ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new("El motor analítico busca los mejores mods, el simulador determinista criba las finalistas y la carrera Monte Carlo decide la ganadora con tiradas reales.").size(12.0).color(MUTED));
                            });
                        } else if let Some(err) = &app.build.error {
                            card(ui, |ui| {
                                ui.colored_label(ui.visuals().error_fg_color, err);
                            });
                        } else {
                            card(ui, |ui| {
                                ui.label(RichText::new("Aún no hay resultados").size(15.0).strong().color(TEXT));
                                ui.add_space(4.0);
                                ui.label(RichText::new("Elige arma, enemigo y opciones a la izquierda y pulsa «Optimizar y simular». La build ganadora aparecerá aquí con DPS, TTK, mods, reparto de daño y carrera Monte Carlo.").color(MUTED));
                                ui.add_space(4.0);
                                ui.label(RichText::new("El cálculo se ejecuta en hilos nativos; puedes seguir moviendo la ventana mientras trabaja.").size(11.5).color(MUTED));
                            });
                        }
                    });
            });
        });
    let _ = ctx;
}
