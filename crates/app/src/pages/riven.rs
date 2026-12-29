use eframe::egui::{self, RichText, Stroke};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::riven::RivenStats;
use warframe_core::riven_stats::{RIVEN_STATS, RivenClass, validate_riven_stats};
use warframe_core::web_engine::WebCatalog;
use warframe_core::web_engine::compare::{
    CompareLive, CompareResult, CompareSideLive, ComparedBuild, WinnerKind, riven_has_stats,
};
use warframe_core::web_engine::model::{self, RivenState, fx_text};
use warframe_core::web_engine::sim;

use crate::app::WarframeApp;
use crate::state::{
    RivenForm, faction_keys, faction_stat_note, format_live_metric, riven_state_from_stats,
};
use crate::theme::{ACCENT, BORDER, CARD, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    arcane_slot, badge, card, combo, combo_index, combo_search, fmt_num, live_mods, primary_button,
    riven_form, stat_line, stat_tile, weak_selector,
};

fn num(v: &Value, k: &str) -> f64 {
    sim::get_num(v, k)
}

fn txt<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(Value::as_str).unwrap_or("")
}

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

fn fmt_gain(g: f64) -> String {
    if !g.is_finite() {
        return "—".to_owned();
    }
    if g.abs() >= 1000.0 {
        format!("{:+.1}k", g / 1000.0)
    } else {
        format!("{g:+.1}")
    }
}

fn fmt_ci(ci: Option<f64>) -> String {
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
        _ => "?".to_owned(),
    }
}

fn incarnon_panel(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut RivenForm) {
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
            if combo_index(ui, &format!("riven_inc_{slot}"), &mut pick, &options) {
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

fn config_panel(ui: &mut egui::Ui, cat: &WebCatalog, app: &mut WarframeApp) {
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
                    if let Some(first) = cat.weapon_names(s.label()).into_iter().next() {
                        form.weapon_name = first.clone();
                        form.attack_index = cat
                            .weapon(s.label(), &first)
                            .map(|w| w.main_idx)
                            .unwrap_or(0);
                    }
                    form.arcane_name.clear();
                    form.progenitor.clear();
                    form.incarnon = [-1, -1, -1];
                    dirty = true;
                }
            }
        });
        let names = cat.weapon_names(form.weapon_slot.label());
        if combo_search(
            ui,
            "riven_weapon_combo",
            &mut form.weapon_name,
            &names,
            280.0,
        ) {
            form.attack_index = cat
                .weapon(form.weapon_slot.label(), &form.weapon_name)
                .map(|w| w.main_idx)
                .unwrap_or(0);
            form.arcane_name.clear();
            form.progenitor.clear();
            form.incarnon = [-1, -1, -1];
            dirty = true;
        }
        if let Some(w) = cat.weapon(form.weapon_slot.label(), &form.weapon_name) {
            ui.horizontal_wrapped(|ui| {
                if !w.cls.is_empty() {
                    badge(ui, &w.cls, CYAN);
                }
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
                    if combo_index(ui, "riven_attack_combo", &mut form.attack_index, &names) {
                        dirty = true;
                    }
                });
            }
            incarnon_panel(ui, cat, &mut form);
            ui.separator();
            ui.label(RichText::new("Arcano").strong().color(TEXT));
            let mut auto_dummy = false;
            let arc_changed = arcane_slot(
                ui,
                "riven",
                cat,
                &w,
                &mut form.arcane_name,
                &mut form.arc_state,
                false,
                &mut auto_dummy,
                "Necesita un Adaptador de Arcano. El arcano y sus condiciones se aplican a ambas builds.",
            );
            if arc_changed {
                dirty = true;
            }
            if !form.progenitor.is_empty() || model::is_adversary_weapon(&w.name) {
                ui.label(
                    RichText::new(
                        "El bono Progenitor se conserva en la configuración, pero el \
                         comparador exacto lo limpia para ambas builds (igual que la web).",
                    )
                    .size(11.0)
                    .color(MUTED),
                );
            }
        }
        ui.separator();
        ui.label(RichText::new("Objetivo").strong().color(TEXT));
        let faction_options = faction_keys(cat);
        ui.horizontal(|ui| {
            ui.label("Facción");
            let mut faction = form.enemy.faction.clone();
            if combo(ui, "riven_enemy_faction", &mut faction, &faction_options) {
                form.enemy.faction = faction;
                form.enemy.preset = None;
                if !model::faction_supports_shield(cat, &form.enemy.faction) {
                    form.enemy.shield = 0.0;
                }
                if !model::faction_supports_armor(cat, &form.enemy.faction) {
                    form.enemy.armor = 0.0;
                    form.enemy.armor_cap = 0.0;
                }
                dirty = true;
            }
        });
        let faction_shield = model::faction_supports_shield(cat, &form.enemy.faction);
        let faction_armor = model::faction_supports_armor(cat, &form.enemy.faction);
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
                    .add_enabled(
                        faction_armor,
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
        ui.horizontal_wrapped(|ui| {
            dirty |= ui.checkbox(&mut form.enemy.eximus, "Eximus").changed();
            dirty |= ui
                .checkbox(&mut form.enemy.steel_path, "Steel Path")
                .changed();
            dirty |= ui.checkbox(&mut form.cond, "Mods condicionales").changed();
            dirty |= ui
                .checkbox(&mut form.reload, "Incluir tiempo de recarga")
                .changed();
            dirty |= ui
                .checkbox(&mut form.enemy.shield_gate, "Shield gate / recarga enemiga")
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            dirty |= weak_selector(ui, "riven_weak_sel", &mut form.weak);
        });
        let enemy = form.preview_enemy(cat);
        ui.horizontal_wrapped(|ui| {
            stat_line(ui, "Salud", &fmt_num(num(&enemy, "health"), 0), GOLD);
            ui.separator();
            stat_line(
                ui,
                "Armadura",
                &format!("{:.0}", num(&enemy, "armor")),
                TEXT,
            );
            ui.separator();
            stat_line(ui, "Pool", &fmt_num(num(&enemy, "pool"), 0), CYAN);
        });
        if let Some(note) = faction_stat_note(cat, &form.enemy.faction) {
            if !note.is_empty() {
                ui.label(RichText::new(note).size(11.0).color(MUTED));
            }
        }
    });
    ui.add_space(8.0);
    let class = cat
        .weapon(form.weapon_slot.label(), &form.weapon_name)
        .map(|w| RivenClass::from_weapon(&w))
        .unwrap_or(RivenClass::Rifle);
    card(ui, |ui| {
        ui.label(RichText::new("Riven A").size(15.0).strong().color(GOLD));
        ui.add_space(4.0);
        dirty |= ui
            .push_id("riven_a_form", |ui| riven_form(ui, &mut form.a, class))
            .inner;
        riven_card_status(ui, &form.a, class);
    });
    ui.add_space(8.0);
    card(ui, |ui| {
        ui.label(RichText::new("Riven B").size(15.0).strong().color(CYAN));
        ui.add_space(4.0);
        dirty |= ui
            .push_id("riven_b_form", |ui| riven_form(ui, &mut form.b, class))
            .inner;
        riven_card_status(ui, &form.b, class);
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
    if let Some(err) = &app.riven.error {
        ui.colored_label(ui.visuals().error_fg_color, err);
    }
    app.riven.form = form;
    if dirty {
        app.riven.result = None;
        app.riven.error = None;
    }
}

fn signed_with_unit(raw: &str, unit: &str) -> String {
    let signed = match raw.parse::<f64>() {
        Ok(v) if v > 0.0 => format!("+{raw}"),
        _ => raw.to_owned(),
    };
    match unit {
        "" => signed,
        u => format!("{signed}{u}"),
    }
}

fn riven_card_status(ui: &mut egui::Ui, stats: &RivenStats, class: RivenClass) {
    let rv = riven_state_from_stats(stats);
    if !riven_has_stats(&rv) {
        ui.label(
            RichText::new("Sin estadísticas (introduce al menos una distinta de cero)")
                .size(11.0)
                .color(ACCENT),
        );
        return;
    }
    let issues = validate_riven_stats(class, stats);
    let blocking: Vec<_> = issues.iter().filter(|i| i.blocking).collect();
    let warnings: Vec<_> = issues.iter().filter(|i| !i.blocking).collect();
    if blocking.is_empty() && warnings.is_empty() {
        ui.label(RichText::new("Listo").size(11.0).color(GREEN));
        return;
    }
    if !blocking.is_empty() {
        ui.label(
            RichText::new(format!(
                "Riven con valores no válidos para la clase {} ({})",
                class.label(),
                blocking.len()
            ))
            .size(11.0)
            .color(ACCENT),
        );
        for issue in blocking {
            ui.label(
                RichText::new(format!("• {}", issue.message))
                    .size(10.5)
                    .color(ACCENT),
            );
        }
    }
    if !warnings.is_empty() {
        ui.label(
            RichText::new(format!(
                "Aviso: valores fuera de rango según la wiki ({}) · se usarán igualmente",
                warnings.len()
            ))
            .size(11.0)
            .color(GOLD),
        );
        for issue in warnings {
            ui.label(
                RichText::new(format!("• {}", issue.message))
                    .size(10.5)
                    .color(GOLD),
            );
        }
    }
}

fn riven_summary_state(rv: &RivenState) -> String {
    let mut parts: Vec<String> = Vec::new();
    for def in RIVEN_STATS.iter() {
        let raw = rv.stat(def.key);
        if raw.is_empty() {
            continue;
        }
        match raw.parse::<f64>() {
            Ok(v) if v != 0.0 && v.is_finite() => {}
            _ => continue,
        }
        if def.key == "elv" {
            if !rv.el.is_empty() {
                parts.push(format!("{} {}", signed_with_unit(raw, "%"), rv.el));
            }
            continue;
        }
        if def.key == "facv" {
            if !rv.fac.is_empty() {
                parts.push(format!("{} vs {}", signed_with_unit(raw, "%"), rv.fac));
            }
            continue;
        }
        parts.push(format!(
            "{} {}",
            signed_with_unit(raw, def.unit),
            def.label.to_lowercase()
        ));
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
    data: &ComparedBuild,
    horizon: f64,
    pool: f64,
    is_winner: bool,
) {
    let w = &data.result.w;
    let melee = w.slot == "Melee";
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, if is_winner { color } else { BORDER }))
        .corner_radius(6.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            let w = ui.available_width().clamp(220.0, 560.0);
            ui.set_max_width(w);
            ui.set_min_width(w);
            ui.horizontal(|ui| {
                ui.label(RichText::new(title).size(17.0).strong().color(color));
                if is_winner {
                    badge(ui, "Ganador", color);
                }
                if let Some(dps) = data.summary.dps {
                    badge(ui, &format!("{} DPS", fmt_num(dps, 0)), GREEN);
                }
            });
            ui.label(
                RichText::new(riven_summary_state(&data.rv))
                    .size(11.5)
                    .color(MUTED),
            );
            ui.add_space(6.0);
            let marginal_text = match &data.marginal {
                Some(est) => match est.gain {
                    Some(g) => format!("{}% ±{} pp", fmt_gain(g), fmt_ci(est.ci)),
                    None => "—".to_owned(),
                },
                None => "—".to_owned(),
            };
            egui::Grid::new(format!("riven_card_tiles_{title}"))
                .num_columns(2)
                .spacing(egui::vec2(8.0, 8.0))
                .show(ui, |ui| {
                    stat_tile(
                        ui,
                        "DPS efectivo (sim)",
                        &data
                            .summary
                            .dps
                            .map(|v| fmt_num(v, 0))
                            .unwrap_or_else(|| "—".to_owned()),
                        CYAN,
                    );
                    stat_tile(
                        ui,
                        "TTK estable (sim)",
                        &data
                            .summary
                            .ttk
                            .map(|v| fmt_ttk(v, false))
                            .unwrap_or_else(|| "—".to_owned()),
                        GOLD,
                    );
                    ui.end_row();
                    stat_tile(
                        ui,
                        "Muertes / min",
                        &data
                            .summary
                            .kpm
                            .map(|v| fmt_num(v, 2))
                            .unwrap_or_else(|| "—".to_owned()),
                        GREEN,
                    );
                    stat_tile(ui, "Riven en su build", &marginal_text, ACCENT);
                    ui.end_row();
                    stat_tile(
                        ui,
                        "TTK analítico",
                        &fmt_ttk(data.result.built.ev.ttk, data.result.built.ev.capped),
                        TEXT,
                    );
                    ui.end_row();
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new(format!(
                    "{} de {} runs válidos · horizonte {:.0} s · 5 muertes de calentamiento · \
                     DPS analítico efectivo {}",
                    data.summary.valid,
                    data.summary.runs,
                    horizon,
                    fmt_num(pool * data.result.built.ev.rate, 0)
                ))
                .size(11.5)
                .color(MUTED),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new(format!(
                    "{} mods elegidos alrededor del Riven",
                    data.chosen.len()
                ))
                .strong()
                .color(TEXT),
            );
            let kinbound = data
                .chosen
                .iter()
                .filter(|m| txt(m, "set") == "Kinbound")
                .count()
                >= 2;
            let sacrificial = data
                .chosen
                .iter()
                .filter(|m| txt(m, "set") == "Sacrificial")
                .count()
                >= 2;
            for (i, m) in data.chosen.iter().enumerate() {
                let is_riven = m.get("isRiven") == Some(&Value::Bool(true));
                let name = if is_riven {
                    "Your Riven"
                } else {
                    let n = txt(m, "name");
                    if n.is_empty() { "Mod" } else { n }
                };
                let fx = fx_text(m, melee, kinbound, sacrificial);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{}.", i + 1)).size(11.0).color(GOLD));
                    ui.label(RichText::new(name).strong().color(if is_riven {
                        GOLD
                    } else {
                        TEXT
                    }))
                    .on_hover_text(fx.clone());
                });
                if !fx.is_empty() {
                    ui.add(egui::Label::new(RichText::new(fx).size(11.0).color(MUTED)).wrap());
                }
            }
            let elems: Vec<String> = data
                .result
                .built
                .cfg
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
                    RichText::new(format!("Elementos: {}", elems.join(" · ")))
                        .size(11.5)
                        .color(MUTED),
                );
            }
        });
}

fn verdict_text(cr: &CompareResult) -> (String, String) {
    let v = &cr.verdict;
    match v.winner {
        WinnerKind::A | WinnerKind::B => {
            let is_a = v.winner == WinnerKind::A;
            let label = if is_a { "Riven A" } else { "Riven B" };
            let other = if is_a { "Riven B" } else { "Riven A" };
            let title = format!("{label} gana");
            let adv = v.advantage.as_ref().or_else(|| {
                if is_a {
                    cr.a_over_b.as_ref()
                } else {
                    cr.b_over_a.as_ref()
                }
            });
            let body = match adv.and_then(|a| a.gain.map(|g| (g, a))) {
                Some((gain, est)) => format!(
                    "{label} es mejor: {}% DPS ±{} pp sobre {other} en la simulación emparejada \
                     ({} runs emparejados, horizonte {:.0} s, 5 muertes de calentamiento; IC 95%).",
                    fmt_gain(gain),
                    fmt_ci(est.ci),
                    est.runs,
                    cr.horizon
                ),
                None => {
                    let loser = if v.signed.as_ref().is_some_and(|s| s.missing_variant > 0) {
                        format!(
                            "Riven {} nunca mató dentro del horizonte de {:.0} s",
                            if is_a { "B" } else { "A" },
                            cr.horizon
                        )
                    } else {
                        format!("{other} no se pudo comparar en runs emparejados")
                    };
                    format!("{label} es mejor: {loser}.")
                }
            };
            (title, body)
        }
        WinnerKind::Tie => {
            let title = "Sin ganador claro".to_owned();
            let body = match v.signed.as_ref().and_then(|s| s.gain.map(|g| (g, s))) {
                Some((gain, signed)) => format!(
                    "La diferencia emparejada es {}% ±{} pp y el IC 95% incluye 0. Los Rivens \
                     están demasiado cerca para decidir con este objetivo.",
                    fmt_gain(gain),
                    fmt_ci(signed.ci)
                ),
                None => {
                    "La diferencia emparejada no permite separar estos Rivens con este objetivo."
                        .to_owned()
                }
            };
            (title, body)
        }
        WinnerKind::None => (
            "Sin ganador claro".to_owned(),
            "Ninguna build produjo suficientes muertes emparejadas para comparar. Revisa el \
             objetivo, el modo de ataque o los números de los Rivens."
                .to_owned(),
        ),
    }
}

fn compare_live_side_card(
    ui: &mut egui::Ui,
    title: &str,
    color: eframe::egui::Color32,
    pending: &str,
    side: Option<&CompareSideLive>,
    goal: &str,
) {
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(title).size(15.0).strong().color(color));
            if let Some(s) = side {
                if s.provisional {
                    badge(ui, "provisional", CYAN);
                } else {
                    badge(ui, "lista", GREEN);
                }
            }
        });
        match side {
            Some(s) => {
                ui.label(
                    RichText::new(format!("Fase: {}", s.phase))
                        .size(11.5)
                        .color(MUTED),
                );
                ui.label(
                    RichText::new(format_live_metric(goal, s.score))
                        .strong()
                        .color(TEXT),
                );
                ui.add_space(2.0);
                live_mods(ui, &s.mods);
            }
            None => {
                ui.label(RichText::new(pending).size(12.0).color(MUTED));
            }
        }
    });
}

fn compare_live_view(ui: &mut egui::Ui, live: &CompareLive, partial: bool) {
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if partial {
                    "Mejor build encontrada (parcial)"
                } else {
                    "Comparación en vivo"
                })
                .size(15.0)
                .strong()
                .color(GOLD),
            );
            if partial {
                badge(ui, "parcial", GOLD);
            }
            ui.label(
                RichText::new(format!("Fase: {}", live.phase))
                    .size(12.0)
                    .color(MUTED),
            );
        });
    });
    ui.add_space(6.0);
    compare_live_side_card(
        ui,
        "Riven A",
        GOLD,
        "Pendiente de optimizar…",
        live.a.as_ref(),
        &live.goal,
    );
    ui.add_space(6.0);
    compare_live_side_card(
        ui,
        "Riven B",
        CYAN,
        "Pendiente de optimizar…",
        live.b.as_ref(),
        &live.goal,
    );
}

fn result_content(ui: &mut egui::Ui, app: &mut WarframeApp) {
    let loading = app.riven.loading;
    let elapsed = app.elapsed_secs(app.riven.started);
    if loading {
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Comparando Rivens…").size(15.0).color(GOLD));
                ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
            });
            ui.add_space(4.0);
            ui.label(RichText::new("Primero se optimiza la mejor build de 8 mods alrededor de cada Riven (haz analítico, cribado determinista y carrera Monte Carlo). Después se comparan ambas builds y sus variantes sin Riven con estudios emparejados Monte Carlo de semillas comunes (48 runs iniciales + tandas de 24 hasta 192 por par, IC 95%) en hilos nativos.").size(12.0).color(MUTED));
        });
        if let Some(live) = app.riven.live.clone() {
            ui.add_space(6.0);
            compare_live_view(ui, &live, false);
        }
    } else if let Some(err) = &app.riven.error {
        if let Some(live) = app.riven.live.clone() {
            compare_live_view(ui, &live, true);
            ui.add_space(6.0);
        }
        card(ui, |ui| {
            ui.colored_label(ui.visuals().error_fg_color, err);
        });
    } else if let Some(cr) = app.riven.result.clone() {
        let (title, body) = verdict_text(&cr);
        let ef = &app.riven.form.enemy;
        let flags = [
            if ef.eximus { "Eximus" } else { "" },
            if ef.steel_path { "Steel Path" } else { "" },
            if ef.shield_gate { "shield gate" } else { "" },
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
        card(ui, |ui| {
            ui.label(RichText::new("Veredicto").size(11.5).color(CYAN));
            ui.label(RichText::new(title).size(20.0).strong().color(GOLD));
            ui.label(RichText::new(body).color(TEXT));
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!(
                    "Objetivo: {} · {} · nivel {:.0}{} · horizonte {:.0} s · pool {} · motor exacto Rust nativo",
                    cr.enemy_name,
                    ef.faction,
                    ef.level,
                    if flags.is_empty() {
                        String::new()
                    } else {
                        format!(" · {flags}")
                    },
                    cr.horizon,
                    fmt_num(cr.pool, 0)
                ))
                .size(11.5)
                .color(MUTED),
            );
            ui.add_space(2.0);
            ui.label(RichText::new("El % es la mejora de DPS efectivo (velocidad de muerte) de la ganadora frente a la otra en la simulación emparejada; cada Riven se optimiza por separado a su alrededor y el veredicto solo declara ganador si el IC 95% de la diferencia excluye 0.").size(11.5).color(MUTED));
        });
        ui.add_space(6.0);
        let is_a_winner = cr.verdict.winner == WinnerKind::A;
        let is_b_winner = cr.verdict.winner == WinnerKind::B;
        result_card(ui, "Riven A", GOLD, &cr.a, cr.horizon, cr.pool, is_a_winner);
        ui.add_space(6.0);
        result_card(ui, "Riven B", CYAN, &cr.b, cr.horizon, cr.pool, is_b_winner);
        ui.add_space(6.0);
        card(ui, |ui| {
            ui.label(RichText::new("Nota metodológica").strong().color(TEXT));
            let arc_note =
                cr.a.result
                    .opts
                    .arcane
                    .as_ref()
                    .map(|a| txt(a, "name"))
                    .filter(|n| !n.is_empty());
            let arc_sentence = match arc_note {
                Some(name) => format!(
                    " Ambas builds usan el arcano seleccionado {name} con sus condiciones activas."
                ),
                None => " No se seleccionó arcano.".to_owned(),
            };
            ui.label(
                RichText::new(format!(
                    "Cada Riven ocupa un slot fijo; el optimizador exacto elige \
                     los otros 7 mods con haz analítico, pulido, cribado \
                     determinista y carrera Monte Carlo, y el estado base limpia \
                     Riven, mods forzados, auto arcano/elemento y exhaustivo \
                     igual que la web.{arc_sentence} El DPS efectivo es el pool \
                     total del enemigo dividido por el intervalo medio de muerte \
                     estable simulado. La ganancia del Riven en su build es su \
                     marginal emparejado frente a la misma build sin él; el \
                     veredicto compara las dos builds optimizadas con las mismas \
                     semillas, horizonte y calentamiento. Son estimaciones Monte \
                     Carlo emparejadas, no una garantía exacta: el ± es el IC 95% \
                     (hasta 192 runs por par). Los marginales no son aditivos \
                     entre slots."
                ))
                .size(11.5)
                .color(MUTED),
            );
        });
    } else {
        card(ui, |ui| {
            ui.label(
                RichText::new("Aún no hay comparación")
                    .size(15.0)
                    .strong()
                    .color(TEXT),
            );
            ui.add_space(4.0);
            ui.label(RichText::new("Elige el arma, ajusta el objetivo y escribe dos Rivens (al menos una estadística distinta de cero en cada uno). Pulsa «Comparar Rivens» para optimizar ambas builds y ver cuál mata antes.").color(MUTED));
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
                ui.heading(RichText::new("Comparador de Rivens").size(24.0).color(TEXT));
                ui.label(
                    RichText::new(
                        "Motor exacto: cada Riven se optimiza con sus mejores 7 mods y se compara \
                         con semillas comunes",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(6.0);
            // Side-by-side on normal windows; stacked on high zoom / narrow logical widths.
            if ui.available_width() < 900.0 {
                config_panel(ui, cat, app);
                ui.add_space(10.0);
                result_content(ui, app);
            } else {
                let result_w = (ui.ctx().content_rect().width() * 0.47).clamp(360.0, 640.0) - 12.0;
                ui.columns(2, |cols| {
                    egui::ScrollArea::vertical()
                        .id_salt("riven_config_scroll")
                        .auto_shrink([false, false])
                        .show(&mut cols[0], |ui| {
                            config_panel(ui, cat, app);
                        });
                    egui::ScrollArea::vertical()
                        .id_salt("riven_result_scroll")
                        .auto_shrink([false, false])
                        .show(&mut cols[1], |ui| {
                            ui.set_max_width(result_w);
                            result_content(ui, app);
                        });
                });
            }
        });
}
