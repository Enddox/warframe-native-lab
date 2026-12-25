use eframe::egui::{self, Color32, RichText, Stroke};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::web_engine::compare::riven_has_stats;
use warframe_core::web_engine::model::{
    self, BuildAnalysis, BuildResult, ExhaustiveInfo, fx_text, is_adversary_weapon,
};
use warframe_core::web_engine::sim::{self, TYPES};
use warframe_core::web_engine::{WebCatalog, calc_entry, dynamic_buff_report};

use crate::app::WarframeApp;
use crate::state::{
    BuildForm, arcane_note, budget_from_number, enemy_presets, exilus_names, faction_keys,
    faction_stat_note, forced_mod_options_for, mod_note, riven_state_from_stats,
    usable_arcane_names,
};
use crate::theme::{ACCENT, BORDER, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    badge, bar_row, card, combo, combo_index, fmt_num, fmt_pct, primary_button, riven_form,
    stat_line, stat_tile,
};

fn num(v: &Value, k: &str) -> f64 {
    sim::get_num(v, k)
}

fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn weapon_combo(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut BuildForm) -> bool {
    let mut changed_weapon = false;
    let names = cat.weapon_names(form.weapon_slot.label());
    egui::ComboBox::from_id_salt("build_weapon_combo")
        .width(280.0)
        .selected_text(form.weapon_name.clone())
        .show_ui(ui, |ui| {
            egui::ScrollArea::vertical()
                .max_height(280.0)
                .show(ui, |ui| {
                    for name in &names {
                        if ui
                            .selectable_label(form.weapon_name == *name, name)
                            .clicked()
                        {
                            form.weapon_name = name.clone();
                            form.attack_index = cat
                                .weapon(form.weapon_slot.label(), name)
                                .map(|w| w.main_idx)
                                .unwrap_or(0);
                            form.arcane_name.clear();
                            form.exilus_name.clear();
                            form.progenitor.clear();
                            form.incarnon = [-1, -1, -1];
                            form.forced_names.clear();
                            changed_weapon = true;
                        }
                    }
                });
        });
    changed_weapon
}

fn enemy_panel(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut BuildForm) -> bool {
    let mut changed = false;
    let presets = enemy_presets(cat);
    let mut preset_options = vec!["Personalizado".to_owned()];
    preset_options.extend(presets.iter().map(|(name, _)| name.clone()));
    let mut preset_sel = form
        .enemy
        .preset
        .and_then(|i| presets.get(i).map(|(name, _)| name.clone()))
        .unwrap_or_else(|| "Personalizado".to_owned());
    if combo(ui, "enemy_preset", &mut preset_sel, &preset_options) {
        if preset_sel == "Personalizado" {
            form.enemy.preset = None;
            form.enemy.name = "Custom enemy".to_owned();
        } else if let Some(idx) = presets.iter().position(|(name, _)| *name == preset_sel) {
            let keep_level = form.enemy.level;
            let keep_ex = form.enemy.eximus;
            let keep_sp = form.enemy.steel_path;
            let keep_sg = form.enemy.shield_gate;
            let p = &presets[idx].1;
            form.enemy = warframe_core::enemy::EnemyConfig {
                preset: Some(idx),
                name: txt(p, "name").to_owned(),
                faction: txt(p, "faction").to_owned(),
                health: num(p, "health"),
                shield: num(p, "shield"),
                armor: num(p, "armor"),
                armor_cap: num(p, "armorCap"),
                base_level: {
                    let v = num(p, "baseLevel");
                    if v != 0.0 { v } else { 1.0 }
                },
                weak_mult: 3.0,
                level: keep_level,
                eximus: keep_ex,
                steel_path: keep_sp,
                shield_gate: keep_sg,
            };
        }
        changed = true;
    }
    let faction_options = faction_keys(cat);
    ui.horizontal(|ui| {
        ui.label("Facción");
        let mut faction = form.enemy.faction.clone();
        if combo(ui, "enemy_faction", &mut faction, &faction_options) {
            form.enemy.faction = faction;
            form.enemy.preset = None;
            if !model::faction_supports_shield(cat, &form.enemy.faction) {
                form.enemy.shield = 0.0;
            }
            if !model::faction_supports_armor(cat, &form.enemy.faction) {
                form.enemy.armor = 0.0;
                form.enemy.armor_cap = 0.0;
            }
            changed = true;
        }
        ui.label(RichText::new(format!("Nivel {}", form.enemy.level.round() as i32)).color(GOLD));
    });
    let faction_shield = model::faction_supports_shield(cat, &form.enemy.faction);
    let faction_armor = model::faction_supports_armor(cat, &form.enemy.faction);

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
            .checkbox(&mut form.enemy.shield_gate, "Shield gate / recarga enemiga")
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
    let enemy = form.preview_enemy(cat);
    ui.horizontal_wrapped(|ui| {
        stat_line(
            ui,
            "Salud escalada",
            &fmt_num(num(&enemy, "health"), 0),
            GOLD,
        );
        ui.separator();
        stat_line(ui, "Escudo", &fmt_num(num(&enemy, "shield"), 0), CYAN);
        ui.separator();
        stat_line(
            ui,
            "Armadura",
            &format!("{:.0}", num(&enemy, "armor")),
            TEXT,
        );
        ui.separator();
        stat_line(ui, "DR", &fmt_pct(num(&enemy, "dr"), 1), ACCENT);
        if num(&enemy, "overguard") > 0.0 {
            ui.separator();
            stat_line(
                ui,
                "Overguard",
                &fmt_num(num(&enemy, "overguard"), 0),
                GREEN,
            );
        }
    });
    if let Some(note) = faction_stat_note(cat, &form.enemy.faction) {
        if !note.is_empty() {
            ui.label(RichText::new(note).size(11.5).color(MUTED));
        }
    }
    changed
}

fn incarnon_panel(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut BuildForm) {
    let Some(inc) = cat
        .incarnon_weapons()
        .and_then(|weapons| weapons.get(&form.weapon_name))
    else {
        return;
    };
    ui.separator();
    ui.label(
        RichText::new("Incarnon Genesis · EVO2–EVO4")
            .strong()
            .color(GOLD),
    );
    if let Some(note) = inc
        .get("evo1")
        .and_then(|e| e.get("note"))
        .and_then(Value::as_str)
    {
        if !note.is_empty() {
            ui.label(RichText::new(note).size(11.5).color(MUTED));
        }
    }
    let slots = [
        (0usize, "EVO2", "evo2"),
        (1, "EVO3", "evo3"),
        (2, "EVO4", "evo4"),
    ];
    for (slot, label, key) in slots {
        let Some(list) = inc.get(key).and_then(Value::as_array) else {
            continue;
        };
        if list.is_empty() {
            continue;
        }
        let mut options = vec!["(ninguno)".to_owned()];
        options.extend(
            list.iter()
                .map(|p| txt(p, "name").to_owned())
                .filter(|n| !n.is_empty()),
        );
        let mut pick = if form.incarnon[slot] < 0 {
            0
        } else {
            (form.incarnon[slot] as usize + 1).min(options.len() - 1)
        };
        ui.horizontal(|ui| {
            ui.label(RichText::new(label).size(12.0).color(MUTED));
            if combo_index(ui, &format!("incarnon_{slot}"), &mut pick, &options) {
                form.incarnon[slot] = if pick == 0 { -1 } else { (pick - 1) as i32 };
            }
        });
        if form.incarnon[slot] >= 0 {
            if let Some(note) = list
                .get(form.incarnon[slot] as usize)
                .map(|p| txt(p, "note"))
                .filter(|n| !n.is_empty())
            {
                ui.label(RichText::new(note).size(11.0).color(MUTED));
            }
        }
    }
}

fn budget_tier_text(tier: model::Budget) -> &'static str {
    match tier {
        model::Budget::Fast => "hasta ~300 mil combinaciones",
        model::Budget::Deep => "hasta ~3 millones de combinaciones",
        model::Budget::Max => "hasta ~30 millones de combinaciones",
        model::Budget::All => "todas las combinaciones (sin límite de pool)",
    }
}

fn config_panel(ui: &mut egui::Ui, cat: &WebCatalog, app: &mut WarframeApp) {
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
                    if let Some(first) = cat.weapon_names(s.label()).into_iter().next() {
                        form.weapon_name = first.clone();
                        form.attack_index = cat
                            .weapon(s.label(), &first)
                            .map(|w| w.main_idx)
                            .unwrap_or(0);
                    }
                    form.arcane_name.clear();
                    form.exilus_name.clear();
                    form.progenitor.clear();
                    form.incarnon = [-1, -1, -1];
                    form.forced_names.clear();
                    app.build.result = None;
                }
            }
        });
        let weapon_changed = weapon_combo(ui, cat, &mut form);
        if weapon_changed {
            app.build.result = None;
        }
        if let Some(w) = cat.weapon(form.weapon_slot.label(), &form.weapon_name) {
            ui.horizontal_wrapped(|ui| {
                if !w.cls.is_empty() {
                    badge(ui, &w.cls, CYAN);
                }
                badge(ui, form.weapon_slot.label(), GOLD);
                if w.incarnon {
                    badge(ui, "Incarnon", GOLD);
                }
                if !w.wiki.is_empty() {
                    ui.hyperlink_to("Wiki ↗", &w.wiki);
                }
            });
            if w.entries.len() > 1 {
                let names: Vec<String> = w
                    .entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| {
                        let n = txt(e, "AttackName");
                        if n.is_empty() {
                            format!("Ataque {}", i + 1)
                        } else {
                            n.to_owned()
                        }
                    })
                    .collect();
                ui.horizontal(|ui| {
                    ui.label("Modo de ataque");
                    if combo_index(ui, "build_attack_combo", &mut form.attack_index, &names) {
                        app.build.result = None;
                    }
                });
            }
            let idx = form.attack_index.min(w.entries.len().saturating_sub(1));
            if let Some(entry) = w.entries.get(idx) {
                let calc = calc_entry(entry, &w.slot);
                let mut dmg: f64 = TYPES.iter().map(|t| num(entry, t)).sum();
                if dmg <= 0.0 {
                    dmg = num(entry, "BaseDamage");
                }
                let mag = calc.get("mag").and_then(Value::as_f64);
                let reload = calc.get("reload").and_then(Value::as_f64);
                ui.label(
                    RichText::new(format!(
                        "{} · daño {} · {} disp/s · cargador {} · recarga {}",
                        txt(entry, "Trigger"),
                        fmt_num(dmg, 1),
                        fmt_num(num(&calc, "rate"), 2),
                        mag.map(|m| format!("{m:.0}"))
                            .unwrap_or_else(|| "—".to_owned()),
                        reload
                            .map(|r| format!("{r:.1}s"))
                            .unwrap_or_else(|| "—".to_owned())
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
            }
            incarnon_panel(ui, cat, &mut form);
        }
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
        if enemy_panel(ui, cat, &mut form) {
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
        if let Some(w) = cat.weapon(form.weapon_slot.label(), &form.weapon_name) {
            let arcanes = usable_arcane_names(cat, &w);
            let mut options = vec!["(ninguno)".to_owned()];
            options.extend(arcanes);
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
                if let Some(note) = arcane_note(cat, &form.arcane_name) {
                    if !note.is_empty() {
                        ui.label(RichText::new(note).size(11.5).color(MUTED));
                    }
                }
                let resp = ui.checkbox(&mut form.arcane_active, "Condiciones del arcano activas");
                if resp.changed() {
                    app.build.result = None;
                }
            }
            let exilus_mods = exilus_names(cat, &w);
            if !exilus_mods.is_empty() {
                let mut ex_opts = vec!["(ninguno)".to_owned()];
                ex_opts.extend(exilus_mods.iter().cloned());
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
                    let note = mod_note(cat, &form.exilus_name)
                        .filter(|n| !n.is_empty())
                        .unwrap_or(
                            "Ranura Exilus informativa: no altera el daño a un objetivo único.",
                        );
                    ui.label(RichText::new(note).size(11.0).color(MUTED));
                }
            }
            if is_adversary_weapon(&w.name) {
                let opts = [
                    "(ninguno)",
                    "Impact",
                    "Heat",
                    "Cold",
                    "Electricity",
                    "Toxin",
                    "Magnetic",
                    "Radiation",
                ]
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
                let changed = ui
                    .push_id("build_riven_form", |ui| riven_form(ui, &mut form.riven))
                    .inner;
                if changed {
                    app.build.result = None;
                }
            }
            ui.separator();
            ui.label(RichText::new("Mods forzados").strong().color(TEXT));
            let idx = form.attack_index.min(w.entries.len().saturating_sub(1));
            let names = forced_mod_options_for(cat, &w, idx, form.cond, form.weak);
            let riven_active = form.use_riven && {
                let rv = riven_state_from_stats(&form.riven);
                riven_has_stats(&rv)
            };
            let max_forced = 8usize.saturating_sub(usize::from(riven_active));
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
            "Cálculo rápido (menos runs Monte Carlo finales)",
        );
        ui.horizontal(|ui| {
            ui.label("Presupuesto exhaustivo");
            ui.add(
                egui::DragValue::new(&mut app.build.exhaustive_budget)
                    .range(100.0..=50_000_000.0)
                    .speed(1000.0),
            );
        });
        let tier = budget_from_number(app.build.exhaustive_budget);
        ui.label(
            RichText::new(format!(
                "Búsqueda exhaustiva: {} · {} (≤300k Fast, ≤3M Deep, ≤30M Maximum, >30M Complete)",
                tier.label(),
                budget_tier_text(tier)
            ))
            .size(11.0)
            .color(MUTED),
        );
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
            if let Some(p) = app.build.exhaustive_progress {
                ui.add_space(2.0);
                ui.add(
                    egui::ProgressBar::new(p.fraction.clamp(0.0, 1.0) as f32)
                        .text(format!("{:.0}%", p.fraction * 100.0)),
                );
                ui.label(
                    RichText::new(format!(
                        "{} combinaciones probadas · {} s{}",
                        fmt_num(p.tested as f64, 0),
                        fmt_num(p.elapsed, 0),
                        p.eta
                            .map(|e| format!(" · ~{} s restantes", fmt_num(e, 0)))
                            .unwrap_or_default()
                    ))
                    .size(11.0)
                    .color(MUTED),
                );
            }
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
}

/* ---------- result rendering ---------- */

fn fmt_ttk(v: f64, capped: bool) -> String {
    if !v.is_finite() {
        return "∞".to_owned();
    }
    let base = if v >= 600.0 {
        format!("{:.1} min", v / 60.0)
    } else if v >= 100.0 {
        format!("{v:.0} s")
    } else {
        format!("{v:.1} s")
    };
    if capped { format!("~{base}") } else { base }
}

fn pct_change(new: f64, old: f64) -> Option<String> {
    if old > 0.0 && new > 0.0 && old.is_finite() && new.is_finite() {
        let ch = new / old - 1.0;
        if ch.abs() > 0.0005 {
            return Some(format!("{:+.0}%", ch * 100.0));
        }
    }
    None
}

fn status_effect_text(k: &str, res: &BuildResult) -> String {
    let st = &res.steady.steady_state;
    match k {
        "Viral" => format!("Daño a salud ×{:.2} de media", st.viral_e),
        "Corrosive" => format!("Armadura −{:.0}% de media", st.e_corr * 100.0),
        "Heat" => format!(
            "Quema 50%/tick ×6; armadura −50% el {:.0}% del tiempo",
            st.p_heat * 100.0
        ),
        "Cold" => format!("Multiplicador crítico +{:.2} de media", st.e_cold),
        "Puncture" => format!("Prob. crítico +{:.0}% de media", st.e_pun * 100.0),
        "Magnetic" => {
            let mult = sim::exp_min(
                res.built.cfg.lam_t[sim::ti("Magnetic")] * 6.0,
                10.0,
                sim::viral_mult,
            );
            format!("Daño a escudo/overguard ×{mult:.2} de media")
        }
        "Tau" => format!("Prob. estado ×{:.2} de media", st.tau_mult),
        "Slash" => "Hemorragia: 35% del daño base por tick ×6, daño verdadero".to_owned(),
        "Toxin" => "Veneno: 50% por tick ×6, ignora escudos".to_owned(),
        "Electricity" => "Shock: 50% por tick ×6".to_owned(),
        "Gas" => "Gas: 50% por tick ×6, máx. 10 pilas".to_owned(),
        "Blast" => "Detona por 30% del daño base tras 1.5 s".to_owned(),
        "Impact" => "Aturde y suma al conteo de estados únicos".to_owned(),
        "Bind" | "Marrow" | "Rend" => {
            "Efecto Tau sin daño en solitario; cuenta como estado único".to_owned()
        }
        _ => "Efecto de estado".to_owned(),
    }
}

fn mod_card(
    ui: &mut egui::Ui,
    index: usize,
    m: &Value,
    melee: bool,
    kinbound: bool,
    sacrificial: bool,
) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(24, 24, 30))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(4.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            let w = ui.available_width().clamp(220.0, 560.0);
            ui.set_max_width(w);
            ui.set_min_width(w);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}.", index + 1))
                        .size(11.0)
                        .color(GOLD),
                );
                let name = txt(m, "name");
                let name = if name.is_empty() { "Mod" } else { name };
                ui.add(egui::Label::new(RichText::new(name).strong().color(TEXT)).truncate());
                if m.get("isRiven") == Some(&Value::Bool(true)) {
                    badge(ui, "Riven", GOLD);
                }
            });
            let fx = fx_text(m, melee, kinbound, sacrificial);
            let note = txt(m, "note");
            let category = txt(m, "category");
            let body = if !fx.is_empty() {
                fx.as_str()
            } else if !note.is_empty() {
                note
            } else {
                category
            };
            if !body.is_empty() {
                ui.add(egui::Label::new(RichText::new(body).size(11.0).color(MUTED)).wrap());
            }
        });
}

fn exhaustive_banner(ui: &mut egui::Ui, x: &ExhaustiveInfo) {
    let verdict = if x.improved {
        format!(
            "Encontró una build que mata un {:.1}% más rápido que la búsqueda rápida.",
            x.gain
        )
    } else {
        "La búsqueda rápida ya había encontrado la mejor build.".to_owned()
    };
    let body = if x.cancelled {
        format!(
            "Detenida tras probar {} combinaciones ({:.1} s). Se muestra la mejor build encontrada. {}",
            fmt_num(x.tested as f64, 0),
            x.seconds,
            verdict
        )
    } else if x.complete {
        format!(
            "Probó todas las formas válidas de llenar {} huecos entre los {} mods disponibles \
             (incompatibles y más de 4 elementales excluidos): {} builds en {:.1} s. {}",
            x.r,
            x.lib,
            fmt_num(x.tested as f64, 0),
            x.seconds,
            verdict
        )
    } else {
        format!(
            "Probó {} combinaciones en {:.1} s usando el mejor pool de {} entre los {} mods \
             disponibles. Una búsqueda completa necesitaría hasta {} combinaciones; sube el \
             presupuesto para ampliar el pool. {}",
            fmt_num(x.tested as f64, 0),
            x.seconds,
            x.pool,
            x.lib,
            fmt_num(x.full_space, 0),
            verdict
        )
    };
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Búsqueda exhaustiva").strong().color(CYAN));
            ui.label(RichText::new(body).color(TEXT));
        });
    });
    ui.add_space(6.0);
}

fn compare_row(
    ui: &mut egui::Ui,
    label: &str,
    stock: String,
    built: String,
    change: Option<String>,
) {
    ui.label(RichText::new(label).color(MUTED));
    ui.label(stock);
    ui.label(RichText::new(built).color(TEXT));
    match change {
        Some(c) => ui.label(RichText::new(c).color(CYAN)),
        None => ui.label(RichText::new("—").color(MUTED)),
    };
    ui.end_row();
}

fn result_view(ui: &mut egui::Ui, res: &BuildResult, analysis: &BuildAnalysis) {
    let cfg = &res.built.cfg;
    let is_melee = res.w.slot == "Melee";
    let pool = sim::get_num(&res.enemy, "pool");

    ui.horizontal(|ui| {
        ui.label(RichText::new("Resultado").size(15.0).strong().color(GOLD));
        if res.exh.is_some() {
            badge(ui, "Exhaustiva", CYAN);
        } else {
            badge(ui, "Precisión primero", GREEN);
        }
        if res.shield_mech {
            badge(ui, "Shield gate ON", ACCENT);
        }
    });
    ui.add_space(4.0);
    egui::Grid::new("build_result_tiles")
        .num_columns(3)
        .spacing(egui::vec2(8.0, 8.0))
        .show(ui, |ui| {
            stat_tile(
                ui,
                "DPS analítico",
                &fmt_num(analysis.analytic.dps, 0),
                CYAN,
            );
            stat_tile(
                ui,
                "DPS directo",
                &fmt_num(analysis.analytic.direct, 0),
                GOLD,
            );
            stat_tile(ui, "DPS DoT", &fmt_num(analysis.analytic.dot, 0), ACCENT);
            ui.end_row();
            stat_tile(
                ui,
                "TTK determinista",
                &fmt_ttk(analysis.deterministic.ttk, analysis.deterministic.capped),
                TEXT,
            );
            let mc_ttk = analysis.monte_carlo.steady_ttk;
            stat_tile(
                ui,
                "TTK Monte Carlo",
                &mc_ttk
                    .map(|t| fmt_ttk(t, false))
                    .unwrap_or_else(|| "—".to_owned()),
                GREEN,
            );
            stat_tile(
                ui,
                "Análisis",
                &format!("{:.0} ms", analysis.elapsed_ms),
                MUTED,
            );
            ui.end_row();
        });
    ui.add_space(6.0);

    if let Some(info) = &res.exh {
        exhaustive_banner(ui, info);
    }

    card(ui, |ui| {
        ui.label(RichText::new("Build elegida").strong().color(TEXT));
        let rho = cfg.p_pellets;
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!(
                    "{} · {} mods en {} ranuras",
                    res.w.name,
                    res.chosen.len(),
                    if is_melee {
                        "Melee"
                    } else {
                        res.w.slot.as_str()
                    }
                ))
                .color(MUTED),
            );
            ui.separator();
            ui.label(
                RichText::new(format!(
                    "ρ {} · cc {} · cm x{:.2} · sc {}",
                    fmt_num(rho, 2),
                    fmt_pct(cfg.cc, 1),
                    cfg.cm,
                    fmt_pct(cfg.sc, 1)
                ))
                .color(MUTED),
            );
        });
        ui.add_space(4.0);
        let kinbound = res
            .chosen
            .iter()
            .filter(|m| txt(m, "set") == "Kinbound")
            .count()
            >= 2;
        let sacrificial = res
            .chosen
            .iter()
            .filter(|m| txt(m, "set") == "Sacrificial")
            .count()
            >= 2;
        for (i, m) in res.chosen.iter().enumerate() {
            mod_card(ui, i, m, is_melee, kinbound, sacrificial);
            ui.add_space(4.0);
        }
        if res.chosen.is_empty() {
            ui.label(RichText::new("Sin mods elegidos.").color(MUTED));
        }
        let elems: Vec<String> = cfg
            .elem_result
            .iter()
            .map(|e| {
                if e.parts.len() > 1 {
                    format!("{} ({})", e.type_, e.parts.join(" + "))
                } else {
                    e.type_.clone()
                }
            })
            .collect();
        if !elems.is_empty() {
            ui.add_space(3.0);
            ui.label(
                RichText::new(format!("Elementos resultantes: {}", elems.join(" · ")))
                    .size(11.5)
                    .color(MUTED),
            );
        }
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Estadísticas de la build")
                .strong()
                .color(TEXT),
        );
        ui.add_space(4.0);
        let st = &res.steady.steady_state;
        egui::Grid::new("build_stats_grid")
            .num_columns(4)
            .spacing(egui::vec2(14.0, 4.0))
            .show(ui, |ui| {
                ui.label(RichText::new("Cadencia").color(MUTED));
                ui.label(format!("{:.2}/s", cfg.rate));
                ui.label(RichText::new("Sostenida").color(MUTED));
                ui.label(format!("{:.2}/s", cfg.r));
                ui.end_row();
                ui.label(RichText::new("Multishot (ρ)").color(MUTED));
                ui.label(format!("{:.2}", cfg.p_pellets));
                ui.label(RichText::new("Cargador / recarga").color(MUTED));
                ui.label(format!(
                    "{} / {}",
                    cfg.mag
                        .map(|m| format!("{m:.0}"))
                        .unwrap_or_else(|| "—".to_owned()),
                    cfg.reload
                        .map(|r| format!("{r:.2}s"))
                        .unwrap_or_else(|| "—".to_owned())
                ));
                ui.end_row();
                ui.label(RichText::new("Crítico").color(MUTED));
                ui.label(format!("{} / x{:.2}", fmt_pct(cfg.cc, 1), cfg.cm));
                ui.label(RichText::new("Estado").color(MUTED));
                ui.label(format!(
                    "{} · proc total {:.2}/s",
                    fmt_pct(cfg.sc, 1),
                    cfg.lam
                ));
                ui.end_row();
                ui.label(RichText::new("Armadura ×").color(MUTED));
                ui.label(format!("{:.2}", st.arm_e));
                ui.label(RichText::new("Viral ×").color(MUTED));
                ui.label(format!("{:.2}", st.viral_e));
                ui.end_row();
                ui.label(RichText::new("Facción ×").color(MUTED));
                ui.label(format!("{:.2}", cfg.fm));
                ui.label(RichText::new("Crítico esperado ×").color(MUTED));
                ui.label(format!("{:.2}", st.crit_e));
                ui.end_row();
            });
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(RichText::new("Reparto de daño").strong().color(TEXT));
        ui.add_space(4.0);
        let max_direct = cfg.a.iter().copied().fold(0.0_f64, f64::max);
        if max_direct > 0.0 {
            ui.label(
                RichText::new("Daño directo por perdigón")
                    .size(12.0)
                    .color(MUTED),
            );
            for (i, name) in TYPES.iter().enumerate() {
                if cfg.a[i] > 1e-9 {
                    bar_row(ui, name, cfg.a[i], max_direct, GOLD);
                }
            }
        }
        let max_dot = res
            .steady
            .steady_per_type
            .iter()
            .map(|t| t.dps)
            .fold(0.0_f64, f64::max);
        if max_dot > 0.0 {
            ui.add_space(4.0);
            ui.label(
                RichText::new("DPS de estado (DoT) por tipo · estado estacionario")
                    .size(12.0)
                    .color(MUTED),
            );
            for t in &res.steady.steady_per_type {
                if t.dps > 1e-9 {
                    bar_row(ui, &t.name, t.dps, max_dot, ACCENT);
                }
            }
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "Analítico: directo {:.0} · DoT {:.0} · total {:.0} DPS · {} \
                 Determinista: {} muertes · {:.3} kills/s",
                analysis.analytic.direct,
                analysis.analytic.dot,
                analysis.analytic.dps,
                if analysis.deterministic.capped {
                    "TTK extrapolado ·"
                } else {
                    ""
                },
                fmt_num(analysis.deterministic.kills, 0),
                analysis.deterministic.rate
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
        let mut rows: Vec<usize> = (0..TYPES.len()).filter(|&i| cfg.lam_t[i] > 1e-6).collect();
        rows.sort_by(|&a, &b| {
            let ca = res.contrib.get(TYPES[a]).copied().unwrap_or(0.0);
            let cb = res.contrib.get(TYPES[b]).copied().unwrap_or(0.0);
            cb.total_cmp(&ca)
        });
        if rows.is_empty() {
            ui.label(
                RichText::new(format!(
                    "Esta build apenas aplica estados (prob. estado {}).",
                    fmt_pct(cfg.sc, 1)
                ))
                .color(MUTED),
            );
        } else {
            egui::Grid::new("build_status_grid")
                .num_columns(8)
                .striped(true)
                .spacing(egui::vec2(10.0, 4.0))
                .show(ui, |ui| {
                    for h in [
                        "Estado",
                        "Proc share",
                        "Procs/s",
                        "Bonus DoT",
                        "DPS DoT",
                        "Pilas",
                        "Ganancia",
                        "Efecto",
                    ] {
                        ui.label(RichText::new(h).color(GOLD));
                    }
                    ui.end_row();
                    for i in rows {
                        let name = TYPES[i];
                        let dot = res.steady.steady_per_type.iter().find(|t| t.name == name);
                        let contrib = res.contrib.get(name).copied();
                        ui.label(RichText::new(name).strong().color(TEXT))
                            .on_hover_text(status_effect_text(name, res));
                        ui.label(format!("{:.0}%", cfg.w[i] * 100.0));
                        ui.label(format!("{:.2}", cfg.lam_t[i]));
                        ui.label(format!("{:+.0}%", cfg.proc_bonus[i] * 100.0));
                        ui.label(
                            dot.map(|t| format!("{:.0}", t.dps))
                                .unwrap_or_else(|| "—".to_owned()),
                        );
                        ui.label(
                            dot.map(|t| format!("{:.1}", t.stacks))
                                .unwrap_or_else(|| "—".to_owned()),
                        );
                        ui.label(
                            contrib
                                .filter(|v| *v > 0.0005)
                                .map(|v| format!("+{:.0}%", v * 100.0))
                                .unwrap_or_else(|| "—".to_owned()),
                        );
                        ui.label(
                            RichText::new(status_effect_text(name, res))
                                .size(11.0)
                                .color(MUTED),
                        );
                        ui.end_row();
                    }
                });
        }
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(RichText::new("Estado de la build").strong().color(TEXT));
        ui.add_space(4.0);
        let enemy_name = txt(&res.enemy, "name");
        let level = num(&res.enemy, "level");
        let input_level = num(&res.enemy, "inputLevel");
        let sp = res
            .enemy
            .get("steelPath")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let eximus = res
            .enemy
            .get("eximus")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        ui.label(
            RichText::new(format!(
                "Objetivo: {} · nivel {:.0}{}{} · salud {} · escudo {} · armadura {} · DR {}% · pool {}",
                enemy_name,
                level,
                if sp {
                    format!(" ({:.0} + 100 Steel Path)", input_level)
                } else {
                    String::new()
                },
                if eximus { " · Eximus" } else { "" },
                fmt_num(num(&res.enemy, "health"), 0),
                fmt_num(num(&res.enemy, "shield"), 0),
                fmt_num(num(&res.enemy, "armor"), 0),
                (num(&res.enemy, "dr") * 100.0).round(),
                fmt_num(pool, 0)
            ))
            .size(11.5)
            .color(MUTED),
        );
        ui.add_space(4.0);
        let ev = &res.built.ev;
        let sev = &res.stock.ev;
        let lift = if res.ev_none.rate > 0.0 {
            (ev.rate / res.ev_none.rate - 1.0) * 100.0
        } else {
            0.0
        };
        ui.label(
            RichText::new(format!(
                "Los efectos de estado hacen que esta build mate un {:.0}% más rápido \
                 (TTK sin estados {} → {}).",
                lift,
                fmt_ttk(res.ev_none.ttk, res.ev_none.capped),
                fmt_ttk(ev.ttk, ev.capped)
            ))
            .color(TEXT),
        );
        if let Some(no_arc) = &res.ev_no_arc {
            let gain_arc = if no_arc.rate > 0.0 {
                (ev.rate / no_arc.rate - 1.0) * 100.0
            } else {
                0.0
            };
            let arc_name = res
                .opts
                .arcane
                .as_ref()
                .map(|a| txt(a, "name"))
                .filter(|n| !n.is_empty())
                .unwrap_or("El arcano");
            let text = if cfg.arc_crit.is_some() {
                format!(
                    "{} eleva la prob. crítico media de {} a {} y la hace matar un {:.0}% más rápido \
                     (TTK sin arcano {} → {}).",
                    arc_name,
                    fmt_pct(cfg.cc, 0),
                    fmt_pct(cfg.cc_avg, 0),
                    gain_arc,
                    fmt_ttk(no_arc.ttk, no_arc.capped),
                    fmt_ttk(ev.ttk, ev.capped)
                )
            } else {
                format!(
                    "{} la hace matar un {:.0}% más rápido (TTK sin arcano {} → {}); stacks al \
                     inicio {:.1} (media {:.1}).",
                    arc_name,
                    gain_arc,
                    fmt_ttk(no_arc.ttk, no_arc.capped),
                    fmt_ttk(ev.ttk, ev.capped),
                    ev.arc_start.unwrap_or(0.0),
                    ev.arc_avg.unwrap_or(0.0)
                )
            };
            ui.label(RichText::new(text).size(11.5).color(MUTED));
        }
        if !res.contrib.is_empty() {
            let mut items: Vec<(&String, &f64)> = res.contrib.iter().collect();
            items.sort_by(|a, b| b.1.total_cmp(a.1));
            let list: Vec<String> = items
                .iter()
                .filter(|(_, v)| **v > 0.0005)
                .map(|(k, v)| format!("{k} +{:.0}%", **v * 100.0))
                .collect();
            if !list.is_empty() {
                ui.label(
                    RichText::new(format!(
                        "Velocidad de muerte ganada por estado (vs. la misma build sin ese estado): {}",
                        list.join(" · ")
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
            }
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new("Stock vs. built (analítico)")
                .strong()
                .color(CYAN),
        );
        egui::Grid::new("stock_built_grid")
            .num_columns(4)
            .striped(true)
            .spacing(egui::vec2(10.0, 4.0))
            .show(ui, |ui| {
                for h in ["Stat", "Stock", "Built", "Cambio"] {
                    ui.label(RichText::new(h).color(GOLD));
                }
                ui.end_row();
                compare_row(
                    ui,
                    "Tiempo de muerte",
                    fmt_ttk(sev.ttk, sev.capped),
                    fmt_ttk(ev.ttk, ev.capped),
                    if sev.ttk.is_finite() && ev.ttk.is_finite() && sev.ttk > 0.0 {
                        pct_change(ev.ttk, sev.ttk)
                    } else {
                        None
                    },
                );
                compare_row(
                    ui,
                    "Muertes / min",
                    fmt_num(60.0 * sev.rate, if 60.0 * sev.rate < 10.0 { 2 } else { 1 }),
                    fmt_num(60.0 * ev.rate, if 60.0 * ev.rate < 10.0 { 2 } else { 1 }),
                    pct_change(ev.rate, sev.rate),
                );
                compare_row(
                    ui,
                    "DPS efectivo vs enemigo",
                    fmt_num(pool * sev.rate, 0),
                    fmt_num(pool * ev.rate, 0),
                    pct_change(ev.rate, sev.rate),
                );
                compare_row(
                    ui,
                    "Procs / s",
                    format!("{:.2}", res.stock.cfg.lam),
                    format!("{:.2}", cfg.lam),
                    pct_change(cfg.lam, res.stock.cfg.lam),
                );
                let crits_stock =
                    res.stock.cfg.cc.min(1.0) * res.stock.cfg.rate * res.stock.cfg.p_pellets;
                let crits_built = cfg.cc.min(1.0) * cfg.rate * cfg.p_pellets;
                compare_row(
                    ui,
                    "Críticos / s",
                    format!("{:.2}", crits_stock),
                    format!("{:.2}", crits_built),
                    pct_change(crits_built, crits_stock),
                );
                compare_row(
                    ui,
                    "Prob. crítico",
                    fmt_pct(res.stock.cfg.cc, 1),
                    fmt_pct(cfg.cc, 1),
                    pct_change(cfg.cc, res.stock.cfg.cc),
                );
                compare_row(
                    ui,
                    "Multiplicador crítico",
                    format!("{:.2}×", res.stock.cfg.cm),
                    format!("{:.2}×", cfg.cm),
                    pct_change(cfg.cm, res.stock.cfg.cm),
                );
                compare_row(
                    ui,
                    "Prob. estado",
                    fmt_pct(res.stock.cfg.sc, 1),
                    fmt_pct(cfg.sc, 1),
                    pct_change(cfg.sc, res.stock.cfg.sc),
                );
                if !is_melee {
                    compare_row(
                        ui,
                        "Perdigones / disparo",
                        format!("{:.2}", res.stock.cfg.p_pellets),
                        format!("{:.2}", cfg.p_pellets),
                        pct_change(cfg.p_pellets, res.stock.cfg.p_pellets),
                    );
                }
                compare_row(
                    ui,
                    if is_melee {
                        "Velocidad de ataque"
                    } else {
                        "Cadencia"
                    },
                    format!("{:.2}", res.stock.cfg.rate),
                    format!("{:.2}", cfg.rate),
                    pct_change(cfg.rate, res.stock.cfg.rate),
                );
                if let (Some(sm), Some(bm)) = (res.stock.cfg.mag, cfg.mag) {
                    compare_row(
                        ui,
                        "Cargador",
                        format!("{sm:.0}"),
                        format!("{bm:.0}"),
                        pct_change(bm, sm),
                    );
                }
                if let (Some(sr), Some(br)) = (res.stock.cfg.reload, cfg.reload) {
                    compare_row(
                        ui,
                        "Recarga (s)",
                        format!("{sr:.2}"),
                        format!("{br:.2}"),
                        pct_change(br, sr),
                    );
                }
            });
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        ui.label(
            RichText::new("Simulación determinista y Monte Carlo")
                .strong()
                .color(TEXT),
        );
        ui.add_space(4.0);
        let det = &analysis.deterministic;
        ui.label(
            RichText::new(format!(
                "Determinista (engageDiscrete): TTK {} · rate {:.3}/s · {} muertes · primer TTK {}{}{}",
                fmt_ttk(det.ttk, det.capped),
                det.rate,
                fmt_num(det.kills, 0),
                det.first_ttk
                    .map(|t| fmt_ttk(t, false))
                    .unwrap_or_else(|| "—".to_owned()),
                det.t_overguard
                    .map(|t| format!(" · Overguard {t:.1} s"))
                    .unwrap_or_default(),
                det.t_shield
                    .map(|t| format!(" · Escudo {t:.1} s"))
                    .unwrap_or_default()
            ))
            .size(11.5)
            .color(MUTED),
        );
        if det.arc_start != 0.0 || det.arc_avg != 0.0 {
            ui.label(
                RichText::new(format!(
                    "Stacks del arcano (determinista): inicio {:.1} · media {:.1}",
                    det.arc_start, det.arc_avg
                ))
                .size(11.5)
                .color(MUTED),
            );
        }
        ui.add_space(4.0);
        let mc = &analysis.monte_carlo;
        ui.label(
            RichText::new(format!(
                "Monte Carlo (fightSim, semilla 1, horizonte {:.0} s, {} runs): TTK estable {} · \
                 rate {:.3}/s · {} muertes (p10 {:.1} – p90 {:.1}) · {:.0}% de runs logran matar · \
                 TTK medio {} · primer TTK {} · muestras estables {}",
                mc.t_max,
                mc.runs,
                mc.steady_ttk
                    .map(|t| fmt_ttk(t, false))
                    .unwrap_or_else(|| "—".to_owned()),
                mc.steady_rate,
                fmt_num(mc.kills, 1),
                mc.kills_p10,
                mc.kills_p90,
                mc.killed_runs * 100.0,
                mc.ttk
                    .map(|t| fmt_ttk(t, false))
                    .unwrap_or_else(|| "—".to_owned()),
                mc.first_ttk
                    .map(|t| fmt_ttk(t, false))
                    .unwrap_or_else(|| "—".to_owned()),
                mc.steady_samples.len()
            ))
            .size(11.5)
            .color(MUTED),
        );
        if !mc.procs.is_empty() {
            let mut procs: Vec<(&String, &f64)> =
                mc.procs.iter().filter(|(_, v)| **v > 1e-6).collect();
            procs.sort_by(|a, b| b.1.total_cmp(a.1));
            if !procs.is_empty() {
                let list: Vec<String> = procs
                    .iter()
                    .map(|(k, v)| format!("{k} {:.2}/s", **v))
                    .collect();
                ui.label(
                    RichText::new(format!("Procs simulados (media): {}", list.join(" · ")))
                        .size(11.5)
                        .color(MUTED),
                );
            }
        }
        let buff_rows = dynamic_buff_report(cfg, Some(&mc.buff_stats));
        if !buff_rows.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Stacks alcanzados durante la simulación (todas las {} runs):",
                    mc.runs
                ))
                .size(11.5)
                .color(CYAN),
            );
            for row in buff_rows {
                ui.label(
                    RichText::new(format!("{}: {} = {}", row.name, row.head, row.detail))
                        .size(11.0)
                        .color(MUTED),
                )
                .on_hover_text(row.hint);
            }
        }
    });
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let Some(cat) = app.web else {
        ui.add_space(12.0);
        card(ui, |ui| {
            ui.colored_label(
                ui.visuals().error_fg_color,
                "El catálogo del motor exacto no está disponible.",
            );
        });
        return;
    };
    let loading = app.build.loading;
    let elapsed = app.elapsed_secs(app.build.started);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.heading(RichText::new("Build optimizer").size(24.0).color(TEXT));
                ui.label(
                    RichText::new(
                        "Motor exacto: analítico + cribado determinista + carrera Monte Carlo",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(6.0);
            let result_w = (ui.ctx().content_rect().width() * 0.47).clamp(360.0, 640.0) - 12.0;
            ui.columns(2, |cols| {
                egui::ScrollArea::vertical()
                    .id_salt("build_config_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[0], |ui| {
                        config_panel(ui, cat, app);
                    });
                egui::ScrollArea::vertical()
                    .id_salt("build_result_scroll")
                    .auto_shrink([false, false])
                    .show(&mut cols[1], |ui| {
                        ui.set_max_width(result_w);
                        if let Some(outcome) = app.build.result.clone() {
                            result_view(ui, &outcome.result, &outcome.analysis);
                        } else if loading {
                            card(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.label(
                                        RichText::new("Optimizando build y simulando…")
                                            .size(15.0)
                                            .color(GOLD),
                                    );
                                    ui.label(
                                        RichText::new(format!("{elapsed:.1} s")).color(MUTED),
                                    );
                                });
                                if let Some(p) = app.build.exhaustive_progress {
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::ProgressBar::new(p.fraction.clamp(0.0, 1.0) as f32)
                                            .text(format!("{:.0}%", p.fraction * 100.0)),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} combinaciones probadas · pool {} de {} mods · {} huecos · {} s{}",
                                            fmt_num(p.tested as f64, 0),
                                            p.pool,
                                            p.lib,
                                            p.r,
                                            fmt_num(p.elapsed, 0),
                                            p.eta
                                                .map(|e| format!(" · ~{} s restantes", fmt_num(e, 0)))
                                                .unwrap_or_default()
                                        ))
                                        .size(11.5)
                                        .color(MUTED),
                                    );
                                }
                                ui.add_space(4.0);
                                ui.label(RichText::new("El motor exacto busca los mejores mods con haz analítico, el simulador determinista criba las finalistas y la carrera Monte Carlo decide la ganadora con tiradas reales. Después se ejecuta el análisis determinista y Monte Carlo de la build elegida.").size(12.0).color(MUTED));
                            });
                        } else if let Some(err) = &app.build.error {
                            card(ui, |ui| {
                                ui.colored_label(ui.visuals().error_fg_color, err);
                            });
                        } else {
                            card(ui, |ui| {
                                ui.label(
                                    RichText::new("Aún no hay resultados")
                                        .size(15.0)
                                        .strong()
                                        .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.label(RichText::new("Elige arma, enemigo y opciones a la izquierda y pulsa «Optimizar y simular». La build ganadora aparecerá aquí con DPS analítico/directo/DoT, TTK determinista y Monte Carlo, los mods elegidos, estadísticas, reparto de daño y estados esperados.").color(MUTED));
                                ui.add_space(4.0);
                                ui.label(RichText::new("El cálculo usa el port nativo exacto del motor web y se ejecuta en hilos nativos; puedes seguir moviendo la ventana mientras trabaja.").size(11.5).color(MUTED));
                            });
                        }
                    });
            });
        });
}
