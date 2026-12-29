use eframe::egui::{self, RichText};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::riven_ranking::{
    NegativeStatRank, PositiveComboRank, PositiveStatRank, RankingLive, RankingMode,
    RivenRankingReport, RivenRecommendation,
};
use warframe_core::web_engine::WebCatalog;
use warframe_core::web_engine::model as engine_model;
use warframe_core::web_engine::model::GoalKind;

use crate::app::WarframeApp;
use crate::state::{RankingForm, faction_stat_note, format_live_metric, goal_label};
use crate::theme::{ACCENT, CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{
    badge, card, combo, combo_index, enemy_picker, fmt_num, live_mods, primary_button,
    secondary_button, stat_line, stat_tile, weak_selector,
};

fn numv(v: &Value, key: &str) -> f64 {
    v.get(key).and_then(Value::as_f64).unwrap_or(0.0)
}

fn txtv<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn fmt_signed(v: f64, unit: &str) -> String {
    let body = if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        format!("{v:.1}")
    };
    let signed = if v > 0.0 { format!("+{body}") } else { body };
    if unit.is_empty() {
        signed
    } else {
        format!("{signed}{unit}")
    }
}

fn fmt_gain(g: f64) -> String {
    if g.is_finite() {
        format!("{g:+.2} %")
    } else {
        "—".to_owned()
    }
}

fn fmt_ttk(v: f64) -> String {
    if !v.is_finite() {
        return "∞".to_owned();
    }
    if v >= 600.0 {
        format!("{:.1} min", v / 60.0)
    } else if v >= 100.0 {
        format!("{v:.0} s")
    } else {
        format!("{v:.3} s")
    }
}

fn fmt_dps(v: f64) -> String {
    if v.is_finite() {
        format!("{:.0}", v)
    } else {
        "—".to_owned()
    }
}

fn section_title(ui: &mut egui::Ui, title: &str, note: &str) {
    ui.label(RichText::new(title).size(15.0).strong().color(GOLD));
    if !note.is_empty() {
        ui.label(RichText::new(note).size(11.0).color(MUTED));
    }
    ui.add_space(4.0);
}

fn weapon_controls(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut RankingForm) {
    ui.label(RichText::new("Arma y ataque").strong().color(CYAN));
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
            }
        }
    });
    let names = cat.weapon_names(form.weapon_slot.label());
    if combo(ui, "rank_weapon_combo", &mut form.weapon_name, &names) {
        form.attack_index = cat
            .weapon(form.weapon_slot.label(), &form.weapon_name)
            .map(|w| w.main_idx)
            .unwrap_or(0);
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
                ui.hyperlink_to("Abrir wiki", &w.wiki);
            }
        });
        if w.entries.len() > 1 {
            let attack_names: Vec<String> = w
                .entries
                .iter()
                .enumerate()
                .map(|(i, e)| {
                    let n = txtv(e, "AttackName");
                    if n.is_empty() {
                        format!("Ataque {}", i + 1)
                    } else {
                        n.to_owned()
                    }
                })
                .collect();
            ui.horizontal(|ui| {
                ui.label("Modo de ataque");
                let mut idx = form.attack_index.min(attack_names.len() - 1);
                if combo_index(ui, "rank_attack_combo", &mut idx, &attack_names) {
                    form.attack_index = idx;
                }
            });
        }
    }
    ui.add_space(4.0);
    ui.label(
        RichText::new(
            "Sin arcano, Exilus, Progenitor ni Incarnon. El Riven candidato ocupa 1 slot; en \
             modo con build los otros 7 mods se re-optimizan para cada candidato.",
        )
        .size(10.5)
        .color(MUTED),
    );
}

fn goal_controls(ui: &mut egui::Ui, form: &mut RankingForm) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Objetivo").strong().color(CYAN));
        for (key, label, _) in engine_model::goals() {
            if ui.selectable_label(form.goal == key, label).clicked() {
                form.goal = key.to_owned();
            }
        }
    });
    let desc = engine_model::goals()
        .into_iter()
        .find(|(k, _, _)| *k == form.goal)
        .map(|(_, _, d)| d)
        .unwrap_or("");
    ui.label(RichText::new(desc).size(10.5).color(MUTED));
    ui.label(
        RichText::new(
            "TTK maximiza muertes/s (1/TTK); «solo directo (sin DoT)» cuenta únicamente el daño \
             directo de los impactos, sin ticks de estado. «Daño por disparo», «Primer disparo en \
             frío», «Daño por perdigón» y «perdigón en frío» maximizan el daño directo efectivo \
             de un disparo o de un solo perdigón (sin multiplicar por perdigones base ni \
             multishot) contra la capa actual del objetivo (sobre-guardia > escudo + toxina > \
             salud tras armadura), sin DoTs, cadencia, recarga ni munición.",
        )
        .size(10.5)
        .color(MUTED),
    );
}

fn mode_controls(ui: &mut egui::Ui, form: &mut RankingForm) {
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Modo de ranking").strong().color(CYAN));
        for m in [RankingMode::WithBuild, RankingMode::RivenOnly] {
            if ui.selectable_label(form.mode == m, m.label()).clicked() {
                form.mode = m;
            }
        }
    });
    let note = match form.mode {
        RankingMode::WithBuild => {
            "Con build: se optimiza una build base de 8 mods sin Riven para este objetivo y cada \
             candidato se evalúa con el optimizador exacto eligiendo los otros 7 mods. Base = \
             mejor build sin Riven."
        }
        RankingMode::RivenOnly => {
            "Solo Riven: no se equipa ningún otro mod; el candidato se evalúa tal cual con el \
             motor exacto. Base = arma sin mods."
        }
    };
    ui.label(RichText::new(note).size(10.5).color(MUTED));
}

fn enemy_display_name(form: &RankingForm) -> String {
    if form.enemy.name.is_empty() {
        "Personalizado".to_owned()
    } else if form.enemy.preset.is_some() || form.enemy.name == "Custom enemy" {
        if form.enemy.preset.is_some() {
            form.enemy.name.clone()
        } else {
            "Personalizado".to_owned()
        }
    } else {
        format!("{} (personalizado)", form.enemy.name)
    }
}

fn enemy_controls(ui: &mut egui::Ui, cat: &WebCatalog, form: &mut RankingForm) {
    ui.label(RichText::new("Objetivo y escenario").strong().color(CYAN));
    enemy_picker(ui, "rank", cat, &mut form.enemy);
    ui.horizontal_wrapped(|ui| {
        weak_selector(ui, "rank_weak_sel", &mut form.weak);
        ui.separator();
        ui.checkbox(&mut form.cond, "Mods condicionales");
        ui.checkbox(&mut form.reload, "Incluir tiempo de recarga");
    });
    let enemy = form.preview_enemy(cat);
    if enemy.is_object() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let faction = txtv(&enemy, "faction");
            ui.label(
                RichText::new(format!(
                    "{} · {} · nivel {}",
                    enemy_display_name(form),
                    if faction.is_empty() {
                        "facción"
                    } else {
                        faction
                    },
                    fmt_num(numv(&enemy, "level"), 0)
                ))
                .color(MUTED),
            );
        });
        ui.horizontal_wrapped(|ui| {
            stat_line(ui, "Salud", &fmt_num(numv(&enemy, "health"), 0), TEXT);
            stat_line(ui, "Escudo", &fmt_num(numv(&enemy, "shield"), 0), TEXT);
            stat_line(ui, "Armadura", &fmt_num(numv(&enemy, "armor"), 0), TEXT);
            stat_line(ui, "Pool", &fmt_num(numv(&enemy, "pool"), 0), CYAN);
            stat_line(
                ui,
                "DR",
                &format!("{:.0} %", numv(&enemy, "dr") * 100.0),
                GOLD,
            );
        });
        if let Some(note) = faction_stat_note(cat, &form.enemy.faction)
            && !note.is_empty()
        {
            ui.label(RichText::new(note).size(10.5).color(MUTED));
        }
    }
}

fn is_ttk_like(kind: GoalKind) -> bool {
    matches!(kind, GoalKind::Ttk | GoalKind::TtkDirect)
}

fn metric_title(kind: GoalKind) -> &'static str {
    match kind {
        GoalKind::Ttk => "DPS",
        GoalKind::TtkDirect => "DPS directo",
        GoalKind::PelletFull | GoalKind::PelletCold => "Daño/perdigón",
        _ => "Daño/disparo",
    }
}

fn ttk_title(kind: GoalKind) -> &'static str {
    if kind == GoalKind::TtkDirect {
        "TTK directo"
    } else {
        "TTK"
    }
}

fn metric_noun(kind: GoalKind) -> &'static str {
    match kind {
        GoalKind::Ttk => "DPS",
        GoalKind::TtkDirect => "DPS directo",
        GoalKind::PelletFull | GoalKind::PelletCold => "daño por perdigón",
        _ => "daño por disparo",
    }
}

fn positive_table(ui: &mut egui::Ui, positives: &[PositiveStatRank], kind: GoalKind) {
    let ttk_mode = is_ttk_like(kind);
    egui::ScrollArea::horizontal()
        .id_salt("rank_positives_scroll")
        .show(ui, |ui| {
            egui::Grid::new("rank_positives_grid")
                .num_columns(6)
                .striped(true)
                .spacing(egui::vec2(12.0, 5.0))
                .show(ui, |ui| {
                    for h in [
                        "#",
                        "Estadística",
                        "Valor probado",
                        metric_title(kind),
                        if ttk_mode {
                            ttk_title(kind)
                        } else {
                            "TTK (ref.)"
                        },
                        "Ganancia vs base",
                    ] {
                        ui.label(RichText::new(h).strong().color(GOLD));
                    }
                    ui.end_row();
                    for (i, p) in positives.iter().enumerate() {
                        ui.label(RichText::new(format!("{}", i + 1)).color(MUTED));
                        ui.label(RichText::new(&p.label).color(if p.spliced {
                            GOLD
                        } else {
                            TEXT
                        }));
                        ui.label(fmt_signed(p.value, p.unit));
                        if ttk_mode {
                            ui.label(fmt_dps(p.dps));
                        } else {
                            ui.label(fmt_dps(p.shot));
                        }
                        ui.label(fmt_ttk(p.ttk));
                        ui.label(
                            RichText::new(fmt_gain(p.gain_pct)).color(if p.gain_pct >= 0.0 {
                                GREEN
                            } else {
                                ACCENT
                            }),
                        );
                        ui.end_row();
                    }
                });
        });
}

fn combo_text(c: &PositiveComboRank) -> String {
    c.entries
        .iter()
        .map(|e| format!("{} {}", e.label, fmt_signed(e.value, e.unit)))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn combos_table(ui: &mut egui::Ui, combos: &[PositiveComboRank], kind: GoalKind) {
    let ttk_mode = is_ttk_like(kind);
    egui::ScrollArea::horizontal()
        .id_salt("rank_combos_scroll")
        .show(ui, |ui| {
            egui::Grid::new("rank_combos_grid")
                .num_columns(6)
                .striped(true)
                .spacing(egui::vec2(12.0, 5.0))
                .show(ui, |ui| {
                    for h in [
                        "#",
                        "Forma",
                        "Positivos",
                        metric_title(kind),
                        if ttk_mode {
                            ttk_title(kind)
                        } else {
                            "TTK (ref.)"
                        },
                        "Ganancia vs base",
                    ] {
                        ui.label(RichText::new(h).strong().color(GOLD));
                    }
                    ui.end_row();
                    for (i, c) in combos.iter().enumerate() {
                        ui.label(RichText::new(format!("{}", i + 1)).color(MUTED));
                        badge(ui, c.shape.label(), CYAN);
                        ui.label(RichText::new(combo_text(c)).color(TEXT));
                        if ttk_mode {
                            ui.label(fmt_dps(c.dps));
                        } else {
                            ui.label(fmt_dps(c.shot));
                        }
                        ui.label(fmt_ttk(c.ttk));
                        ui.label(
                            RichText::new(fmt_gain(c.gain_pct)).color(if c.gain_pct >= 0.0 {
                                GREEN
                            } else {
                                ACCENT
                            }),
                        );
                        ui.end_row();
                    }
                });
        });
}

fn penalty_color(best: f64) -> egui::Color32 {
    if best >= -1.0 {
        GREEN
    } else if best >= -10.0 {
        GOLD
    } else {
        ACCENT
    }
}

fn negatives_table(ui: &mut egui::Ui, negatives: &[NegativeStatRank], kind: GoalKind) {
    let ttk_mode = is_ttk_like(kind);
    egui::ScrollArea::horizontal()
        .id_salt("rank_negatives_scroll")
        .show(ui, |ui| {
            egui::Grid::new("rank_negatives_grid")
                .num_columns(7)
                .striped(true)
                .spacing(egui::vec2(12.0, 5.0))
                .show(ui, |ui| {
                    for h in [
                        "#",
                        "Negativo",
                        "Mejor tirada",
                        "Peor tirada",
                        if ttk_mode {
                            "Penalización (mejor / peor)"
                        } else {
                            "Pérdida (mejor / peor)"
                        },
                        if ttk_mode {
                            if kind == GoalKind::TtkDirect {
                                "DPS directo / TTK directo (mejor)"
                            } else {
                                "DPS / TTK (mejor)"
                            }
                        } else if matches!(kind, GoalKind::PelletFull | GoalKind::PelletCold) {
                            "Daño/perdigón / TTK (mejor)"
                        } else {
                            "Daño/disparo / TTK (mejor)"
                        },
                        "Nota",
                    ] {
                        ui.label(RichText::new(h).strong().color(GOLD));
                    }
                    ui.end_row();
                    for (i, n) in negatives.iter().enumerate() {
                        ui.label(RichText::new(format!("{}", i + 1)).color(MUTED));
                        ui.label(RichText::new(&n.label).color(TEXT));
                        ui.label(fmt_signed(n.best_value, n.unit));
                        ui.label(RichText::new(fmt_signed(n.worst_value, n.unit)).color(MUTED));
                        ui.label(
                            RichText::new(format!(
                                "{:+.2} % / {:+.2} %",
                                n.penalty_best_pct, n.penalty_worst_pct
                            ))
                            .color(penalty_color(n.penalty_best_pct)),
                        );
                        if ttk_mode {
                            ui.label(format!("{} / {}", fmt_dps(n.dps_best), fmt_ttk(n.ttk_best)));
                        } else {
                            ui.label(format!(
                                "{} / {}",
                                fmt_dps(n.shot_best),
                                fmt_ttk(n.ttk_best)
                            ));
                        }
                        ui.label(RichText::new(&n.note).size(11.0).color(MUTED));
                        ui.end_row();
                    }
                });
        });
}

fn recommendation_view(ui: &mut egui::Ui, rec: &RivenRecommendation, kind: GoalKind) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new(format!("Forma de tirada {}", rec.shape.label()))
                .size(12.0)
                .color(MUTED),
        );
        badge(ui, rec.shape.label(), CYAN);
        if rec.gain_pct >= 0.0 {
            badge(ui, &format!("{} vs base", fmt_gain(rec.gain_pct)), GREEN);
        }
    });
    ui.add_space(4.0);
    egui::Grid::new("rank_recommendation_grid")
        .num_columns(1)
        .spacing(egui::vec2(8.0, 4.0))
        .show(ui, |ui| {
            for p in &rec.positives {
                let text = format!("+ {} {}", p.label, fmt_signed(p.value, p.unit));
                ui.label(RichText::new(text).strong().color(TEXT));
                ui.end_row();
            }
            if let Some(n) = &rec.negative {
                let value = rec.negative_value.unwrap_or(n.best_value);
                ui.label(
                    RichText::new(format!(
                        "Negativo: {} {} {}",
                        n.label,
                        fmt_signed(value, n.unit),
                        if n.note.is_empty() {
                            String::new()
                        } else {
                            format!("· {}", n.note)
                        }
                    ))
                    .strong()
                    .color(if n.penalty_best_pct >= -1.0 {
                        GREEN
                    } else {
                        GOLD
                    }),
                );
                ui.end_row();
            }
        });
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if is_ttk_like(kind) {
            stat_line(ui, metric_title(kind), &fmt_dps(rec.dps), CYAN);
            stat_line(ui, ttk_title(kind), &fmt_ttk(rec.ttk), TEXT);
        } else {
            stat_line(ui, metric_title(kind), &fmt_dps(rec.shot), CYAN);
            stat_line(ui, "TTK (ref.)", &fmt_ttk(rec.ttk), TEXT);
        }
        stat_line(ui, "Ganancia vs base", &fmt_gain(rec.gain_pct), GREEN);
    });
    if !rec.note.is_empty() {
        ui.label(RichText::new(&rec.note).size(11.0).color(MUTED));
    }
}

fn wide_card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    card(ui, |ui| {
        ui.set_min_width(ui.available_width());
        add(ui);
    });
}

fn report_view(ui: &mut egui::Ui, report: &RivenRankingReport, preset_name: &str) {
    let with_build = report.mode == RankingMode::WithBuild;
    let kind = engine_model::goal_kind(&report.goal);
    let ttk_mode = is_ttk_like(kind);
    let noun = metric_noun(kind);
    wide_card(ui, |ui| {
        section_title(
            ui,
            if with_build {
                "Build base sin Riven"
            } else {
                "Arma base sin mods"
            },
            "",
        );
        ui.horizontal_wrapped(|ui| {
            badge(ui, report.class.label(), GOLD);
            badge(ui, report.mode.label(), CYAN);
            badge(
                ui,
                goal_label(&report.goal),
                if ttk_mode { CYAN } else { GREEN },
            );
            ui.label(
                RichText::new(format!(
                    "{} · {} · {} · {} nivel {}",
                    report.weapon_name,
                    report.attack_name,
                    preset_name,
                    if report.enemy_faction.is_empty() {
                        "facción"
                    } else {
                        &report.enemy_faction
                    },
                    fmt_num(report.enemy_level, 0)
                ))
                .color(TEXT),
            );
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if ttk_mode {
                stat_tile(
                    ui,
                    &format!("{} efectivo base", metric_title(kind)),
                    &fmt_dps(report.baseline_dps),
                    CYAN,
                );
            } else {
                stat_tile(
                    ui,
                    &format!("{} base", metric_title(kind)),
                    &fmt_dps(report.baseline_shot),
                    CYAN,
                );
            }
            stat_tile(
                ui,
                if ttk_mode {
                    if kind == GoalKind::TtkDirect {
                        "TTK directo base"
                    } else {
                        "TTK base"
                    }
                } else {
                    "TTK base (ref.)"
                },
                &fmt_ttk(report.baseline_ttk),
                TEXT,
            );
            stat_tile(
                ui,
                "Stats positivas evaluadas",
                &format!("{}", report.positives.len()),
                GREEN,
            );
            stat_tile(
                ui,
                "Negativos modelados",
                &format!("{}", report.negatives.len()),
                GOLD,
            );
        });
        ui.add_space(4.0);
        if report.baseline_mods.is_empty() {
            ui.label(
                RichText::new("Base sin mods equipados (el Riven candidato es el único mod).")
                    .size(11.0)
                    .color(MUTED),
            );
        } else {
            ui.label(
                RichText::new(format!(
                    "Mods de la build base: {}",
                    report.baseline_mods.join(" · ")
                ))
                .size(11.0)
                .color(MUTED),
            );
        }
        let base_label = if with_build {
            "mejor build de 8 mods sin Riven"
        } else {
            "arma sin mods"
        };
        if ttk_mode {
            let what = if kind == GoalKind::TtkDirect {
                "DPS efectivo directo = pool de salud/escudo/sobre-guardia del objetivo × \
                 muertes/s contando solo el daño directo de los impactos (los DoTs no cuentan \
                 para matar)"
            } else {
                "DPS efectivo = pool de salud/escudo/sobre-guardia del objetivo × muertes/s"
            };
            ui.label(
                RichText::new(format!(
                    "{what} (motor analítico exacto). Los porcentajes comparan siempre contra la \
                     base sin Riven ({base_label})."
                ))
                .size(10.5)
                .color(MUTED),
            );
        } else {
            let what = if matches!(kind, GoalKind::PelletFull | GoalKind::PelletCold) {
                "Daño/perdigón = daño directo efectivo de un solo perdigón contra la capa actual \
                 del objetivo (sin multiplicar por perdigones base ni multishot)"
            } else {
                "Daño/disparo = daño directo efectivo de un disparo contra la capa actual del \
                 objetivo"
            };
            ui.label(
                RichText::new(format!(
                    "{what} (sobre-guardia > escudo + toxina > salud tras armadura), con «{}» \
                     (motor exacto; sin DoTs, cadencia, recarga ni munición). Los porcentajes \
                     comparan siempre contra la base sin Riven ({base_label}); el TTK es \
                     referencia del mismo build.",
                    goal_label(&report.goal)
                ))
                .size(10.5)
                .color(MUTED),
            );
        }
    });
    ui.add_space(8.0);

    wide_card(ui, |ui| {
        section_title(
            ui,
            "Mejores stats positivas",
            if with_build {
                "Cada stat se probó por separado en un Riven con su valor máximo de +2 -1; el \
                 optimizador exacto elige los otros 7 mods. Las sinergias están en la tabla de \
                 combinaciones."
            } else {
                "Cada stat se probó por separado con solo el Riven equipado (sin otros mods) y su \
                 valor máximo de +2 -1. Las sinergias están en la tabla de combinaciones."
            },
        );
        positive_table(ui, &report.positives, kind);
    });
    ui.add_space(8.0);

    if !report.combos.is_empty() {
        wide_card(ui, |ui| {
            section_title(
                ui,
                "Mejores combinaciones positivas",
                if with_build {
                    "Todas las combinaciones legales +3 -1 y +2 -1 del pool de mejores stats \
                     (sin repetir elemento/facción, máx. 1 empalmado); los positivos llevan los \
                     valores reforzados por incluir un negativo, que se puntúa en la tabla \
                     siguiente. Cada combinación se evalúa con el optimizador exacto."
                } else {
                    "Todas las combinaciones legales +3 -1 y +2 -1 del pool de mejores stats \
                     (sin repetir elemento/facción, máx. 1 empalmado) con solo el Riven equipado. \
                     Los positivos llevan los valores reforzados por incluir un negativo."
                },
            );
            combos_table(ui, &report.combos, kind);
        });
        ui.add_space(8.0);
    }

    if !report.negatives.is_empty() {
        wide_card(ui, |ui| {
            section_title(
                ui,
                "Mejores stats negativas",
                if with_build {
                    "Ordenadas por menor pérdida en la métrica del objetivo frente a la mejor \
                     combinación positiva. Cada negativo se evalúa con la mejor y la peor tirada \
                     re-optimizando los otros 7 mods. % negativo = pérdida; % positivo = ganancia. \
                     Si la build óptima usa un mod que bloquea esa stat (p. ej. Semi-Shotgun \
                     Cannonade bloquea cadencia), la nota lo indica."
                } else {
                    "Ordenadas por menor pérdida en la métrica del objetivo frente a la mejor \
                     combinación positiva, con solo el Riven equipado. Cada negativo se evalúa con \
                     la mejor y la peor tirada. % negativo = pérdida; % positivo = ganancia."
                },
            );
            negatives_table(ui, &report.negatives, kind);
            if !report.unmodeled_negatives.is_empty() {
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Negativos sin efecto en el {noun} modelado"))
                        .strong()
                        .color(GOLD),
                );
                ui.label(
                    RichText::new(
                        "Se validan y existen en el juego, pero el motor de daño de un objetivo no \
                         los usa; pueden afectar a utilidad, puntería o situaciones no modeladas.",
                    )
                    .size(10.5)
                    .color(MUTED),
                );
                ui.horizontal_wrapped(|ui| {
                    for n in &report.unmodeled_negatives {
                        ui.label(
                            RichText::new(format!("{} ({})", n.label, n.range))
                                .size(11.0)
                                .color(MUTED),
                        );
                    }
                });
            }
        });
        ui.add_space(8.0);
    }

    if let Some(rec) = &report.recommendation {
        wide_card(ui, |ui| {
            section_title(
                ui,
                "Riven recomendado",
                "Mejor combinación positiva + mejor negativo modelado (al mejor roll) con esta \
                 configuración de objetivo.",
            );
            recommendation_view(ui, rec, kind);
        });
        ui.add_space(8.0);
    }
}

fn ranking_live_view(ui: &mut egui::Ui, live: &RankingLive, partial: bool, elapsed: f64) {
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new(if partial {
                    "Ranking parcial (mejor encontrado)"
                } else {
                    "Ranking en vivo"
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
            ui.label(
                RichText::new(format!("{elapsed:.1} s"))
                    .size(11.5)
                    .color(MUTED),
            );
        });
        if live.entries.is_empty() {
            ui.add_space(4.0);
            if let Some(base) = &live.base {
                ui.label(RichText::new("Build base sin Riven").strong().color(CYAN));
                if base.mods.is_empty() {
                    ui.label(
                        RichText::new("Calculando la primera build base…")
                            .size(12.0)
                            .color(MUTED),
                    );
                } else {
                    ui.label(
                        RichText::new(format_live_metric(&live.goal, base.score))
                            .strong()
                            .color(TEXT),
                    );
                    ui.add_space(2.0);
                    live_mods(ui, &base.mods);
                }
            } else {
                ui.label(
                    RichText::new("Evaluando los primeros candidatos…")
                        .size(12.0)
                        .color(MUTED),
                );
            }
        } else {
            ui.add_space(4.0);
            ui.label(RichText::new("Top 5 provisional").strong().color(CYAN));
            for (i, e) in live.entries.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("{}. {}", i + 1, e.title))
                            .strong()
                            .color(TEXT),
                    );
                    ui.label(RichText::new(format_live_metric(&live.goal, e.score)).color(TEXT));
                    ui.label(
                        RichText::new(format!("{:+.2} % vs base", e.gain_pct))
                            .color(if e.gain_pct >= 0.0 { GREEN } else { ACCENT }),
                    );
                });
                if !e.detail.is_empty() {
                    ui.label(RichText::new(&e.detail).size(10.5).color(MUTED));
                }
                ui.add_space(2.0);
            }
            if let Some(leader) = live.entries.first() {
                ui.label(RichText::new("Mods del líder").size(11.5).color(MUTED));
                live_mods(ui, &leader.mods);
            }
        }
    });
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let Some(cat) = app.web else {
        ui.colored_label(
            ui.visuals().error_fg_color,
            "El catálogo del motor exacto no está disponible.",
        );
        return;
    };
    let loading = app.ranking.loading;
    let progress = app.ranking.progress.clone();
    let live = app.ranking.live.clone();
    let error = app.ranking.error.clone();
    let report = app.ranking.report.clone();
    let started = app.ranking.started;
    let mut form = app.ranking.form.clone();
    let before = form.clone();
    let mut do_start = false;
    let mut do_cancel = false;

    egui::ScrollArea::vertical()
        .id_salt("ranking_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Ranking de stats Riven")
                        .size(24.0)
                        .color(TEXT),
                );
                ui.label(
                    RichText::new(
                        "Elige modo (con build optimizada o solo Riven), objetivo (TTK, TTK solo \
                         directo, daño por disparo, primer disparo en frío, daño por perdigón o \
                         perdigón en frío), arma y enemigo: el motor exacto puntúa stats \
                         positivas, combinaciones y negativas.",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(6.0);

            card(ui, |ui| {
                ui.add_enabled_ui(!loading, |ui| {
                    mode_controls(ui, &mut form);
                    ui.add_space(4.0);
                    goal_controls(ui, &mut form);
                    ui.add_space(4.0);
                    if ui.available_width() >= 760.0 {
                        ui.columns(2, |cols| {
                            weapon_controls(&mut cols[0], cat, &mut form);
                            enemy_controls(&mut cols[1], cat, &mut form);
                        });
                    } else {
                        weapon_controls(ui, cat, &mut form);
                        ui.separator();
                        enemy_controls(ui, cat, &mut form);
                    }
                });
                ui.add_space(6.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.add_enabled_ui(!loading, |ui| {
                        if primary_button(ui, "Rankear stats Riven").clicked() {
                            do_start = true;
                        }
                    });
                    if loading && secondary_button(ui, "Cancelar").clicked() {
                        do_cancel = true;
                    }
                    if loading {
                        ui.spinner();
                        let text = progress
                            .as_ref()
                            .map(|p| format!("{} · {}/{}", p.stage, p.done, p.total))
                            .unwrap_or_else(|| "Preparando ranking…".to_owned());
                        ui.label(RichText::new(text).color(GOLD));
                        let elapsed = started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                        ui.label(RichText::new(format!("{elapsed:.1} s")).color(MUTED));
                    }
                });
                if loading {
                    ui.label(
                        RichText::new(
                            "El ranking ejecuta el optimizador exacto para cada stat positiva, \
                             combinación legal y negativo (mejor y peor tirada). Con build y TTK \
                             puede tardar decenas de segundos; los objetivos de disparo son mucho \
                             más rápidos y solo Riven es casi instantáneo. Puedes seguir usando \
                             otras pestañas o cancelar.",
                        )
                        .size(10.5)
                        .color(MUTED),
                    );
                }
                if let Some(err) = &error {
                    ui.add_space(4.0);
                    ui.colored_label(ui.visuals().error_fg_color, err);
                }
            });
            ui.add_space(8.0);

            if let Some(report) = &report {
                report_view(ui, report, &enemy_display_name(&form));
            } else {
                if let Some(live) = &live {
                    if loading || app.ranking.partial {
                        let elapsed = started.map(|s| s.elapsed().as_secs_f64()).unwrap_or(0.0);
                        ranking_live_view(ui, live, !loading, elapsed);
                        ui.add_space(8.0);
                    }
                }
                if !loading && error.is_none() && live.is_none() {
                    card(ui, |ui| {
                        ui.label(
                            RichText::new("Aún no hay ranking")
                                .size(15.0)
                                .strong()
                                .color(GOLD),
                        );
                        ui.label(
                            RichText::new(
                                "Elige el modo, arma, modo de ataque, enemigo y escenario y pulsa \
                                 «Rankear stats Riven». Se probarán todas las estadísticas positivas \
                                 modeladas, todas las combinaciones legales del pool de mejores stats \
                                 y los negativos modelados; los atributos de utilidad no modelados se \
                                 listan aparte.",
                            )
                            .color(TEXT),
                        );
                        ui.label(
                            RichText::new(
                                "El resultado es una estimación con el motor exacto de la webapp para \
                                 el objetivo elegido; no es una tasación de mercado ni una garantía de \
                                 roll legal en todos los detalles de tirada.",
                            )
                            .size(11.0)
                            .color(MUTED),
                        );
                    });
                }
            }
        });

    let form_changed = form != before;
    app.ranking.form = form;
    if form_changed && !loading {
        app.ranking.report = None;
        app.ranking.error = None;
        app.ranking.live = None;
        app.ranking.partial = false;
    }
    if do_start {
        app.start_riven_ranking(ui.ctx());
    }
    if do_cancel {
        app.cancel_riven_ranking();
    }
}
