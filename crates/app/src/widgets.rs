use eframe::egui::{self, Color32, RichText, Stroke};
use serde_json::Value;
use warframe_core::enemy::EnemyConfig as FormEnemyConfig;
use warframe_core::riven::RivenStats;
use warframe_core::riven_stats::{
    RIVEN_ELEMENTS, RIVEN_FACTIONS, RIVEN_STATS, RivenClass, RivenGroup, RivenStatDef,
    clean_selector, riven_field_ranges, riven_stat_available, riven_stat_def,
    riven_stat_display_label, riven_stat_hint,
};
use warframe_core::web_engine::model::{self, ArcaneState};
use warframe_core::web_engine::{WebCatalog, WebWeapon};

use crate::state::{enemy_from_preset, enemy_presets, faction_keys};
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

fn normalize_search(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            other => other,
        })
        .collect()
}

/// Searchable combo box: the popup starts with a text field that filters the options as you type
/// (case- and accent-insensitive). Clicking an option selects it and closes the popup; Enter
/// selects the first matching option. Escape or clicking outside closes without changing.
pub fn combo_search(
    ui: &mut egui::Ui,
    id: &str,
    selected: &mut String,
    options: &[String],
    width: f32,
) -> bool {
    let mut changed = false;
    let open_key = egui::Id::new((id, "open"));
    let query_key = egui::Id::new((id, "query"));
    let search_id = egui::Id::new((id, "search"));
    let was_open = ui.data(|d| d.get_temp::<bool>(open_key).unwrap_or(false));
    let mut open_now = false;
    let mut pick: Option<String> = None;
    egui::ComboBox::from_id_salt(id)
        .width(width)
        .height(340.0)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .selected_text(if selected.is_empty() {
            "(ninguno)".to_owned()
        } else {
            selected.clone()
        })
        .show_ui(ui, |ui| {
            open_now = true;
            let mut query = ui.data(|d| d.get_temp::<String>(query_key).unwrap_or_default());
            let edit = ui.add(
                egui::TextEdit::singleline(&mut query)
                    .id(search_id)
                    .hint_text("Escribe para buscar…")
                    .desired_width((width - 8.0).max(120.0)),
            );
            if !was_open {
                edit.request_focus();
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let needle = normalize_search(query.trim());
            let filtered: Vec<&String> = options
                .iter()
                .filter(|o| needle.is_empty() || normalize_search(o).contains(&needle))
                .collect();
            ui.separator();
            egui::ScrollArea::vertical()
                .id_salt((id, "scroll"))
                .max_height(250.0)
                .show(ui, |ui| {
                    if filtered.is_empty() {
                        ui.label(RichText::new("Sin resultados").color(MUTED));
                    }
                    for opt in &filtered {
                        if ui
                            .selectable_label(*opt == selected, opt.as_str())
                            .clicked()
                        {
                            pick = Some((*opt).clone());
                        }
                    }
                });
            if enter {
                if let Some(first) = filtered.first() {
                    pick = Some((*first).clone());
                }
            }
            ui.data_mut(|d| d.insert_temp(query_key, query));
            if pick.is_some() {
                ui.close();
            }
        });
    if let Some(opt) = pick {
        if *selected != opt {
            *selected = opt;
            changed = true;
        }
    }
    if open_now && changed {
        ui.data_mut(|d| {
            d.insert_temp(open_key, false);
            d.insert_temp(query_key, String::new());
        });
    } else if open_now {
        ui.data_mut(|d| d.insert_temp(open_key, true));
    } else if was_open {
        ui.data_mut(|d| {
            d.insert_temp(open_key, false);
            d.insert_temp(query_key, String::new());
        });
    }
    changed
}

pub fn combo(ui: &mut egui::Ui, id: &str, selected: &mut String, options: &[String]) -> bool {
    if options.len() >= 10 {
        return combo_search(ui, id, selected, options, 220.0);
    }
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

/// Enemy selector shared by Build and Ranking Riven: preset combo (with «Personalizado»),
/// faction, base health/shield/armor/armor cap/base level, level and scenario toggles.
/// Returns true when any value changed.
pub fn enemy_picker(
    ui: &mut egui::Ui,
    id_prefix: &str,
    cat: &WebCatalog,
    enemy: &mut FormEnemyConfig,
) -> bool {
    let mut changed = false;
    let presets = enemy_presets(cat);
    let mut preset_options = vec!["Personalizado".to_owned()];
    preset_options.extend(presets.iter().map(|(name, _)| name.clone()));
    let mut preset_sel = enemy
        .preset
        .and_then(|i| presets.get(i).map(|(name, _)| name.clone()))
        .unwrap_or_else(|| "Personalizado".to_owned());
    ui.horizontal(|ui| {
        ui.label("Enemigo");
        if combo(
            ui,
            &format!("{id_prefix}_enemy_preset"),
            &mut preset_sel,
            &preset_options,
        ) {
            if preset_sel == "Personalizado" {
                enemy.preset = None;
                enemy.name = "Custom enemy".to_owned();
            } else if let Some(idx) = presets.iter().position(|(name, _)| *name == preset_sel) {
                *enemy = enemy_from_preset(
                    &presets[idx].1,
                    idx,
                    enemy.level,
                    enemy.eximus,
                    enemy.steel_path,
                    enemy.shield_gate,
                );
            }
            changed = true;
        }
    });
    let faction_options = faction_keys(cat);
    ui.horizontal_wrapped(|ui| {
        ui.label("Facción");
        let mut faction = enemy.faction.clone();
        if combo(
            ui,
            &format!("{id_prefix}_enemy_faction"),
            &mut faction,
            &faction_options,
        ) {
            enemy.faction = faction;
            enemy.preset = None;
            if !model::faction_supports_shield(cat, &enemy.faction) {
                enemy.shield = 0.0;
            }
            if !model::faction_supports_armor(cat, &enemy.faction) {
                enemy.armor = 0.0;
                enemy.armor_cap = 0.0;
            }
            changed = true;
        }
        ui.label(RichText::new(format!("Nivel {}", enemy.level.round() as i32)).color(GOLD));
    });
    let faction_shield = model::faction_supports_shield(cat, &enemy.faction);
    let faction_armor = model::faction_supports_armor(cat, &enemy.faction);

    egui::Grid::new(format!("{id_prefix}_enemy_fields_grid"))
        .num_columns(4)
        .spacing(egui::vec2(10.0, 6.0))
        .show(ui, |ui| {
            ui.label("Salud base");
            if ui
                .add(
                    egui::DragValue::new(&mut enemy.health)
                        .range(1.0..=1e9)
                        .speed(5.0),
                )
                .changed()
            {
                enemy.preset = None;
                changed = true;
            }
            ui.label("Escudo base");
            if ui
                .add_enabled(
                    faction_shield,
                    egui::DragValue::new(&mut enemy.shield)
                        .range(0.0..=1e9)
                        .speed(5.0),
                )
                .changed()
            {
                enemy.preset = None;
                changed = true;
            }
            ui.end_row();

            ui.label("Armadura base");
            if ui
                .add_enabled(
                    faction_armor,
                    egui::DragValue::new(&mut enemy.armor)
                        .range(0.0..=1e6)
                        .speed(5.0),
                )
                .changed()
            {
                enemy.preset = None;
                changed = true;
            }
            ui.label("Tope armadura");
            if ui
                .add_enabled(
                    faction_armor,
                    egui::DragValue::new(&mut enemy.armor_cap)
                        .range(0.0..=100000.0)
                        .speed(5.0),
                )
                .changed()
            {
                enemy.preset = None;
                changed = true;
            }
            ui.end_row();

            ui.label("Nivel base");
            if ui
                .add(
                    egui::DragValue::new(&mut enemy.base_level)
                        .range(1.0..=9999.0)
                        .speed(1.0),
                )
                .changed()
            {
                enemy.preset = None;
                changed = true;
            }
            ui.label("Nivel");
            if ui
                .add(
                    egui::DragValue::new(&mut enemy.level)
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
        changed |= ui.checkbox(&mut enemy.eximus, "Eximus").changed();
        changed |= ui
            .checkbox(&mut enemy.steel_path, "Steel Path (+100 niveles)")
            .changed();
        changed |= ui
            .checkbox(&mut enemy.shield_gate, "Shield gate / recarga enemiga")
            .changed();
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

fn small_combo(ui: &mut egui::Ui, id: &str, selected: &mut String, options: &[String]) -> bool {
    let mut changed = false;
    egui::ComboBox::from_id_salt(id)
        .width(132.0)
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

fn riven_stat_row(
    ui: &mut egui::Ui,
    class: RivenClass,
    r: &mut RivenStats,
    def: &RivenStatDef,
) -> bool {
    let element = r.element.clone();
    let faction = r.faction.clone();
    let label = riven_stat_display_label(class, def);
    let hint = riven_stat_hint(class, def, &element, &faction, false);
    let ranges = riven_field_ranges(class, def, &element, &faction);
    let mut value = r.stat(def.key);
    let invalid = value != 0.0 && !ranges.as_ref().is_some_and(|rg| rg.accepts(value));
    let tooltip = format!(
        "{}: {} (valores admitidos; ver nota de rangos).\n{}",
        def.label,
        hint,
        if def.modeled {
            "Aplicado por el motor exacto de daño."
        } else {
            "No aplicado por el motor de daño de un objetivo (se guarda y valida)."
        }
    );
    ui.label(RichText::new(label).color(if def.modeled { TEXT } else { MUTED }))
        .on_hover_text(tooltip);
    let (speed, lo, hi) = match def.unit {
        "%" => (1.0, -250.0, 500.0),
        "m" => (0.1, -5.0, 10.0),
        "s" => (0.2, -20.0, 30.0),
        _ => (1.0, -50.0, 100.0),
    };
    let response = ui.add(egui::DragValue::new(&mut value).speed(speed).range(lo..=hi));
    let mut changed = false;
    if response.changed() {
        r.set_stat(def.key, value);
        changed = true;
    }
    let hint_text = if invalid {
        format!("fuera de rango (aviso, se aplica) · {hint}")
    } else {
        hint
    };
    ui.label(
        RichText::new(hint_text)
            .size(10.5)
            .color(if invalid { GOLD } else { MUTED }),
    );
    changed
}

fn riven_element_row(ui: &mut egui::Ui, class: RivenClass, r: &mut RivenStats) -> bool {
    let def = riven_stat_def("elv").expect("elv definition");
    let mut changed = false;
    ui.label(RichText::new("Elemento %").color(TEXT))
        .on_hover_text(
            "Elemento básico (Heat, Cold, Electricity, Toxin) o combinado empalmado (Blast, \
             Corrosive, Gas, Magnetic, Radiation, Viral). Los dos son siempre positivos.",
        );
    ui.horizontal(|ui| {
        let mut selected = if clean_selector(&r.element).is_empty() {
            "(ninguno)".to_owned()
        } else {
            clean_selector(&r.element).to_owned()
        };
        let mut options = vec!["(ninguno)".to_owned()];
        options.extend(RIVEN_ELEMENTS.iter().map(|e| (*e).to_owned()));
        if small_combo(ui, "riven_elem", &mut selected, &options) {
            r.element = if selected == "(ninguno)" {
                String::new()
            } else {
                selected
            };
            changed = true;
        }
        let mut value = r.elem_pct;
        let response = ui.add(
            egui::DragValue::new(&mut value)
                .speed(1.0)
                .range(-250.0..=500.0),
        );
        if response.changed() {
            r.elem_pct = value;
            changed = true;
        }
    });
    let hint = riven_stat_hint(class, def, &r.element, &r.faction, false);
    let ranges = riven_field_ranges(class, def, &r.element, &r.faction);
    let invalid = r.elem_pct != 0.0 && !ranges.as_ref().is_some_and(|rg| rg.accepts(r.elem_pct));
    ui.label(
        RichText::new(if invalid {
            format!("fuera de rango (aviso, se aplica) · {hint}")
        } else {
            hint
        })
        .size(10.5)
        .color(if invalid { GOLD } else { MUTED }),
    );
    changed
}

fn riven_faction_row(ui: &mut egui::Ui, class: RivenClass, r: &mut RivenStats) -> bool {
    let def = riven_stat_def("facv").expect("facv definition");
    let mut changed = false;
    ui.label(RichText::new("Facción %").color(TEXT))
        .on_hover_text(
            "Grineer, Corpus, Infested (normales) u Orokin, Scaldra, Techrot (empalmados, \
             siempre positivos). El negativo reduce el daño (×0.55 a ×0.76).",
        );
    ui.horizontal(|ui| {
        let current = clean_selector(&r.faction).to_owned();
        let mut selected = if current.is_empty() {
            "(ninguno)".to_owned()
        } else {
            current.clone()
        };
        let mut options = vec!["(ninguno)".to_owned()];
        options.extend(RIVEN_FACTIONS.iter().map(|f| (*f).to_owned()));
        if !current.is_empty() && !RIVEN_FACTIONS.contains(&current.as_str()) {
            options.push(current.clone());
        }
        if small_combo(ui, "riven_fac", &mut selected, &options) {
            r.faction = if selected == "(ninguno)" {
                String::new()
            } else {
                selected
            };
            changed = true;
        }
        let mut value = r.faction_pct;
        let response = ui.add(
            egui::DragValue::new(&mut value)
                .speed(1.0)
                .range(-250.0..=500.0),
        );
        if response.changed() {
            r.faction_pct = value;
            changed = true;
        }
    });
    let hint = riven_stat_hint(class, def, &r.element, &r.faction, false);
    let ranges = riven_field_ranges(class, def, &r.element, &r.faction);
    let invalid =
        r.faction_pct != 0.0 && !ranges.as_ref().is_some_and(|rg| rg.accepts(r.faction_pct));
    let text = if invalid {
        format!("fuera de rango (aviso, se aplica) · {hint}")
    } else {
        hint
    };
    ui.label(
        RichText::new(text)
            .size(10.5)
            .color(if invalid { GOLD } else { MUTED }),
    );
    changed
}

pub fn riven_form(ui: &mut egui::Ui, r: &mut RivenStats, class: RivenClass) -> bool {
    let mut changed = r.retain_class(class);
    ui.label(
        RichText::new(format!(
            "Clase de Riven: {} · rangos normalizados 1.20× · introduce los valores del Riven a \
             rango máximo (8) tal como los muestra el juego. Los valores fuera de rango se marcan \
             como aviso pero no bloquean el cálculo. En gris: el motor de daño de un objetivo no \
             aplica ese atributo al DPS (se guarda y valida igualmente).",
            class.label()
        ))
        .size(10.5)
        .color(MUTED),
    );
    let groups = [
        (
            RivenGroup::Offense,
            "Daño y crítico",
            "En Melee, Prob. crítico se cuenta ×2 en Heavy Attacks; Cadencia pasa a ser Velocidad de ataque.",
        ),
        (
            RivenGroup::Elements,
            "Elementos, facción y daño físico",
            "Los elementos combinados (Blast, Corrosive, Gas, Magnetic, Radiation, Viral) y las \
             facciones Orokin/Scaldra/Techrot son atributos empalmados (siempre positivos). El daño \
             físico solo suele poder salir si el arma tiene al menos un 25 % de ese tipo.",
        ),
        (
            RivenGroup::Spliced,
            "Atributos empalmados (spliced)",
            "Siempre positivos; el juego permite como máximo 1 atributo empalmado por Riven \
             (incluido el elemento combinado o la facción Orokin/Scaldra/Techrot).",
        ),
        (
            RivenGroup::Ranged,
            "Cargador, recarga y utilidad",
            "Cargador y Recarga afectan al DPS sostenido; el resto de utilidad no se modela en el DPS.",
        ),
        (
            RivenGroup::Melee,
            "Melee",
            "Solo disponible en armas Melee. El optimizador modela daño, crítico, estado y velocidad \
             de ataque normales; el resto de atributos de Heavy Attack/combos no se modela.",
        ),
    ];
    for (group, title, note) in groups {
        let defs: Vec<&RivenStatDef> = RIVEN_STATS
            .iter()
            .filter(|d| d.group == group && riven_stat_available(class, d))
            .collect();
        if defs.is_empty() {
            continue;
        }
        ui.add_space(4.0);
        ui.label(RichText::new(title).strong().color(CYAN));
        ui.label(RichText::new(note).size(10.5).color(MUTED));
        egui::Grid::new(ui.id().with(("riven_group_grid", group as u8)))
            .num_columns(3)
            .spacing(egui::vec2(8.0, 4.0))
            .show(ui, |ui| {
                for def in defs {
                    if def.key == "elv" {
                        changed |= riven_element_row(ui, class, r);
                    } else if def.key == "facv" {
                        changed |= riven_faction_row(ui, class, r);
                    } else {
                        changed |= riven_stat_row(ui, class, r, def);
                    }
                    ui.end_row();
                }
            });
    }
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

/// Compact live-view list of mod names (or a muted placeholder while no build is available yet).
pub fn live_mods(ui: &mut egui::Ui, mods: &[String]) {
    if mods.is_empty() {
        ui.label(RichText::new("Sin mods todavía…").size(12.0).color(MUTED));
    } else {
        ui.horizontal_wrapped(|ui| {
            for m in mods {
                badge(ui, m, CYAN);
            }
        });
    }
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
        changed |= ui.checkbox(auto_arc, "Auto arcanos").changed();
    }
    if !note.is_empty() {
        ui.label(RichText::new(note).size(11.0).color(MUTED));
    }
    changed
}
