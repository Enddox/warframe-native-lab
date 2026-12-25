use eframe::egui::{self, RichText};
use warframe_core::types::Mod;

use crate::app::WarframeApp;
use crate::theme::{CYAN, GOLD, GREEN, MUTED, TEXT};
use crate::widgets::{badge, card};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Mods,
    Arcanes,
}

fn mod_brief(m: &Mod) -> String {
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
    pct("elem", "elemento");
    pct("fdmg", "facción");
    pct("impact", "impacto");
    pct("puncture", "perforación");
    pct("slash", "corte");
    if parts.is_empty() {
        String::new()
    } else {
        parts.join(", ")
    }
}

fn truncate(s: &str, max: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i >= max {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = app.data.clone();
    // Library state is ephemeral UI state kept in egui memory, avoiding extra persisted fields.
    let tab_id = egui::Id::new("library_tab");
    let query_id = egui::Id::new("library_query");
    let only_modeled_id = egui::Id::new("library_only_modeled");
    let mut tab = ui
        .ctx()
        .data(|d| d.get_temp::<u8>(tab_id))
        .map(|v| if v == 1 { Tab::Arcanes } else { Tab::Mods })
        .unwrap_or(Tab::Mods);
    let mut query = ui
        .ctx()
        .data(|d| d.get_temp::<String>(query_id))
        .unwrap_or_default();
    let mut only_modeled = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(only_modeled_id))
        .unwrap_or(false);

    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.heading(
            RichText::new("Biblioteca de mods y arcanos")
                .size(24.0)
                .color(TEXT),
        );
        ui.label(
            RichText::new("Todo el catálogo verificado, con estado de modelado y enlace a la wiki")
                .color(MUTED),
        );
    });
    ui.add_space(4.0);
    card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(tab == Tab::Mods, format!("Mods ({})", data.mods.all.len()))
                .clicked()
            {
                tab = Tab::Mods;
            }
            if ui
                .selectable_label(
                    tab == Tab::Arcanes,
                    format!("Arcanos ({})", data.arcanes.len()),
                )
                .clicked()
            {
                tab = Tab::Arcanes;
            }
            ui.separator();
            ui.label("Buscar");
            ui.add(
                egui::TextEdit::singleline(&mut query)
                    .id_salt("library_query_edit")
                    .hint_text("nombre, categoría, efecto…")
                    .desired_width(280.0),
            );
            if !query.is_empty() && ui.button("Limpiar").clicked() {
                query.clear();
            }
            ui.checkbox(&mut only_modeled, "Solo modelados");
        });
    });
    ui.add_space(8.0);

    ui.ctx()
        .data_mut(|d| d.insert_temp(tab_id, if tab == Tab::Arcanes { 1u8 } else { 0u8 }));
    ui.ctx()
        .data_mut(|d| d.insert_temp(query_id, query.clone()));
    ui.ctx()
        .data_mut(|d| d.insert_temp(only_modeled_id, only_modeled));

    let q = query.trim().to_lowercase();
    match tab {
        Tab::Mods => {
            let rows: Vec<&Mod> = data
                .mods
                .all
                .iter()
                .filter(|m| {
                    (!only_modeled || (m.modeled && !m.exilus))
                        && (q.is_empty()
                            || m.name.to_lowercase().contains(&q)
                            || m.category.to_lowercase().contains(&q)
                            || m.note.to_lowercase().contains(&q)
                            || m.family.to_lowercase().contains(&q))
                })
                .collect();
            ui.label(
                RichText::new(format!("{} mods visibles", rows.len()))
                    .size(12.0)
                    .color(GOLD),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("library_mods_scroll")
                .auto_shrink([false, false])
                .show_rows(ui, 44.0, rows.len(), |ui, range| {
                    for i in range {
                        let m = rows[i];
                        ui.push_id(("library_mod", i, &m.name), |ui| {
                            egui::Frame::NONE
                                .fill(if i % 2 == 0 {
                                    egui::Color32::from_rgb(24, 24, 30)
                                } else {
                                    egui::Color32::from_rgb(27, 27, 34)
                                })
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    // Keep the "wiki ↗" link on-screen on narrow windows by
                                    // trimming the summary to the remaining row width.
                                    let max_chars = (((ui.available_width() - 465.0) / 6.0).floor()
                                        as usize)
                                        .clamp(24, 90);
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [190.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(&m.name).strong().color(TEXT),
                                            ),
                                        );
                                        ui.add_sized(
                                            [65.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(m.family.as_str())
                                                    .size(11.0)
                                                    .color(MUTED),
                                            ),
                                        );
                                        if m.modeled && !m.exilus {
                                            badge(ui, "modelado", GREEN);
                                        } else if m.exilus {
                                            badge(ui, "Exilus", MUTED);
                                        } else {
                                            badge(ui, "no modelado", MUTED);
                                        }
                                        if m.conditional {
                                            badge(ui, "condicional", GOLD);
                                        }
                                        let brief = mod_brief(m);
                                        let summary = if brief.is_empty() {
                                            m.note.clone()
                                        } else {
                                            format!("{brief} — {}", m.note)
                                        };
                                        ui.label(
                                            RichText::new(truncate(&summary, max_chars))
                                                .size(11.5)
                                                .color(MUTED),
                                        );
                                        if !m.wiki.is_empty() {
                                            ui.hyperlink_to("wiki ↗", &m.wiki);
                                        }
                                    });
                                });
                        });
                    }
                });
        }
        Tab::Arcanes => {
            let rows: Vec<_> = data
                .arcanes
                .iter()
                .filter(|a| {
                    (!only_modeled || a.modeled)
                        && (q.is_empty()
                            || a.name.to_lowercase().contains(&q)
                            || a.kind.to_lowercase().contains(&q)
                            || a.slot.to_lowercase().contains(&q)
                            || a.note.to_lowercase().contains(&q))
                })
                .collect();
            ui.label(
                RichText::new(format!("{} arcanos visibles", rows.len()))
                    .size(12.0)
                    .color(GOLD),
            );
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .id_salt("library_arcanes_scroll")
                .auto_shrink([false, false])
                .show_rows(ui, 46.0, rows.len(), |ui, range| {
                    for i in range {
                        let a = rows[i];
                        ui.push_id(("library_arcane", i, &a.name), |ui| {
                            egui::Frame::NONE
                                .fill(if i % 2 == 0 {
                                    egui::Color32::from_rgb(24, 24, 30)
                                } else {
                                    egui::Color32::from_rgb(27, 27, 34)
                                })
                                .inner_margin(egui::Margin::symmetric(8, 4))
                                .show(ui, |ui| {
                                    let max_chars = (((ui.available_width() - 450.0) / 6.0).floor()
                                        as usize)
                                        .clamp(24, 100);
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [190.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(&a.name).strong().color(TEXT),
                                            ),
                                        );
                                        ui.add_sized(
                                            [85.0, 18.0],
                                            egui::Label::new(
                                                RichText::new(&a.slot).size(11.0).color(CYAN),
                                            ),
                                        );
                                        if a.modeled {
                                            badge(ui, "modelado", GREEN);
                                        } else {
                                            badge(ui, "desactivado", MUTED);
                                        }
                                        ui.label(
                                            RichText::new(truncate(&a.note, max_chars))
                                                .size(11.5)
                                                .color(MUTED),
                                        );
                                        if !a.wiki.is_empty() {
                                            ui.hyperlink_to("wiki ↗", &a.wiki);
                                        }
                                    });
                                });
                        });
                    }
                });
        }
    }
}
