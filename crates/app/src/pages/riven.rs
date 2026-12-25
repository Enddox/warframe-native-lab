use eframe::egui::{self, RichText, Stroke};
use warframe_core::optimize::OptimizeResult;
use warframe_core::{DataStore, Slot};

use crate::app::WarframeApp;
use crate::state::weapon_arcane_names;
use crate::theme::{ACCENT, BORDER, CARD, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    badge, card, combo, combo_index, fmt_num, fmt_time, primary_button, riven_form, stat_line,
    stat_tile,
};

fn config_panel(ui: &mut egui::Ui, data: &DataStore, app: &mut WarframeApp) {
    let mut form = app.riven.form.clone();
    let mut dirty = false;
    card(ui, |ui| {
        ui.label(
            RichText::new("Arma, enemigo y condiciones")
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
                        form.progenitor.clear();
                        form.incarnon = [-1, -1, -1];
                    }
                    dirty = true;
                }
            }
        });
        egui::ComboBox::from_id_salt("riven_weapon_combo")
            .width(280.0)
            .selected_text(form.weapon_name.clone())
            .show_ui(ui, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for w in data.weapons_for(form.weapon_slot) {
                            if ui
                                .selectable_label(form.weapon_name == w.name, &w.name)
                                .clicked()
                            {
                                form.weapon_name = w.name.clone();
                                form.attack_index = w.main_index;
                                form.arcane_name.clear();
                                form.progenitor.clear();
                                form.incarnon = [-1, -1, -1];
                                dirty = true;
                            }
                        }
                    });
            });
        if let Some(w) = data.weapon(form.weapon_slot, &form.weapon_name).cloned() {
            ui.horizontal_wrapped(|ui| {
                badge(ui, &w.class, CYAN);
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
                    if combo_index(ui, "riven_attack_combo", &mut form.attack_index, &names) {
                        dirty = true;
                    }
                });
            }
            if let Some(inc) = data.incarnon_for(&w.name) {
                ui.separator();
                ui.label(
                    RichText::new("Incarnon Genesis · EVO2–EVO4")
                        .strong()
                        .color(GOLD),
                );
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
                        if combo_index(ui, &format!("riven_inc_{slot}"), &mut pick, &options) {
                            form.incarnon[slot] = if pick == 0 { -1 } else { (pick - 1) as i32 };
                            dirty = true;
                        }
                    });
                }
            }
            let arcanes = weapon_arcane_names(data, &w);
            let mut options = vec!["(ninguno)".to_owned()];
            options.extend(arcanes);
            let mut sel = if form.arcane_name.is_empty() {
                "(ninguno)".to_owned()
            } else {
                form.arcane_name.clone()
            };
            ui.horizontal(|ui| {
                ui.label("Arcano");
                if combo(ui, "riven_arcane_combo", &mut sel, &options) {
                    form.arcane_name = if sel == "(ninguno)" {
                        String::new()
                    } else {
                        sel
                    };
                    dirty = true;
                }
            });
        }
        ui.separator();
        ui.label(RichText::new("Objetivo").strong().color(TEXT));
        let faction_options: Vec<String> = data.factions.iter().map(|f| f.name.clone()).collect();
        ui.horizontal(|ui| {
            ui.label("Facción");
            let mut faction = form.enemy.faction.clone();
            if combo(ui, "riven_enemy_faction", &mut faction, &faction_options) {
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
                dirty = true;
            }
        });
        let faction_shield = data
            .factions
            .iter()
            .find(|f| f.name == form.enemy.faction)
            .map(|f| f.shield)
            .unwrap_or(true);
        egui::Grid::new("riven_enemy_grid")
            .num_columns(4)
            .spacing(egui::vec2(10.0, 5.0))
            .show(ui, |ui| {
                ui.label("Salud");
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut form.enemy.health)
                            .range(1.0..=1e9)
                            .speed(5.0),
                    )
                    .changed();
                ui.label("Escudo");
                dirty |= ui
                    .add_enabled(
                        faction_shield,
                        egui::DragValue::new(&mut form.enemy.shield)
                            .range(0.0..=1e9)
                            .speed(5.0),
                    )
                    .changed();
                ui.end_row();
                ui.label("Armadura");
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut form.enemy.armor)
                            .range(0.0..=1e6)
                            .speed(5.0),
                    )
                    .changed();
                ui.label("Nivel");
                dirty |= ui
                    .add(
                        egui::DragValue::new(&mut form.enemy.level)
                            .range(1.0..=9999.0)
                            .speed(1.0),
                    )
                    .changed();
                ui.end_row();
            });
        dirty |= ui.checkbox(&mut form.enemy.eximus, "Eximus").changed();
        dirty |= ui
            .checkbox(&mut form.enemy.steel_path, "Steel Path")
            .changed();
        dirty |= ui.checkbox(&mut form.cond, "Mods condicionales").changed();
        ui.horizontal(|ui| {
            ui.label("Weak point hits");
            dirty |= ui
                .add(egui::Slider::new(&mut form.weak, 0.0..=100.0).suffix("%"))
                .changed();
        });
        let enemy = form.enemy_stats(data);
        ui.horizontal_wrapped(|ui| {
            stat_line(ui, "Salud", &fmt_num(enemy.health, 0), GOLD);
            ui.separator();
            stat_line(ui, "Armadura", &format!("{:.0}", enemy.armor), TEXT);
            ui.separator();
            stat_line(ui, "Pool", &fmt_num(enemy.pool, 0), CYAN);
        });
    });
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.label(RichText::new("Riven A").size(15.0).strong().color(GOLD));
        ui.add_space(4.0);
        dirty |= riven_form(ui, &mut form.a);
    });
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.label(RichText::new("Riven B").size(15.0).strong().color(CYAN));
        ui.add_space(4.0);
        dirty |= riven_form(ui, &mut form.b);
    });
    ui.add_space(8.0);
    if ui
        .add_enabled_ui(!app.riven.loading, |ui| {
            primary_button(ui, "Comparar Rivens")
        })
        .inner
        .clicked()
    {
        app.riven.form = form.clone();
        app.start_riven_compare(ui.ctx());
        return;
    }
    if app.riven.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new("Optimizando ambas builds y simulando…").color(GOLD));
            ui.label(
                RichText::new(format!("{:.1} s", app.elapsed_secs(app.riven.started))).color(MUTED),
            );
        });
    }
    app.riven.form = form;
    if dirty {
        app.riven.result = None;
        app.riven.error = None;
    }
}

fn riven_summary(r: &warframe_core::riven::RivenStats) -> String {
    let mut parts = Vec::new();
    let mut add = |v: f64, label: &str| {
        if v != 0.0 {
            parts.push(format!("{v:+.0}% {label}"));
        }
    };
    add(r.dmg, "daño");
    add(r.cc, "cc");
    add(r.cd, "cd");
    add(r.sc, "estado");
    add(r.ms, "multishot");
    add(r.fr, "cadencia");
    add(r.rl, "recarga");
    add(r.mag, "cargador");
    add(r.status_duration, "duración");
    add(r.impact, "impacto");
    add(r.puncture, "perforación");
    add(r.slash, "corte");
    if r.elem_pct != 0.0 && !r.element.is_empty() {
        parts.push(format!("{:+}% {}", r.elem_pct, r.element));
    }
    if r.faction_pct != 0.0 && !r.faction.is_empty() {
        parts.push(format!("{:+}% vs {}", r.faction_pct, r.faction));
    }
    if parts.is_empty() {
        "Sin estadísticas".to_owned()
    } else {
        parts.join(" · ")
    }
}

fn result_card(
    ui: &mut egui::Ui,
    title: &str,
    color: egui::Color32,
    res: &OptimizeResult,
    stats: &str,
) {
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(6.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(17.0).strong().color(color));
                let mc = res.monte_carlo.as_ref().and_then(|m| m.steady_ttk);
                let ttk = mc.or(res.deterministic.steady_ttk).unwrap_or(f64::INFINITY);
                badge(
                    ui,
                    &fmt_time(ttk),
                    if ttk.is_finite() { GREEN } else { ACCENT },
                );
            });
            ui.label(RichText::new(stats).size(11.5).color(MUTED));
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                stat_tile(ui, "DPS analítico", &fmt_num(res.analytic.dps, 0), CYAN);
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
            ui.add_space(5.0);
            ui.label(RichText::new("8 mods elegidos").strong().color(TEXT));
            let names: Vec<&str> = res.mods.iter().map(|m| m.name.as_str()).collect();
            ui.label(RichText::new(names.join(" · ")).size(12.0).color(TEXT));
            ui.add_space(3.0);
            ui.label(
                RichText::new(format!(
                    "ρ {:.2} · cc {} · cd x{:.2} · sc {} · daño directo {:.0} / DoT {:.0}",
                    res.cfg.p,
                    crate::widgets::fmt_pct(res.cfg.cc, 1),
                    res.cfg.cm,
                    crate::widgets::fmt_pct(res.cfg.sc, 1),
                    res.analytic.direct,
                    res.analytic.dot
                ))
                .size(11.5)
                .color(MUTED),
            );
        });
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = app.data.clone();
    let loading = app.riven.loading;
    let elapsed = app.elapsed_secs(app.riven.started);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Comparador de Rivens").size(24.0).color(TEXT));
                ui.label(
                    RichText::new("Cada Riven se optimiza con sus mejores 7 mods y se compara contra el mismo objetivo")
                        .color(MUTED),
                );
            });
            ui.add_space(6.0);
            ui.columns(2, |cols| {
                egui::ScrollArea::vertical()
                    .id_salt("riven_config_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[0], |ui| {
                        config_panel(ui, &data, app);
                    });
                egui::ScrollArea::vertical()
                    .id_salt("riven_result_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[1], |ui| {
                        if loading {
                            card(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(RichText::new("Comparando Rivens…").size(15.0).color(GOLD));
                                    ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
                                });
                                ui.add_space(4.0);
                                ui.label(RichText::new("Se ejecutan dos optimizaciones de precisión y sus simulaciones Monte Carlo en hilos nativos.").size(12.0).color(MUTED));
                            });
                        } else if let Some(err) = &app.riven.error {
                            card(ui, |ui| {
                                ui.colored_label(ui.visuals().error_fg_color, err);
                            });
                        } else if let Some((a, b)) = app.riven.result.clone() {
                            let ttk_of = |r: &OptimizeResult| {
                                r.monte_carlo
                                    .as_ref()
                                    .and_then(|m| m.steady_ttk)
                                    .or(r.deterministic.steady_ttk)
                                    .unwrap_or(f64::INFINITY)
                            };
                            let ta = ttk_of(&a);
                            let tb = ttk_of(&b);
                            let (winner, margin) = if ta.is_finite() && tb.is_finite() && ta != tb {
                                let (w, fast, slow) = if ta < tb { ("A", ta, tb) } else { ("B", tb, ta) };
                                (w, (slow / fast - 1.0) * 100.0)
                            } else {
                                ("—", 0.0)
                            };
                            card(ui, |ui| {
                                let title = if winner == "—" {
                                    "Empate o sin datos suficientes".to_owned()
                                } else {
                                    format!("Riven {winner} gana por {margin:.1}% menos TTK")
                                };
                                ui.label(RichText::new(title).size(20.0).strong().color(GOLD));
                                ui.label(
                                    RichText::new(format!(
                                        "Mismo objetivo: {} · nivel {} · {} · semillas comunes · motor Rust nativo",
                                        app.riven.form.enemy.faction, app.riven.form.enemy.level.round(), app.riven.form.enemy.name
                                    ))
                                    .size(11.5)
                                    .color(MUTED),
                                );
                                ui.add_space(2.0);
                                ui.label(RichText::new("El % es la mejora de velocidad de muerte (TTK menor) de la ganadora frente a la otra build; cada Riven se optimiza por separado a su alrededor.").size(11.5).color(MUTED));
                            });
                            ui.add_space(6.0);
                            result_card(ui, "Riven A", GOLD, &a, &riven_summary(&app.riven.form.a));
                            ui.add_space(6.0);
                            result_card(ui, "Riven B", CYAN, &b, &riven_summary(&app.riven.form.b));
                            ui.add_space(6.0);
                            card(ui, |ui| {
                                ui.label(RichText::new("Nota metodológica").strong().color(TEXT));
                                ui.label(
                                    RichText::new(
                                        "Cada Riven ocupa un slot fijo; el optimizador elige los otros 7 mods con haz analítico, pulido y carrera Monte Carlo. \
                                         El TTK mostrado es el intervalo medio estable de la simulación estocástica (o determinista si no hubo muestras suficientes). \
                                         Las diferencias pequeñas pueden estar dentro del ruido Monte Carlo.",
                                    )
                                    .size(11.5)
                                    .color(MUTED),
                                );
                            });
                        } else {
                            card(ui, |ui| {
                                ui.label(RichText::new("Aún no hay comparación").size(15.0).strong().color(TEXT));
                                ui.add_space(4.0);
                                ui.label(RichText::new("Elige el arma, ajusta el objetivo y escribe dos Rivens. Pulsa «Comparar Rivens» para optimizar ambas builds y ver cuál mata antes.").color(MUTED));
                            });
                        }
                    });
            });
        });
}
