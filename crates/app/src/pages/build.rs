use std::collections::BTreeMap;

use eframe::egui::{self, Color32, RichText, Stroke};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::riven_stats::{RivenClass, validate_riven_stats};
use warframe_core::web_engine::compare::riven_has_stats;
use warframe_core::web_engine::marginal::MarginalEstimate;
use warframe_core::web_engine::model::{
    self, BuildResult, ExhaustiveInfo, fx_text, is_adversary_weapon,
};
use warframe_core::web_engine::sim::{self, TYPES};
use warframe_core::web_engine::{WebCatalog, calc_entry, dynamic_buff_report};

use crate::app::WarframeApp;
use crate::state::{
    BuildForm, BuildLive, BuildOutcome, budget_from_number, exilus_names, faction_stat_note,
    forced_mod_options_for, format_live_metric, goal_label, mod_note, riven_state_from_stats,
};
use crate::theme::{ACCENT, BORDER, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    arcane_slot, badge, bar_row, card, combo, combo_index, combo_search, enemy_picker, fmt_num,
    fmt_pct, live_mods, primary_button, riven_form, stat_line, stat_tile, weak_selector,
};

fn num(v: &Value, k: &str) -> f64 {
    sim::get_num(v, k)
}

fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

fn weapon_combo(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut BuildForm) -> bool {
    let names = cat.weapon_names(form.weapon_slot.label());
    if combo_search(
        ui,
        "build_weapon_combo",
        &mut form.weapon_name,
        &names,
        280.0,
    ) {
        form.attack_index = cat
            .weapon(form.weapon_slot.label(), &form.weapon_name)
            .map(|w| w.main_idx)
            .unwrap_or(0);
        form.arcane_name.clear();
        form.exilus_name.clear();
        form.progenitor.clear();
        form.incarnon = [-1, -1, -1];
        form.forced_names.clear();
        return true;
    }
    false
}

fn enemy_panel(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut BuildForm) -> bool {
    let mut changed = enemy_picker(ui, "build", cat, &mut form.enemy);
    ui.horizontal_wrapped(|ui| {
        changed |= weak_selector(ui, "build_weak_sel", &mut form.weak);
    });
    ui.horizontal_wrapped(|ui| {
        changed |= ui.checkbox(&mut form.cond, "Mods condicionales").changed();
        changed |= ui
            .checkbox(&mut form.reload, "Incluir tiempo de recarga")
            .changed();
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("Duración del combate");
        for (secs, label) in [
            (30.0, "30 s"),
            (60.0, "1 min"),
            (120.0, "2 min"),
            (300.0, "5 min"),
        ] {
            let selected = (form.t - secs).abs() < 1e-9;
            if ui.selectable_label(selected, label).clicked() && !selected {
                form.t = secs;
                changed = true;
            }
        }
    });
    ui.label(
        RichText::new(
            "La duración se usa en la simulación de combate y en el análisis. Los mods \
             condicionales (Galvanized, on-kill, aiming…) se cuentan activos a pilas completas; \
             las condiciones del arcano tienen sus propios controles en la ranura del arcano.",
        )
        .size(11.0)
        .color(MUTED),
    );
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
    let before = serde_json::to_value(&form).ok();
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
            ui.label(RichText::new("Arcano").strong().color(TEXT));
            let arc_changed = arcane_slot(
                ui,
                "build",
                cat,
                &w,
                &mut form.arcane_name,
                &mut form.arc_state,
                true,
                &mut form.auto_arc,
                "Necesita un Adaptador de Arcano.",
            );
            if arc_changed {
                app.build.result = None;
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
                    if ui
                        .checkbox(&mut form.auto_elem, "Progenitor automático")
                        .changed()
                    {
                        app.build.result = None;
                    }
                });
                ui.label(
                    RichText::new(
                        "Kuva / Coda / Tenet: +25–60% de un elemento según el daño base; se usa \
                         el máximo 60%. Con «Progenitor automático» se prueban los 7 elementos y \
                         se elige el de mayor puntuación del objetivo elegido (no ejecuta \
                         búsqueda exhaustiva).",
                    )
                    .size(11.0)
                    .color(MUTED),
                );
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
                let class = RivenClass::from_weapon(&w);
                let changed = ui
                    .push_id("build_riven_form", |ui| {
                        riven_form(ui, &mut form.riven, class)
                    })
                    .inner;
                if changed {
                    app.build.result = None;
                }
                for issue in validate_riven_stats(class, &form.riven) {
                    ui.label(
                        RichText::new(if issue.blocking {
                            format!("Riven: {}", issue.message)
                        } else {
                            format!("Riven (aviso, se aplica igualmente): {}", issue.message)
                        })
                        .size(10.5)
                        .color(if issue.blocking { ACCENT } else { GOLD }),
                    );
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
        ui.label(
            RichText::new("Objetivo del optimizador")
                .size(15.0)
                .strong()
                .color(GOLD),
        );
        ui.add_space(2.0);
        let goal_opts = model::goals();
        ui.horizontal_wrapped(|ui| {
            for (key, label, _) in &goal_opts {
                if ui.selectable_label(form.goal == *key, *label).clicked() && form.goal != *key {
                    form.goal = (*key).to_owned();
                    app.build.result = None;
                }
            }
        });
        if let Some((_, _, desc)) = goal_opts.iter().find(|(k, _, _)| *k == form.goal) {
            ui.label(RichText::new(*desc).size(11.0).color(MUTED));
        }
        ui.label(
            RichText::new(
                "TTK maximiza las muertes por segundo (1/TTK); «solo directo (sin DoT)» cuenta \
                 únicamente el daño directo de los impactos, sin ticks de estado. Los objetivos de \
                 disparo/perdigón maximizan el daño directo efectivo de un disparo o de un solo \
                 perdigón (sin multiplicar por perdigones base ni multishot) contra la capa actual \
                 del objetivo (sobre-guardia > escudo + toxina > salud tras armadura), sin DoTs, \
                 cadencia, recarga ni munición: «stacks completos» cuenta todos los estados del \
                 objetivo y bonos condicionales al máximo; «en frío» no cuenta ningún stack.",
            )
            .size(10.5)
            .color(MUTED),
        );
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
        if app.build.pending && !loading {
            ui.label(
                RichText::new("Hay cambios sin simular · pulsa «Optimizar y simular»")
                    .size(11.5)
                    .color(GOLD),
            );
        }
    });
    let changed = before != serde_json::to_value(&form).ok();
    app.build.form = form;
    if changed {
        app.build.pending = true;
    }
    if run {
        app.build.pending = false;
        app.start_build(ui.ctx(), false);
    }
    if run_exh {
        app.build.pending = false;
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

fn js_num(v: f64) -> String {
    if v.is_nan() {
        "NaN".to_owned()
    } else if v.is_infinite() {
        if v > 0.0 { "Infinity" } else { "-Infinity" }.to_owned()
    } else if v == 0.0 {
        "0".to_owned()
    } else {
        format!("{v}")
    }
}

fn fmt_gain_value(gain: f64) -> String {
    if gain.abs() >= 1000.0 {
        format!("{:.1}k", gain / 1000.0)
    } else {
        format!("{gain:.1}")
    }
}

fn fmt_gain_ci(ci: Option<f64>) -> String {
    match ci {
        Some(c) if c.is_finite() => {
            if c < 0.05 {
                "<0.1".to_owned()
            } else if c >= 1000.0 {
                format!("{:.1}k", c / 1000.0)
            } else {
                format!("{c:.1}")
            }
        }
        _ => String::new(),
    }
}

fn marginal_label(est: &MarginalEstimate) -> String {
    match est.gain {
        None => "(n/a % DPS)".to_owned(),
        Some(g) => {
            let ci = fmt_gain_ci(est.ci);
            let sign = if g >= 0.0 { "+" } else { "" };
            if ci.is_empty() {
                format!("({sign}{}% DPS)", fmt_gain_value(g))
            } else {
                format!("({sign}{}% DPS ±{ci})", fmt_gain_value(g))
            }
        }
    }
}

fn marginal_tooltip(est: &MarginalEstimate, horizon: f64, running: bool, noun: &str) -> String {
    if est.gain.is_none() {
        return format!(
            "Simulated paired marginal could not be estimated: no paired run killed on both sides \
             ({}/{} valid) at a {} s horizon with 5 warm-up kills.",
            est.valid,
            est.runs,
            js_num(horizon)
        );
    }
    let gain = est.gain.unwrap_or(0.0);
    let ci_text = fmt_gain_ci(est.ci);
    let ci_title = if ci_text.is_empty() {
        "not estimable yet".to_owned()
    } else {
        format!("±{ci_text}")
    };
    format!(
        "Simulated paired marginal with the same shot-by-shot fightSim engine that chooses the \
         build. This {noun} changes kill-speed (effective DPS vs the same enemy) by {}{}% \
         relative to the same build without it (kill-speed ratio {:.2}x). Computed run by run as \
         T_without / T_with - 1 over {} common-seed paired runs ({} valid; horizon {} s, 5 \
         warm-up kills, trace off), 95% CI {} percentage points{}{}{}. Marginal contributions are \
         not additive across slots and are not normalized to the unmodded weapon.",
        if gain >= 0.0 { "+" } else { "" },
        fmt_gain_value(gain),
        1.0 + gain / 100.0,
        est.runs,
        est.valid,
        js_num(horizon),
        ci_title,
        if est.at_max {
            "; reached the 192-run cap"
        } else {
            ""
        },
        if est.converged {
            "; confidence target reached"
        } else {
            ""
        },
        if running { "; still refining" } else { "" }
    )
}

fn show_marginal(
    ui: &mut egui::Ui,
    est: Option<&MarginalEstimate>,
    horizon: f64,
    running: bool,
    noun: &str,
) {
    let Some(est) = est else {
        return;
    };
    ui.label(
        RichText::new(marginal_label(est))
            .size(11.5)
            .color(if running { GOLD } else { MUTED }),
    )
    .on_hover_text(marginal_tooltip(est, horizon, running, noun));
}

fn change_pct(built: f64, stock: f64, lower_is_better: bool) -> Option<(String, Color32)> {
    if stock > 0.0 && built > 0.0 && stock.is_finite() && built.is_finite() {
        let ch = built / stock - 1.0;
        if ch.abs() > 0.0005 {
            let better = if lower_is_better { ch < 0.0 } else { ch > 0.0 };
            let text = format!("{}{:.0}%", if ch > 0.0 { "+" } else { "" }, ch * 100.0);
            return Some((text, if better { GREEN } else { ACCENT }));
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
            format!("Daño a escudos/sobreescudos ×{mult:.2} de media")
        }
        "Tau" => format!("Prob. estado ×{:.2} de media", st.tau_mult),
        "Slash" => {
            "Hemorragia: 35% del daño base por tick ×6, daño verdadero (ignora armadura y debilidades)"
                .to_owned()
        }
        "Toxin" => "Veneno: 50% por tick ×6, ignora escudos".to_owned(),
        "Electricity" => "Shock: 50% por tick ×6".to_owned(),
        "Gas" => "Nube de gas: 50% por tick ×6, máx. 10 pilas".to_owned(),
        "Blast" => "Detona por 30% del daño base tras 1.5 s".to_owned(),
        "Impact" => "Aturde y suma al conteo de estados únicos".to_owned(),
        "Bind" | "Marrow" | "Rend" => {
            "Efecto Tau sin daño en solitario; cuenta como estado único".to_owned()
        }
        _ => "Sin efecto de daño en solitario modelado".to_owned(),
    }
}

fn toggle_disabled_mod(app: &mut WarframeApp, name: &str, disabled: bool) {
    if disabled {
        app.build.form.disabled_mods.remove(name);
    } else {
        app.build.form.disabled_mods.insert(name.to_owned());
    }
    app.build.pending = true;
}

fn mod_card(
    ui: &mut egui::Ui,
    index: usize,
    m: &Value,
    melee: bool,
    kinbound: bool,
    sacrificial: bool,
    marginal: Option<(&MarginalEstimate, f64, bool)>,
    disabled: bool,
) -> bool {
    let mut toggle = false;
    let is_riven = m.get("isRiven") == Some(&Value::Bool(true));
    egui::Frame::NONE
        .fill(Color32::from_rgb(24, 24, 30))
        .stroke(Stroke::new(1.0, if disabled { ACCENT } else { BORDER }))
        .corner_radius(4.0)
        .inner_margin(8.0)
        .show(ui, |ui| {
            let w = ui.available_width().clamp(220.0, 560.0);
            ui.set_max_width(w);
            ui.set_min_width(w);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("{}.", index + 1))
                        .size(11.0)
                        .color(GOLD),
                );
                let name = txt(m, "name");
                let name = if name.is_empty() { "Mod" } else { name };
                let color = if disabled { MUTED } else { TEXT };
                ui.add(egui::Label::new(RichText::new(name).strong().color(color)).truncate());
                if is_riven {
                    badge(ui, "Riven", GOLD);
                }
                if disabled {
                    badge(ui, "No lo tienes", ACCENT);
                }
                if let Some((est, horizon, running)) = marginal {
                    show_marginal(
                        ui,
                        Some(est),
                        horizon,
                        running,
                        if is_riven { "Riven" } else { "mod" },
                    );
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
            if !is_riven {
                let label = if disabled { "Lo tengo" } else { "No lo tengo" };
                let resp = ui.small_button(label).on_hover_text(if disabled {
                    "Márcalo como poseído para que el autobuild pueda volver a usarlo."
                } else {
                    "Márcalo como no poseído: el autobuild lo omitirá al simular."
                });
                if resp.clicked() {
                    toggle = true;
                }
            }
        });
    toggle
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
    change: Option<(String, Color32)>,
) {
    ui.label(RichText::new(label).color(MUTED));
    ui.label(stock);
    ui.label(RichText::new(built).color(TEXT));
    match change {
        Some((c, color)) => ui.label(RichText::new(c).color(color)),
        None => ui.label(RichText::new("—").color(MUTED)),
    };
    ui.end_row();
}

fn mod_is_elem(m: &Value) -> bool {
    sim::get_truthy_num(m, "elem").is_some()
}

fn fight_stat_tile(ui: &mut egui::Ui, label: &str, value: &str, color: Color32, sub: Option<&str>) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(24, 24, 30))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(5.0)
        .inner_margin(9.0)
        .show(ui, |ui| {
            ui.set_min_width(160.0);
            ui.set_max_width(160.0);
            ui.vertical(|ui| {
                ui.set_max_width(160.0);
                ui.add(egui::Label::new(RichText::new(label).size(11.0).color(MUTED)).wrap());
                ui.add(
                    egui::Label::new(RichText::new(value).size(17.0).strong().color(color)).wrap(),
                );
                if let Some(s) = sub {
                    if !s.is_empty() {
                        ui.add(egui::Label::new(RichText::new(s).size(10.5).color(MUTED)).wrap());
                    }
                }
            });
        });
}

fn dps_chart(ui: &mut egui::Ui, dps: &[f64], t_max: f64) {
    if dps.is_empty() {
        return;
    }
    let max = dps
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(0.0_f64, f64::max);
    let max = if max > 0.0 { max } else { 1.0 };
    ui.label(
        RichText::new("DPS por segundo · run #1 representativa")
            .size(11.5)
            .color(CYAN),
    );
    let width = ui.available_width().clamp(240.0, 640.0);
    let (rect, _resp) = ui.allocate_exact_size(egui::vec2(width, 120.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, Color32::from_rgb(18, 18, 23));
    let grid = Stroke::new(1.0, Color32::from_rgb(44, 44, 54));
    for frac in [0.25_f32, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * frac;
        painter.line_segment(
            [
                egui::pos2(rect.left() + 2.0, y),
                egui::pos2(rect.right() - 2.0, y),
            ],
            grid,
        );
    }
    painter.line_segment(
        [
            egui::pos2(rect.left() + 2.0, rect.bottom() - 1.0),
            egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0),
        ],
        grid,
    );
    let n = dps.len();
    let mut pts: Vec<egui::Pos2> = Vec::with_capacity(n);
    for (i, v) in dps.iter().enumerate() {
        let xf = if n > 1 {
            i as f32 / (n - 1) as f32
        } else {
            0.0
        };
        let v = if v.is_finite() { *v } else { 0.0 };
        let yf = (v / max).clamp(0.0, 1.0) as f32;
        pts.push(egui::pos2(
            rect.left() + 2.0 + xf * (rect.width() - 4.0),
            rect.bottom() - 2.0 - yf * (rect.height() - 4.0),
        ));
    }
    for w in pts.windows(2) {
        painter.line_segment([w[0], w[1]], Stroke::new(1.5, CYAN));
    }
    painter.text(
        egui::pos2(rect.left() + 6.0, rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        format!("máx {} /s", fmt_num(max, 0)),
        egui::FontId::proportional(10.0),
        MUTED,
    );
    painter.text(
        egui::pos2(rect.right() - 6.0, rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{:.0} s", t_max),
        egui::FontId::proportional(10.0),
        MUTED,
    );
}

fn fight_panel(
    ui: &mut egui::Ui,
    app: &mut WarframeApp,
    res: &BuildResult,
    outcome: &BuildOutcome,
    fight_running: bool,
) {
    let sim = &outcome.fight;
    let t = if outcome.result.t != 0.0 {
        outcome.result.t
    } else {
        60.0
    };
    let t_label = if t >= 120.0 {
        format!("{:.0} min", t / 60.0)
    } else {
        format!("{:.0} s", t)
    };
    let mut run_again = false;
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(format!("Simulación de pelea · {t_label}"))
                    .strong()
                    .color(TEXT),
            );
            ui.label(
                RichText::new(format!(
                    "{:.0} s · {} runs · semilla {} · {:.0} ms",
                    sim.t_max, sim.runs, outcome.fight_seed, outcome.fight_ms
                ))
                .size(11.0)
                .color(MUTED),
            );
            if fight_running {
                ui.spinner();
                ui.label(RichText::new("Simulando…").size(11.5).color(GOLD));
            }
        });
        ui.add_space(4.0);
        let ttk_model = res.built.ev.ttk;
        let ttk_sim = match sim.ttk {
            Some(t) => fmt_ttk(t, false),
            None => "sin muertes".to_owned(),
        };
        let mut ttk_sub = String::new();
        if let Some(first) = sim.first_ttk {
            ttk_sub = format!("primera muerte {}", fmt_ttk(first, false));
        }
        if sim.killed_runs < 1.0 && sim.ttk.is_some() {
            if !ttk_sub.is_empty() {
                ttk_sub.push_str(" · ");
            }
            ttk_sub.push_str(&format!("solo en {:.0}% de runs", sim.killed_runs * 100.0));
        }
        let model_kills = if ttk_model.is_finite() && ttk_model > 0.0 {
            t / ttk_model
        } else {
            0.0
        };
        let ttk_sub_opt = if ttk_sub.is_empty() {
            None
        } else {
            Some(ttk_sub.as_str())
        };
        ui.horizontal(|ui| {
            fight_stat_tile(
                ui,
                &format!("Muertes en {t_label}"),
                &fmt_num(sim.kills, 1),
                CYAN,
                Some(&format!(
                    "típico P10–P90: {}–{}",
                    fmt_num(sim.kills_p10, 1),
                    fmt_num(sim.kills_p90, 1)
                )),
            );
            fight_stat_tile(
                ui,
                "Tiempo de muerte (simulado)",
                &ttk_sim,
                GREEN,
                ttk_sub_opt,
            );
            fight_stat_tile(
                ui,
                "Tiempo de muerte (modelo)",
                &fmt_ttk(ttk_model, res.built.ev.capped),
                TEXT,
                Some(&format!("Muertes modelo: {}", fmt_num(model_kills, 1))),
            );
        });
        if let Some(sm) = &sim.trace.as_ref().and_then(|t| t.summary.as_ref()) {
            let d = &sm.damage;
            let dealt = d.direct + d.dot + d.arcane + d.blast + d.magnetic;
            let run1_dps: f64 = sim.dmg_per_sec.iter().sum::<f64>() / t.max(1.0);
            ui.horizontal(|ui| {
                fight_stat_tile(
                    ui,
                    "Daño efectivo / s (medio)",
                    &fmt_num(dealt / t.max(1.0), 0),
                    GOLD,
                    Some(&format!("run #1: {}/s", fmt_num(run1_dps, 0))),
                );
                fight_stat_tile(
                    ui,
                    "Crítico",
                    &fmt_pct(sm.crit_rate, 1),
                    ACCENT,
                    Some(&format!("{:.0} disparos / run", sm.shots)),
                );
                fight_stat_tile(
                    ui,
                    "Recargas (run #1)",
                    &format!("{}", sim.reload_events.len()),
                    CYAN,
                    Some(&format!("{:.1} s recargando / run", sm.reload_time)),
                );
            });
        }
        if let Some(sm) = &sim.trace.as_ref().and_then(|t| t.summary.as_ref()) {
            let d = &sm.damage;
            let dealt = d.direct + d.dot + d.arcane + d.blast + d.magnetic;
            let denom = if dealt > 0.0 { dealt } else { 1.0 };
            let pc = |v: f64| format!("{} ({:.1}%)", fmt_num(v, 0), 100.0 * v / denom);
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Daño repartido (media por run): directo {} · DoT {} · Blast {} · Magnetic break {} · Cascadia Empowered {}",
                    pc(d.direct),
                    pc(d.dot),
                    pc(d.blast),
                    pc(d.magnetic),
                    pc(d.arcane)
                ))
                .size(11.0)
                .color(MUTED),
            );
        }
        let buff_rows = dynamic_buff_report(&res.built.cfg, Some(&sim.buff_stats));
        if !buff_rows.is_empty() {
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "Stacks alcanzados durante la simulación (todas las {} runs):",
                    sim.runs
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
        if sim.trace.is_some() && !sim.dmg_per_sec.is_empty() {
            ui.add_space(4.0);
            dps_chart(ui, &sim.dmg_per_sec, sim.t_max);
        }
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "{} combates simulados ({:.0} ms). Las tarjetas y la lista resumen todas las runs: \
                 cada fila de stacks muestra el mínimo–máximo observado entre todas las runs, el \
                 tope y el rango exacto de la stat a esas pilas (más el valor del tope si no se \
                 alcanzó; pasa el ratón para ver la regla). La gráfica muestra la run #1 \
                 representativa con disparos, recargas, procs y ticks de DoT. El enemigo reaparece \
                 al instante tras cada muerte con estados del objetivo nuevos mientras tus stacks \
                 se conservan. El TTK simulado promedia los intervalos entre muertes (la primera \
                 muerte se muestra aparte), así que suele ser algo mayor que el modelo determinista \
                 por sobre-daño y agrupación de procs{}.",
                sim.runs,
                outcome.fight_ms,
                if res.shield_mech {
                    "; el shield gate y la recarga enemiga están activados"
                } else {
                    ""
                }
            ))
            .size(11.0)
            .color(MUTED),
        );
        ui.add_space(4.0);
        let btn = ui.add_enabled(
            !fight_running,
            egui::Button::new(RichText::new("Ejecutar de nuevo").color(TEXT)),
        );
        if btn
            .on_hover_text("Repite la simulación de pelea con una nueva semilla")
            .clicked()
        {
            run_again = true;
        }
    });
    if run_again {
        let ctx = ui.ctx().clone();
        app.start_fight_again(&ctx);
    }
}

fn result_view(ui: &mut egui::Ui, cat: &WebCatalog, app: &mut WarframeApp, outcome: &BuildOutcome) {
    let res = &outcome.result;
    let analysis = &outcome.analysis;
    let effective = &outcome.effective;
    let cfg = &res.built.cfg;
    let is_melee = res.w.slot == "Melee";
    let pool = sim::get_num(&res.enemy, "pool");
    let marginal: BTreeMap<String, MarginalEstimate> = app.build.marginal.clone();
    let marginal_horizon = app.build.marginal_horizon;
    let marginal_running = app.build.marginal_running;
    let marginal_progress = app.build.marginal_progress;
    let fight_running = app.build.fight_running;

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
        badge(ui, goal_label(&res.goal), CYAN);
    });
    ui.add_space(4.0);
    // Tile grid adapts to the result column width (3 columns on wide windows, 2/1 on narrow
    // logical widths) instead of overflowing the card.
    let mc_ttk = analysis.monte_carlo.steady_ttk;
    let tiles: [(&str, String, egui::Color32); 6] = [
        ("DPS analítico", fmt_num(analysis.analytic.dps, 0), CYAN),
        ("DPS directo", fmt_num(analysis.analytic.direct, 0), GOLD),
        ("DPS DoT", fmt_num(analysis.analytic.dot, 0), ACCENT),
        (
            "TTK determinista",
            fmt_ttk(analysis.deterministic.ttk, analysis.deterministic.capped),
            TEXT,
        ),
        (
            "TTK Monte Carlo",
            mc_ttk
                .map(|t| fmt_ttk(t, false))
                .unwrap_or_else(|| "—".to_owned()),
            GREEN,
        ),
        ("Análisis", format!("{:.0} ms", analysis.elapsed_ms), MUTED),
    ];
    let spacing = ui.spacing().item_spacing.x;
    let tile_w = 145.0;
    let per_row =
        (((ui.available_width() + spacing) / (tile_w + spacing)).floor() as usize).clamp(1, 3);
    for row in tiles.chunks(per_row) {
        ui.horizontal(|ui| {
            for (label, value, color) in row {
                stat_tile(ui, label, value, *color);
            }
        });
    }
    let goal_kind = model::goal_kind(&res.goal);
    if goal_kind == model::GoalKind::TtkDirect {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            stat_tile(
                ui,
                "TTK directo (sin DoT)",
                &fmt_ttk(res.built.ev.ttk, res.built.ev.capped),
                GREEN,
            );
            stat_tile(
                ui,
                "Muertes directas / s",
                &fmt_num(res.built.ev.rate, 2),
                CYAN,
            );
        });
        ui.label(
            RichText::new(
                "Optimizado para «Fastest kill · solo directo (sin DoT)»: el tiempo de muerte \
                 cuenta solo el daño directo de los impactos; los DoTs (Slash, Heat, Toxin, \
                 Electricity, Gas, Blast) no cuentan para matar al objetivo. El DPS analítico, \
                 la simulación de pelea y los marginales de abajo incluyen DoTs como referencia.",
            )
            .size(10.5)
            .color(MUTED),
        );
    } else if goal_kind != model::GoalKind::Ttk {
        let sf = res.shot_full.effective(&res.enemy);
        let sc = res.shot_cold.effective(&res.enemy);
        let sp = res.shot_pellet.effective(&res.enemy);
        let spc = res.shot_pellet_cold.effective(&res.enemy);
        let pellet_goal = matches!(
            goal_kind,
            model::GoalKind::PelletFull | model::GoalKind::PelletCold
        );
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            stat_tile(
                ui,
                "Daño/disparo · stacks completos",
                &fmt_num(sf, 0),
                if goal_kind == model::GoalKind::ShotFull {
                    GREEN
                } else {
                    TEXT
                },
            );
            stat_tile(
                ui,
                "Primer disparo en frío",
                &fmt_num(sc, 0),
                if goal_kind == model::GoalKind::ShotCold {
                    GREEN
                } else {
                    TEXT
                },
            );
            stat_tile(
                ui,
                "Daño/perdigón · stacks completos",
                &fmt_num(sp, 0),
                if goal_kind == model::GoalKind::PelletFull {
                    GREEN
                } else {
                    TEXT
                },
            );
            stat_tile(
                ui,
                "Daño/perdigón en frío",
                &fmt_num(spc, 0),
                if goal_kind == model::GoalKind::PelletCold {
                    GREEN
                } else {
                    TEXT
                },
            );
        });
        ui.label(
            RichText::new(format!(
                "Optimizado para «{}»: daño directo efectivo de {} contra la capa actual del \
                 objetivo (el perdigón no multiplica por perdigones base ni multishot). El DPS/TTK \
                 y la simulación de abajo son referencia del mismo build; el estudio marginal mide \
                 % DPS (TTK) y no el objetivo de disparo.",
                goal_label(&res.goal),
                if pellet_goal {
                    "un perdigón"
                } else {
                    "un disparo"
                }
            ))
            .size(10.5)
            .color(MUTED),
        );
    }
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
            let is_riven = m.get("isRiven") == Some(&Value::Bool(true));
            let name = txt(m, "name");
            let disabled = !is_riven && app.build.form.disabled_mods.contains(name);
            let marg = marginal
                .get(&format!("slot-{i}"))
                .map(|e| (e, marginal_horizon, marginal_running));
            let toggled = mod_card(ui, i, m, is_melee, kinbound, sacrificial, marg, disabled);
            if toggled {
                toggle_disabled_mod(app, name, disabled);
            }
            ui.add_space(4.0);
        }
        if res.chosen.is_empty() {
            ui.label(RichText::new("Sin mods elegidos.").color(MUTED));
        }

        // Exilus slot at the end of the build slots.
        let ex_mod: Option<Value> = if effective.exilus.is_empty() {
            None
        } else {
            cat.family_mods(&model::family_for(&res.w))
                .iter()
                .find(|m| m.get("name").and_then(Value::as_str) == Some(effective.exilus.as_str()))
                .cloned()
        };
        egui::Frame::NONE
            .fill(Color32::from_rgb(24, 24, 30))
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                let w = ui.available_width().clamp(220.0, 560.0);
                ui.set_max_width(w);
                ui.set_min_width(w);
                ui.label(RichText::new("RANURA EXILUS").size(10.5).color(MUTED));
                let ex_name = ex_mod
                    .as_ref()
                    .map(|m| txt(m, "name"))
                    .filter(|n| !n.is_empty())
                    .unwrap_or("(vacía)");
                ui.label(RichText::new(ex_name).strong().color(if ex_mod.is_some() {
                    TEXT
                } else {
                    MUTED
                }));
                let info = model::exilus_info(ex_mod.as_ref());
                if !info.is_empty() {
                    ui.label(RichText::new(info).size(11.0).color(MUTED));
                }
                ui.label(
                    RichText::new(
                        "Necesita un Adaptador de Exilus. Solo los mods Exilus encajan aquí; la \
                         wiki solo lista utilidad (munición, retroceso, zoom, velocidad de \
                         proyectil…), así que no cambia el tiempo de muerte.",
                    )
                    .size(10.5)
                    .color(MUTED),
                );
            });
        ui.add_space(4.0);

        // Arcane slot at the end of the build slots, with its simulated marginal.
        egui::Frame::NONE
            .fill(Color32::from_rgb(24, 24, 30))
            .stroke(Stroke::new(1.0, BORDER))
            .corner_radius(4.0)
            .inner_margin(8.0)
            .show(ui, |ui| {
                let w = ui.available_width().clamp(220.0, 560.0);
                ui.set_max_width(w);
                ui.set_min_width(w);
                ui.label(RichText::new("RANURA DE ARCANO").size(10.5).color(MUTED));
                if effective.arc.is_empty() {
                    ui.label(RichText::new("(sin arcano)").color(MUTED));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(&effective.arc).strong().color(TEXT));
                        if let Some(wiki) = cat
                            .arcane_list()
                            .iter()
                            .find(|a| {
                                a.get("name").and_then(Value::as_str)
                                    == Some(effective.arc.as_str())
                            })
                            .and_then(|a| a.get("wiki"))
                            .and_then(Value::as_str)
                            .filter(|u| !u.is_empty())
                        {
                            ui.hyperlink_to("Wiki ↗", wiki)
                                .on_hover_text(format!("{} en WARFRAME Wiki", effective.arc));
                        }
                        show_marginal(
                            ui,
                            marginal.get("arcane"),
                            marginal_horizon,
                            marginal_running,
                            "arcane",
                        );
                    });
                    let info =
                        model::arcane_info(cat, &res.w, &effective.arc, &effective.arc_state);
                    if !info.is_empty() {
                        ui.label(RichText::new(info).size(11.0).color(MUTED));
                    }
                }
                ui.label(
                    RichText::new("Necesita un Adaptador de Arcano.")
                        .size(10.5)
                        .color(MUTED),
                );
            });
        ui.add_space(4.0);

        if marginal_running {
            let progress = marginal_progress
                .map(|p| format!(" · {} runs emparejados", p.full_runs))
                .unwrap_or_default();
            ui.label(
                RichText::new(format!(
                    "Simulando % DPS emparejado por slot con fightSim (horizonte {} s, 5 muertes \
                     de rampa, hasta 192 runs)…{progress}",
                    js_num(marginal_horizon)
                ))
                .size(11.0)
                .color(GOLD),
            );
        } else if !marginal.is_empty() {
            ui.label(
                RichText::new(format!(
                    "% DPS en cada ranura es un marginal simulado emparejado: ganancia de \
                     velocidad de muerte de esta build frente a la misma build sin esa ranura \
                     (el DPS efectivo escala por el mismo factor; horizonte {} s, 5 muertes de \
                     rampa, IC 95% en cada tooltip). No es aditivo entre ranuras.",
                    js_num(marginal_horizon)
                ))
                .size(11.0)
                .color(MUTED),
            );
        }
        if let Some(eb) = marginal.get("eb") {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Bono Progenitor ({}):",
                        if effective.elem_bonus.is_empty() {
                            "auto"
                        } else {
                            effective.elem_bonus.as_str()
                        }
                    ))
                    .size(11.5)
                    .color(MUTED),
                );
                show_marginal(
                    ui,
                    Some(eb),
                    marginal_horizon,
                    marginal_running,
                    "progenitor bonus",
                );
            });
        }

        let el_order: Vec<&str> = res
            .chosen
            .iter()
            .filter(|m| mod_is_elem(m))
            .map(|m| txt(m, "name"))
            .filter(|n| !n.is_empty())
            .collect();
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
        let natives: Vec<&str> = ["Heat", "Cold", "Electricity", "Toxin"]
            .into_iter()
            .filter(|k| res.base.share[sim::ti(k)] > 0.0)
            .collect();
        if !el_order.is_empty() || !elems.is_empty() || !natives.is_empty() {
            let mut line = String::from("Slots leídos de izquierda a derecha, arriba a abajo.");
            if el_order.len() > 1 {
                line.push_str(&format!(
                    " Coloca los mods elementales en este orden: {}.",
                    el_order.join(" -> ")
                ));
            }
            if !elems.is_empty() {
                line.push_str(&format!(" Elementos resultantes: {}.", elems.join(" · ")));
            }
            if !natives.is_empty() {
                line.push_str(&format!(
                    " Los elementos innatos del arma ({}) cuentan como una 9.ª ranura y se combinan.",
                    natives.join(" + ")
                ));
            }
            ui.add_space(3.0);
            ui.label(RichText::new(line).size(11.5).color(MUTED));
        }
        for s in model::set_summary(cat, &res.chosen) {
            let note = if s.affects {
                "Incluido en el cálculo.".to_owned()
            } else if s.why.is_empty() {
                "No contado.".to_owned()
            } else {
                format!("No contado: {}", s.why)
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Conjunto {}", s.name))
                        .strong()
                        .color(TEXT),
                );
                if !s.wiki.is_empty() {
                    ui.hyperlink_to("Wiki del conjunto ↗", &s.wiki);
                }
                ui.label(
                    RichText::new(format!(
                        "· {} de {} piezas en esta arma (las piezas de Warframe suman): {}. {}",
                        s.n,
                        fmt_num(s.of, 0),
                        s.text,
                        note
                    ))
                    .size(11.0)
                    .color(MUTED),
                );
            });
        }
    });
    ui.add_space(6.0);

    card(ui, |ui| {
        let names: Vec<String> = app.build.form.disabled_mods.iter().cloned().collect();
        ui.label(
            RichText::new(format!(
                "Mods que no tienes{}",
                if names.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", names.len())
                }
            ))
            .strong()
            .color(TEXT),
        );
        if names.is_empty() {
            ui.label(
                RichText::new(
                    "Ninguno. Usa «No lo tengo» en cualquier mod recomendado y el autobuild lo \
                     omitirá al pulsar «Optimizar y simular».",
                )
                .size(11.5)
                .color(MUTED),
            );
        } else {
            ui.label(
                RichText::new(
                    "El autobuild los omite. Pulsa uno cuando lo tengas para recuperarlo (el \
                     resultado actual no cambia hasta simular).",
                )
                .size(11.5)
                .color(MUTED),
            );
            ui.horizontal_wrapped(|ui| {
                for name in &names {
                    if ui
                        .button(format!("{name} · Lo tengo"))
                        .on_hover_text(
                            "Deshabilitado: lo marcaste como no poseído. El autobuild lo omite.",
                        )
                        .clicked()
                    {
                        app.build.form.disabled_mods.remove(name);
                        app.build.pending = true;
                    }
                }
            });
            if ui.button("Los tengo todos").clicked() {
                app.build.form.disabled_mods.clear();
                app.build.pending = true;
            }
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
                .num_columns(6)
                .striped(true)
                .spacing(egui::vec2(8.0, 4.0))
                .show(ui, |ui| {
                    for h in [
                        "Estado",
                        "Proc share",
                        "Procs/s",
                        "Pilas medias",
                        "Efecto",
                        "Ganancia %",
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
                        ui.label(
                            dot.map(|t| format!("{:.1}", t.stacks))
                                .unwrap_or_else(|| "-".to_owned()),
                        );
                        ui.allocate_ui_with_layout(
                            egui::vec2(150.0, 0.0),
                            egui::Layout::top_down(egui::Align::LEFT),
                            |ui| {
                                ui.set_max_width(150.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(status_effect_text(name, res))
                                            .size(11.0)
                                            .color(MUTED),
                                    )
                                    .wrap(),
                                );
                            },
                        );
                        ui.label(
                            contrib
                                .filter(|v| *v > 0.0005)
                                .map(|v| format!("+{:.0}%", v * 100.0))
                                .unwrap_or_else(|| "-".to_owned()),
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
                 (TTK sin estados {} -> {}).",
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
                     (TTK sin arcano {} -> {}).",
                    arc_name,
                    fmt_pct(cfg.cc, 0),
                    fmt_pct(cfg.cc_avg, 0),
                    gain_arc,
                    fmt_ttk(no_arc.ttk, no_arc.capped),
                    fmt_ttk(ev.ttk, ev.capped)
                )
            } else {
                format!(
                    "{} la hace matar un {:.0}% más rápido (TTK sin arcano {} -> {}); stacks al \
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
            RichText::new("Stock vs. construida (analítico)")
                .strong()
                .color(CYAN),
        );
        let s_cfg = &res.stock.cfg;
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
                    change_pct(ev.ttk, sev.ttk, true),
                );
                compare_row(
                    ui,
                    "Muertes / min",
                    fmt_num(60.0 * sev.rate, if 60.0 * sev.rate < 10.0 { 2 } else { 1 }),
                    fmt_num(60.0 * ev.rate, if 60.0 * ev.rate < 10.0 { 2 } else { 1 }),
                    change_pct(60.0 * ev.rate, 60.0 * sev.rate, false),
                );
                compare_row(
                    ui,
                    "DPS efectivo vs enemigo",
                    fmt_num(pool * sev.rate, 0),
                    fmt_num(pool * ev.rate, 0),
                    change_pct(ev.rate, sev.rate, false),
                );
                compare_row(
                    ui,
                    "Procs / s",
                    format!("{:.2}", s_cfg.lam),
                    format!("{:.2}", cfg.lam),
                    change_pct(cfg.lam, s_cfg.lam, false),
                );
                let crits_stock = s_cfg.cc.min(1.0) * s_cfg.rate * s_cfg.p_pellets;
                let crits_built = cfg.cc.min(1.0) * cfg.rate * cfg.p_pellets;
                compare_row(
                    ui,
                    "Críticos / s",
                    format!("{:.2}", crits_stock),
                    format!("{:.2}", crits_built),
                    change_pct(crits_built, crits_stock, false),
                );
                compare_row(
                    ui,
                    "Prob. crítico",
                    fmt_pct(s_cfg.cc, 1),
                    fmt_pct(cfg.cc, 1),
                    change_pct(cfg.cc, s_cfg.cc, false),
                );
                compare_row(
                    ui,
                    "Multiplicador crítico",
                    format!("{:.2}×", s_cfg.cm),
                    format!("{:.2}×", cfg.cm),
                    change_pct(cfg.cm, s_cfg.cm, false),
                );
                compare_row(
                    ui,
                    "Prob. estado",
                    fmt_pct(s_cfg.sc, 1),
                    fmt_pct(cfg.sc, 1),
                    change_pct(cfg.sc, s_cfg.sc, false),
                );
                if !is_melee {
                    compare_row(
                        ui,
                        "Perdigones / disparo",
                        format!("{:.2}", s_cfg.p_pellets),
                        format!("{:.2}", cfg.p_pellets),
                        change_pct(cfg.p_pellets, s_cfg.p_pellets, false),
                    );
                }
                compare_row(
                    ui,
                    if is_melee {
                        "Velocidad de ataque"
                    } else {
                        "Cadencia"
                    },
                    format!("{:.2}", s_cfg.rate),
                    format!("{:.2}", cfg.rate),
                    change_pct(cfg.rate, s_cfg.rate, false),
                );
                if cfg.mag.map(|m| m > 0.0).unwrap_or(false) {
                    if let (Some(sm), Some(bm)) = (s_cfg.mag, cfg.mag) {
                        compare_row(
                            ui,
                            "Cargador",
                            format!("{sm:.0}"),
                            format!("{bm:.0}"),
                            change_pct(bm, sm, false),
                        );
                    }
                    if let (Some(sr), Some(br)) = (s_cfg.reload, cfg.reload) {
                        compare_row(
                            ui,
                            "Recarga (s)",
                            format!("{sr:.2}"),
                            format!("{br:.2}"),
                            change_pct(br, sr, true),
                        );
                    }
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
    ui.add_space(6.0);
    fight_panel(ui, app, res, outcome, fight_running);
}

fn live_build_card(ui: &mut egui::Ui, live: &BuildLive, partial: bool) {
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if partial {
                    "Mejor build encontrada (parcial)"
                } else {
                    "Mejor build en vivo"
                })
                .size(15.0)
                .strong()
                .color(GOLD),
            );
            if partial {
                badge(ui, "parcial", GOLD);
            } else if live.provisional {
                badge(ui, "provisional", CYAN);
            }
            if !live.phase.is_empty() {
                ui.label(
                    RichText::new(format!("Fase: {}", live.phase))
                        .size(12.0)
                        .color(MUTED),
                );
            }
        });
        if let Some(best) = &live.best_label {
            ui.label(RichText::new(best).size(12.5).color(GREEN));
        }
        if let Some(cur) = &live.current {
            ui.label(RichText::new(cur).size(12.0).color(CYAN));
        }
        ui.add_space(2.0);
        if live.mods.is_empty() {
            ui.label(
                RichText::new("Buscando la primera build…")
                    .size(12.5)
                    .color(MUTED),
            );
        } else {
            ui.label(
                RichText::new(format_live_metric(&live.goal, live.score))
                    .strong()
                    .color(TEXT),
            );
            ui.add_space(2.0);
            live_mods(ui, &live.mods);
        }
    });
}

fn result_content(ui: &mut egui::Ui, cat: &WebCatalog, app: &mut WarframeApp) {
    let loading = app.build.loading;
    let elapsed = app.elapsed_secs(app.build.started);
    if let Some(outcome) = app.build.result.clone() {
        result_view(ui, cat, app, &outcome);
        return;
    }
    if loading {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new("Optimizando build y simulando…")
                        .size(15.0)
                        .color(GOLD),
                );
                ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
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
        ui.add_space(6.0);
    }
    if let Some(live) = app.build.live.clone() {
        if loading || app.build.partial {
            live_build_card(ui, &live, !loading);
            ui.add_space(6.0);
        }
    }
    if let Some(err) = &app.build.error {
        card(ui, |ui| {
            ui.colored_label(ui.visuals().error_fg_color, err);
        });
    } else if !loading && app.build.live.is_none() {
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
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading(RichText::new("Build optimizer").size(24.0).color(TEXT));
                ui.label(
                    RichText::new(
                        "Motor exacto: analítico + cribado determinista + carrera Monte Carlo",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(6.0);
            // Side-by-side on normal windows; stacked on high zoom / narrow logical widths so
            // neither column overlaps the other.
            if ui.available_width() < 900.0 {
                config_panel(ui, cat, app);
                ui.add_space(10.0);
                result_content(ui, cat, app);
            } else {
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
                            result_content(ui, cat, app);
                        });
                });
            }
        });
}
