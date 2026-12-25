use eframe::egui::{self, Color32, RichText, Stroke};
use serde_json::Value;
use warframe_core::riven::RivenStats;
use warframe_core::web_engine::model::{self, ArcaneState};
use warframe_core::web_engine::{WebCatalog, WebWeapon};

use crate::theme::{ACCENT, BORDER, CARD, CYAN, GOLD, MUTED, TEXT};

pub fn card(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(CARD)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(6.0)
        .inner_margin(12.0)
        .show(ui, add);
}

pub fn primary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let sel = ui.visuals().selection;
    let fill = sel.bg_fill;
    let fg = Color32::from_rgb(24, 14, 14);
    ui.add(
        egui::Button::new(RichText::new(text).strong().color(fg))
            .fill(fill)
            .stroke(Stroke::new(1.0, GOLD)),
    )
}

pub fn secondary_button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(text).color(TEXT)))
}

pub fn combo(ui: &mut egui::Ui, id: &str, selected: &mut String, options: &[String]) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(220.0)
        .selected_text(if selected.is_empty() {
            "(ninguno)".to_owned()
        } else {
            selected.clone()
        })
        .show_ui(ui, |ui| {
            for opt in options {
                if ui.selectable_value(selected, opt.clone(), opt).changed() {
                    changed = true;
                }
            }
        });
    changed
}

pub fn combo_index(ui: &mut egui::Ui, id: &str, selected: &mut usize, options: &[String]) -> bool {
    let mut changed = false;
    let text = options.get(*selected).cloned().unwrap_or_default();
    egui::ComboBox::from_id_salt(id)
        .width(220.0)
        .selected_text(text)
        .show_ui(ui, |ui| {
            for (i, opt) in options.iter().enumerate() {
                if ui.selectable_value(selected, i, opt).changed() {
                    changed = true;
                }
            }
        });
    changed
}

pub fn stat_tile(ui: &mut egui::Ui, label: &str, value: &str, accent: Color32) {
    egui::Frame::NONE
        .fill(Color32::from_rgb(24, 24, 30))
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(5.0)
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_min_width(125.0);
            ui.label(RichText::new(label).size(11.5).color(MUTED));
            ui.label(RichText::new(value).size(18.0).strong().color(accent));
        });
}

pub fn fmt_num(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return "∞".to_owned();
    }
    let abs = v.abs();
    if abs >= 1_000_000.0 {
        format!("{:.2}M", v / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{:.1}K", v / 1_000.0)
    } else {
        format!("{v:.decimals$}")
    }
}

pub fn fmt_pct(v: f64, decimals: usize) -> String {
    format!("{:.decimals$}%", v * 100.0)
}

pub fn bar_row(ui: &mut egui::Ui, label: &str, value: f64, max: f64, color: Color32) {
    ui.horizontal(|ui| {
        ui.add_sized(
            [110.0, 18.0],
            egui::Label::new(RichText::new(label).size(12.0).color(TEXT)),
        );
        let (rect, _) = ui.allocate_exact_size(egui::vec2(260.0, 14.0), egui::Sense::hover());
        let bg = Color32::from_rgb(18, 18, 23);
        ui.painter().rect_filled(rect, 2.0, bg);
        if max > 0.0 && value > 0.0 {
            let mut fill = rect;
            let ratio = (value / max).clamp(0.0, 1.0) as f32;
            fill.set_width((rect.width() * ratio).max(2.0));
            ui.painter().rect_filled(fill, 2.0, color);
        }
        ui.label(RichText::new(fmt_num(value, 1)).size(12.0).color(CYAN));
    });
}

pub fn riven_form(ui: &mut egui::Ui, r: &mut RivenStats) -> bool {
    let mut changed = false;
    let drag = |ui: &mut egui::Ui, value: &mut f64, lo: f64, hi: f64| -> bool {
        ui.add(egui::DragValue::new(value).range(lo..=hi).speed(1.0))
            .changed()
    };
    egui::Grid::new("riven_form_grid")
        .num_columns(4)
        .spacing(egui::vec2(10.0, 6.0))
        .show(ui, |ui| {
            ui.label("Da?o %");
            changed |= drag(ui, &mut r.dmg, -100.0, 400.0);
            ui.label("Prob. cr?tico %");
            changed |= drag(ui, &mut r.cc, -100.0, 400.0);
            ui.end_row();

            ui.label("Da?o cr?tico %");
            changed |= drag(ui, &mut r.cd, -100.0, 400.0);
            ui.label("Prob. estado %");
            changed |= drag(ui, &mut r.sc, -100.0, 400.0);
            ui.end_row();

            ui.label("Multishot %");
            changed |= drag(ui, &mut r.ms, -100.0, 400.0);
            ui.label("Cadencia %");
            changed |= drag(ui, &mut r.fr, -100.0, 200.0);
            ui.end_row();

            ui.label("Recarga %");
            changed |= drag(ui, &mut r.rl, -100.0, 200.0);
            ui.label("Cargador %");
            changed |= drag(ui, &mut r.mag, -100.0, 200.0);
            ui.end_row();

            ui.label("Duraci?n estado %");
            changed |= drag(ui, &mut r.status_duration, -100.0, 200.0);
            ui.label("Impacto");
            changed |= drag(ui, &mut r.impact, -100.0, 400.0);
            ui.end_row();

            ui.label("Perforaci?n");
            changed |= drag(ui, &mut r.puncture, -100.0, 400.0);
            ui.label("Corte");
            changed |= drag(ui, &mut r.slash, -100.0, 400.0);
            ui.end_row();
        });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label("Elemento");
        let elems = [
            "(ninguno)",
            "Heat",
            "Cold",
            "Electricity",
            "Toxin",
            "Blast",
            "Corrosive",
            "Magnetic",
            "Radiation",
            "Viral",
            "Gas",
        ]
        .map(str::to_owned)
        .to_vec();
        if r.element.is_empty() {
            r.element = "(ninguno)".to_owned();
        }
        if combo(ui, "riven_elem", &mut r.element, &elems) {
            changed = true;
            if r.element == "(ninguno)" {
                r.element.clear();
            }
        }
        ui.label("Elemento %");
        changed |= drag(ui, &mut r.elem_pct, -100.0, 400.0);
    });
    ui.horizontal(|ui| {
        ui.label("Facci?n");
        let factions = [
            "(ninguno)",
            "Grineer",
            "Corpus",
            "Infested",
            "Orokin",
            "Sentient",
            "Murmur",
        ]
        .map(str::to_owned)
        .to_vec();
        if r.faction.is_empty() {
            r.faction = "(ninguno)".to_owned();
        }
        if combo(ui, "riven_fac", &mut r.faction, &factions) {
            changed = true;
            if r.faction == "(ninguno)" {
                r.faction.clear();
            }
        }
        ui.label("Facci?n %");
        changed |= drag(ui, &mut r.faction_pct, -100.0, 400.0);
    });
    changed
}

pub fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::NONE
        .fill(color.linear_multiply(0.16))
        .stroke(Stroke::new(1.0, color.linear_multiply(0.7)))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(6, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(color));
        });
}

pub fn stat_line(ui: &mut egui::Ui, label: &str, value: &str, color: Color32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).color(MUTED));
        ui.label(RichText::new(value).strong().color(color));
    });
}

/// Web `weakSel`: 0% (body), 25%, 50%, 100% (head), preserving a custom persisted value.
pub fn weak_selector(ui: &mut egui::Ui, id: &str, weak: &mut f64) -> bool {
    let presets = [
        (0.0, "0% (cuerpo)"),
        (25.0, "25%"),
        (50.0, "50%"),
        (100.0, "100% (cabeza)"),
    ];
    let mut options: Vec<String> = presets.iter().map(|(_, l)| (*l).to_owned()).collect();
    let current_idx = presets.iter().position(|(v, _)| (*v - *weak).abs() < 1e-9);
    if current_idx.is_none() {
        options.push(format!("{weak:.0}% (personalizado)"));
    }
    let mut idx = current_idx.unwrap_or(options.len() - 1);
    ui.label("Puntos débiles");
    if combo_index(ui, id, &mut idx, &options) {
        if idx < presets.len() {
            *weak = presets[idx].0;
            return true;
        }
    }
    false
}

fn arc_integer_control(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    min: i64,
    max: i64,
    speed: f64,
) -> bool {
    let mut v = value.round().clamp(min as f64, max as f64) as i64;
    ui.label(label);
    let resp = ui.add(egui::DragValue::new(&mut v).range(min..=max).speed(speed));
    if resp.changed() {
        *value = v as f64;
        return true;
    }
    false
}

/// Shared arcane slot (web `ArcaneSlot.tsx` / `BuildResultView.tsx`): selector with disabled
/// unmodeled entries, conditional controls, exact `arcaneInfo` text, wiki link and optional
/// Auto arcanes checkbox. Returns true when anything changed (caller marks pending; never starts
/// a simulation automatically).
pub fn arcane_slot(
    ui: &mut egui::Ui,
    id_prefix: &str,
    cat: &WebCatalog,
    w: &WebWeapon,
    arc: &mut String,
    state: &mut ArcaneState,
    show_auto: bool,
    auto_arc: &mut bool,
    note: &str,
) -> bool {
    let mut changed = false;
    let opts = model::arcane_options(cat, w);
    if opts.is_empty() {
        ui.label(
            RichText::new("No hay arcanos en la biblioteca para este tipo de arma todavía.")
                .size(11.0)
                .color(MUTED),
        );
    } else {
        let selected = if arc.is_empty() {
            "(ninguno)".to_owned()
        } else {
            arc.clone()
        };
        egui::ComboBox::from_id_salt(format!("{id_prefix}_arcane_combo"))
            .width(250.0)
            .selected_text(selected)
            .show_ui(ui, |ui| {
                if ui.selectable_label(arc.is_empty(), "(ninguno)").clicked() {
                    arc.clear();
                    changed = true;
                }
                for a in &opts {
                    let name = a.get("name").and_then(Value::as_str).unwrap_or("");
                    if name.is_empty() {
                        continue;
                    }
                    let disabled = a.get("modeled") == Some(&Value::Bool(false))
                        || a.get("kind").and_then(Value::as_str) == Some("unmodeled");
                    if disabled {
                        let reason = a
                            .get("note")
                            .and_then(Value::as_str)
                            .filter(|n| !n.is_empty())
                            .unwrap_or("Not modeled");
                        ui.add_enabled(
                            false,
                            egui::Button::new(RichText::new(name).color(ACCENT)).frame(false),
                        )
                        .on_disabled_hover_text(format!("No modelado: {reason}"));
                    } else if ui.selectable_label(arc.as_str() == name, name).clicked() {
                        *arc = name.to_owned();
                        changed = true;
                    }
                }
            });
    }
    let cur = model::current_arcane(cat, w, arc, state);
    if let Some(c) = &cur {
        let kind = c.get("kind").and_then(Value::as_str).unwrap_or("");
        match kind {
            "conditionalCrit" => {
                changed |= ui
                    .checkbox(&mut state.overcharge, "Escudos de sobrecarga activos")
                    .changed();
            }
            "weakCrit" => {
                changed |= ui
                    .checkbox(&mut state.accuracy, "Buff de rodadura activo (4 s)")
                    .changed();
            }
            "ammoEfficiency" => {
                changed |= ui
                    .checkbox(&mut state.akimbo, "Deslizándose / planeando")
                    .changed();
            }
            "baseDamage" => {
                changed |= ui
                    .checkbox(&mut state.dauntless, "Sobreguardia disponible")
                    .changed();
            }
            "randomStatus" => {
                changed |= ui
                    .checkbox(&mut state.scourge, "Combo por debajo de 6×")
                    .changed();
            }
            "buffCrit" => {
                ui.horizontal(|ui| {
                    let mut v = state.kinship_buffs;
                    ui.label("Buffs de Warframe activos");
                    if ui
                        .add(
                            egui::DragValue::new(&mut v)
                                .range(0..=model::ARC_KINSHIP_MAX_BUFFS)
                                .speed(1.0),
                        )
                        .changed()
                    {
                        state.kinship_buffs = v;
                        changed = true;
                    }
                });
                ui.label(
                    RichText::new(
                        "Empieza en 3 buffs (ejemplo de la wiki); Auto arcanos asume 3 buffs.",
                    )
                    .size(11.0)
                    .color(MUTED),
                );
            }
            "warframeArmorDamage" => {
                ui.horizontal(|ui| {
                    changed |= arc_integer_control(
                        ui,
                        "Armadura del Warframe",
                        &mut state.warframe_armor,
                        0,
                        1500,
                        10.0,
                    );
                });
                ui.label(
                    RichText::new("0–1000 no da nada; tope 1500 de armadura (+500%).")
                        .size(11.0)
                        .color(MUTED),
                );
            }
            "conditionalMultishotEnergy" => {
                changed |= ui
                    .checkbox(
                        &mut state.primary_overcharge_active,
                        "Energía por encima del 90%",
                    )
                    .changed();
                ui.horizontal(|ui| {
                    changed |= arc_integer_control(
                        ui,
                        "Energía máxima del Warframe",
                        &mut state.primary_overcharge_energy,
                        0,
                        1000,
                        10.0,
                    );
                });
                ui.label(
                    RichText::new("Tope 1000 de energía máxima (+350% multishot).")
                        .size(11.0)
                        .color(MUTED),
                );
            }
            "conditionalMultishotReload" => {
                changed |= ui
                    .checkbox(&mut state.vendetta_close, "Baja a 5 m (sostenido)")
                    .changed();
                ui.label(
                    RichText::new("Asume el buff de 15 s refrescado; la distancia/muertes reales no se simulan.")
                        .size(11.0)
                        .color(MUTED),
                );
            }
            "conditionalReload" => {
                changed |= ui
                    .checkbox(
                        &mut state.fractal_reset_active,
                        "Lanzamiento de habilidad en los últimos 5 s",
                    )
                    .changed();
            }
            "conditionalElement" => {
                ui.horizontal(|ui| {
                    changed |= arc_integer_control(
                        ui,
                        "Acumulaciones por lanzamiento de habilidad",
                        &mut state.melee_exposure_stacks,
                        0,
                        4,
                        1.0,
                    );
                });
                ui.label(
                    RichText::new("+60% daño Corrosivo por pila (máx. 4 = +240%).")
                        .size(11.0)
                        .color(MUTED),
                );
            }
            "shieldDamage" => {
                ui.horizontal(|ui| {
                    changed |= arc_integer_control(
                        ui,
                        "Escudos actuales",
                        &mut state.retaliation_shields,
                        0,
                        2800,
                        200.0,
                    );
                    changed |= arc_integer_control(
                        ui,
                        "Sobreescudos actuales",
                        &mut state.retaliation_overshields,
                        0,
                        1600,
                        200.0,
                    );
                });
                ui.label(
                    RichText::new("30% por 200 escudos, 15% por 200 sobreescudos; aditivo con Pressure Point.")
                        .size(11.0)
                        .color(MUTED),
                );
            }
            _ => {}
        }
    }
    let info = model::arcane_info(cat, w, arc, state);
    if !info.is_empty() {
        ui.label(RichText::new(info).size(11.0).color(MUTED));
    }
    if !arc.is_empty() {
        if let Some(wiki) = cat
            .arcane_list()
            .iter()
            .find(|a| a.get("name").and_then(Value::as_str) == Some(arc.as_str()))
            .and_then(|a| a.get("wiki"))
            .and_then(Value::as_str)
            .filter(|u| !u.is_empty())
        {
            ui.hyperlink_to("Wiki ↗", wiki)
                .on_hover_text(format!("{arc} en WARFRAME Wiki"));
        }
    }
    if show_auto {
        changed |= ui.checkbox(auto_arc, "Arcanos automáticos").changed();
    }
    if !note.is_empty() {
        ui.label(RichText::new(note).size(11.0).color(MUTED));
    }
    changed
}
