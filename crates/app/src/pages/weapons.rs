use eframe::egui::{self, RichText};
use serde::{Deserialize, Serialize};
use warframe_core::{Slot, Weapon};

use crate::app::WarframeApp;
use crate::state::Page;
use crate::theme::{CYAN, GOLD, MUTED, TEXT};
use crate::widgets::{badge, card, combo, fmt_num, fmt_pct, primary_button, secondary_button};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct WeaponsPageState {
    pub slot: Slot,
    pub query: String,
    pub selected: Option<(Slot, String)>,
    pub sort_by: String,
    pub sort_desc: bool,
    pub class_filter: String,
    pub incarnon_only: bool,
}

impl Default for WeaponsPageState {
    fn default() -> Self {
        Self {
            slot: Slot::Primary,
            query: String::new(),
            selected: None,
            sort_by: "name".to_owned(),
            sort_desc: false,
            class_filter: String::new(),
            incarnon_only: false,
        }
    }
}

impl WeaponsPageState {
    pub fn new() -> Self {
        Self::default()
    }
}

#[derive(Debug, Clone)]
enum Action {
    None,
    UseInBuild(Weapon, usize),
    CompareRiven(Weapon, usize),
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let data = app.data.clone();
    let mut slot = app.weapons.slot;
    let mut query = app.weapons.query.clone();
    let mut selected = app.weapons.selected.clone();
    let mut sort_by = app.weapons.sort_by.clone();
    let mut sort_desc = app.weapons.sort_desc;
    let mut class_filter = app.weapons.class_filter.clone();
    let mut incarnon_only = app.weapons.incarnon_only;
    let mut action = Action::None;

    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.heading(RichText::new("Catálogo de armas").size(24.0).color(TEXT));
        ui.label(
            RichText::new("Explora las 623 armas verificadas y abre una build o comparación")
                .color(MUTED),
        );
    });
    ui.add_space(4.0);
    card(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Slot").color(MUTED));
            for s in Slot::all() {
                if ui.selectable_label(slot == s, s.label()).clicked() {
                    slot = s;
                    selected = None;
                    class_filter.clear();
                }
            }
            ui.separator();
            ui.label(RichText::new("Buscar").color(MUTED));
            ui.add(
                egui::TextEdit::singleline(&mut query)
                    .id_salt("weapons_query")
                    .hint_text("Strun, Soma, Lex…")
                    .desired_width(240.0),
            );
            if !query.is_empty() && ui.button("Limpiar").clicked() {
                query.clear();
            }
            let all = data.weapons_for(slot);
            let count = all
                .iter()
                .filter(|w| w.name.to_lowercase().contains(&query.to_lowercase()))
                .count();
            ui.label(
                RichText::new(format!("{count} / {} armas", all.len()))
                    .size(12.0)
                    .color(GOLD),
            );
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let sorts = [
                ("name", "Nombre"),
                ("damage", "Da?o"),
                ("dps", "DPS sostenido"),
                ("crit", "Cr?tico esperado"),
                ("status", "Estado"),
                ("fire", "Cadencia"),
            ];
            let current_sort = sorts
                .iter()
                .find(|(k, _)| *k == sort_by)
                .map(|(_, l)| *l)
                .unwrap_or("Nombre");
            ui.label(RichText::new("Ordenar por").color(MUTED));
            egui::ComboBox::from_id_salt("weapons_sort_combo")
                .selected_text(current_sort)
                .show_ui(ui, |ui| {
                    for (k, label) in sorts {
                        if ui
                            .selectable_value(&mut sort_by, k.to_owned(), label)
                            .changed()
                        {
                            sort_desc = k != "name";
                        }
                    }
                });
            if ui
                .small_button(if sort_desc { "? Desc" } else { "? Asc" })
                .on_hover_text("Cambiar direcci?n de ordenaci?n")
                .clicked()
            {
                sort_desc = !sort_desc;
            }
            ui.separator();
            let classes: Vec<String> = {
                let mut c: Vec<String> = data
                    .weapons_for(slot)
                    .iter()
                    .map(|w| w.class.clone())
                    .filter(|c| !c.is_empty())
                    .collect();
                c.sort();
                c.dedup();
                c
            };
            let mut class_sel = if class_filter.is_empty() {
                "(todas)".to_owned()
            } else {
                class_filter.clone()
            };
            let mut class_opts = vec!["(todas)".to_owned()];
            class_opts.extend(classes);
            ui.label(RichText::new("Clase").color(MUTED));
            if combo(ui, "weapons_class_combo", &mut class_sel, &class_opts) {
                class_filter = if class_sel == "(todas)" {
                    String::new()
                } else {
                    class_sel
                };
                selected = None;
            }
            ui.checkbox(&mut incarnon_only, "Solo Incarnon");
        });
    });
    ui.add_space(8.0);

    let mut weapons: Vec<&Weapon> = data
        .weapons_for(slot)
        .iter()
        .filter(|w| {
            w.name.to_lowercase().contains(&query.to_lowercase())
                && (class_filter.is_empty() || w.class == class_filter)
                && (!incarnon_only || w.incarnon)
        })
        .collect();
    weapons.sort_by(|a, b| {
        let ord = match sort_by.as_str() {
            "damage" => a.main().total_damage.total_cmp(&b.main().total_damage),
            "dps" => a
                .calc
                .sustained
                .unwrap_or(a.calc.exp_dps)
                .total_cmp(&b.calc.sustained.unwrap_or(b.calc.exp_dps)),
            "crit" => a.calc.crit_eff.total_cmp(&b.calc.crit_eff),
            "status" => a.calc.sc.total_cmp(&b.calc.sc),
            "fire" => a.calc.rate.total_cmp(&b.calc.rate),
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        };
        if sort_desc { ord.reverse() } else { ord }
    });

    let avail_h = (ui.available_height() - 230.0).max(240.0);
    egui::ScrollArea::vertical()
        .id_salt("weapons_scroll")
        .auto_shrink([false, false])
        .max_height(avail_h)
        .show(ui, |ui| {
            egui::Grid::new("weapons_grid")
                .num_columns(9)
                .striped(true)
                .spacing(egui::vec2(12.0, 5.0))
                .show(ui, |ui| {
                    for h in [
                        "Arma",
                        "Clase",
                        "Daño",
                        "Crítico",
                        "Estado",
                        "Multishot",
                        "DPS sost.",
                        "Inc.",
                        "Acciones",
                    ] {
                        ui.label(RichText::new(h).strong().color(GOLD));
                    }
                    ui.end_row();
                    for w in &weapons {
                        let key = w.key.clone();
                        let is_sel = selected
                            .as_ref()
                            .is_some_and(|(s, n)| s == &w.slot && n == &w.name);
                        if ui
                            .selectable_label(is_sel, RichText::new(&w.name).color(TEXT))
                            .clicked()
                        {
                            selected = Some((w.slot, w.name.clone()));
                        }
                        ui.label(
                            RichText::new(if w.class.is_empty() { "—" } else { &w.class })
                                .color(MUTED),
                        );
                        ui.label(RichText::new(fmt_num(w.main().total_damage, 1)).color(TEXT));
                        ui.label(
                            RichText::new(format!(
                                "{} / x{}",
                                fmt_pct(w.calc.cc, 1),
                                fmt_num(w.calc.cm, 2)
                            ))
                            .color(TEXT),
                        );
                        ui.label(RichText::new(fmt_pct(w.calc.sc, 1)).color(TEXT));
                        ui.label(RichText::new(fmt_num(w.calc.ms, 2)).color(TEXT));
                        ui.label(
                            RichText::new(fmt_num(w.calc.sustained.unwrap_or(w.calc.exp_dps), 0))
                                .color(CYAN),
                        );
                        if w.incarnon {
                            badge(ui, "Incarnon", GOLD);
                        } else {
                            ui.label(RichText::new("—").color(MUTED));
                        }
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("Build")
                                .on_hover_text("Usar en Build")
                                .clicked()
                            {
                                action = Action::UseInBuild((*w).clone(), w.main_index);
                            }
                            if ui
                                .small_button("Riven")
                                .on_hover_text("Comparar Rivens con esta arma")
                                .clicked()
                            {
                                action = Action::CompareRiven((*w).clone(), w.main_index);
                            }
                        });
                        let _ = key;
                        ui.end_row();
                    }
                });
        });

    ui.add_space(8.0);
    if let Some((sel_slot, sel_name)) = &selected {
        if let Some(w) = data.weapon(*sel_slot, sel_name) {
            card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&w.name).size(19.0).strong().color(TEXT));
                    if w.incarnon {
                        badge(ui, "Incarnon Genesis", GOLD);
                    }
                    badge(ui, w.slot.label(), CYAN);
                    if !w.wiki.is_empty() {
                        ui.hyperlink_to("Abrir wiki ↗", &w.wiki);
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Clase: {}",
                            if w.class.is_empty() { "—" } else { &w.class }
                        ))
                        .color(MUTED),
                    );
                    ui.separator();
                    ui.label(RichText::new(format!("Ataques: {}", w.entries.len())).color(MUTED));
                    ui.separator();
                    ui.label(
                        RichText::new(format!(
                            "DPS sostenido catálogo: {}",
                            fmt_num(w.calc.sustained.unwrap_or(w.calc.exp_dps), 0)
                        ))
                        .color(CYAN),
                    );
                });
                ui.add_space(6.0);
                egui::Grid::new("weapon_detail_attacks")
                    .num_columns(8)
                    .striped(true)
                    .spacing(egui::vec2(12.0, 4.0))
                    .show(ui, |ui| {
                        for h in [
                            "Ataque", "Trigger", "Daño", "Total", "Crítico", "Estado", "Cadencia",
                            "Acción",
                        ] {
                            ui.label(RichText::new(h).strong().color(GOLD));
                        }
                        ui.end_row();
                        for (idx, e) in w.entries.iter().enumerate() {
                            ui.label(RichText::new(&e.attack_name).color(TEXT));
                            ui.label(RichText::new(&e.trigger).color(MUTED));
                            ui.label(fmt_num(e.damage.sum(), 1));
                            ui.label(fmt_num(e.total_damage, 1));
                            ui.label(format!(
                                "{} / x{}",
                                fmt_pct(e.crit_chance, 1),
                                fmt_num(e.crit_multiplier, 2)
                            ));
                            ui.label(fmt_pct(e.status_chance, 1));
                            ui.label(format!("{:.2}/s", e.rate(w.slot)));
                            ui.horizontal(|ui| {
                                if ui.small_button("Build").clicked() {
                                    action = Action::UseInBuild(w.clone(), idx);
                                }
                                if ui.small_button("Riven").clicked() {
                                    action = Action::CompareRiven(w.clone(), idx);
                                }
                            });
                            ui.end_row();
                        }
                    });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, "Abrir en Build").clicked() {
                        action = Action::UseInBuild(w.clone(), w.main_index);
                    }
                    if secondary_button(ui, "Comparar Rivens").clicked() {
                        action = Action::CompareRiven(w.clone(), w.main_index);
                    }
                });
            });
        }
    } else {
        card(ui, |ui| {
            ui.label(RichText::new("Selecciona un arma de la tabla para ver sus modos de ataque y abrirla en Build.").color(MUTED));
        });
    }

    app.weapons.slot = slot;
    app.weapons.query = query;
    app.weapons.selected = selected;
    app.weapons.sort_by = sort_by;
    app.weapons.sort_desc = sort_desc;
    app.weapons.class_filter = class_filter;
    app.weapons.incarnon_only = incarnon_only;

    match action {
        Action::None => {}
        Action::UseInBuild(w, idx) => {
            app.build.form.weapon_slot = w.slot;
            app.build.form.weapon_name = w.name.clone();
            app.build.form.attack_index = idx;
            app.build.form.arcane_name.clear();
            app.build.form.progenitor.clear();
            app.build.form.incarnon = [-1, -1, -1];
            app.build.result = None;
            app.build.error = None;
            app.page = Page::Build;
        }
        Action::CompareRiven(w, idx) => {
            app.riven.form.weapon_slot = w.slot;
            app.riven.form.weapon_name = w.name.clone();
            app.riven.form.attack_index = idx;
            app.riven.form.arcane_name.clear();
            app.riven.form.progenitor.clear();
            app.riven.form.incarnon = [-1, -1, -1];
            app.riven.result = None;
            app.riven.error = None;
            app.page = Page::Riven;
        }
    }
}
