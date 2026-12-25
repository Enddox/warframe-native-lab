use eframe::egui::{self, Color32, RichText, Stroke};
use warframe_core::riven::RivenStats;

use crate::theme::{BORDER, CARD, CYAN, GOLD, MUTED, TEXT};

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

pub fn fmt_time(v: f64) -> String {
    if !v.is_finite() {
        "—".to_owned()
    } else {
        format!("{v:.2} s")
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
    egui::Grid::new("riven_form_grid")
        .num_columns(6)
        .spacing(egui::vec2(10.0, 6.0))
        .show(ui, |ui| {
            ui.label("Daño %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.dmg)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Prob. crítico %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.cc)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Daño crítico %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.cd)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();

            ui.label("Prob. estado %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.sc)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Multishot %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.ms)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Cadencia %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.fr)
                        .range(-100.0..=200.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();

            ui.label("Recarga %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.rl)
                        .range(-100.0..=200.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Cargador %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.mag)
                        .range(-100.0..=200.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Duración estado %");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.status_duration)
                        .range(-100.0..=200.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();

            ui.label("Impacto");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.impact)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Perforación");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.puncture)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Corte");
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.slash)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.end_row();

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
            changed |= ui
                .add(
                    egui::DragValue::new(&mut r.elem_pct)
                        .range(-100.0..=400.0)
                        .speed(1.0),
                )
                .changed();
            ui.label("Facción");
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
            ui.end_row();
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
