//! Native Weapons page: exact web catalog (`web_engine::catalog`) table + weapon detail.
//!
//! Mirrors `warframe-autobuild/src/pages/WeaponsPage.tsx`, `WeaponDetailPage.tsx`,
//! `src/lib/catalog.ts` (`calc`, grouping, `rank`) and `src/lib/format.ts`
//! (`fmt`, `pct`, `clean`, `num`).

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::OnceLock;

use eframe::egui::{self, Color32, RichText, Stroke};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use warframe_core::Slot;
use warframe_core::web_engine::model::ArcaneState;
use warframe_core::web_engine::{WebCatalog, WebWeapon, calc_entry, catalog};

use crate::app::WarframeApp;
use crate::state::Page;
use crate::theme::{ACCENT, BORDER, CARD, CYAN, GOLD, MUTED, TEXT};
use crate::widgets::{badge, card, combo_index, primary_button, secondary_button};

const DASH: &str = "—";
const SELECTED_ROW_BG: Color32 = Color32::from_rgb(74, 34, 38);
const STRIPED_ROW_BG: Color32 = Color32::from_rgb(35, 35, 42);
const PANEL_BG: Color32 = Color32::from_rgb(24, 24, 30);

// ---------------------------------------------------------------------------
// JS-compatible coercion & formatting helpers (web `format.ts`)
// ---------------------------------------------------------------------------

/// JS `parseFloat` semantics: optional leading whitespace/sign, digits, fraction and exponent;
/// trailing garbage is ignored. Returns `None` when no digits or non-finite.
fn js_parse_float(s: &str) -> Option<f64> {
    let t = s.trim_start();
    let bytes = t.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return None;
    }
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let save = i;
        i += 1;
        if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == start {
            i = save;
        }
    }
    t[..i].parse::<f64>().ok().filter(|x| x.is_finite())
}

fn parse_float_value(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        Value::String(s) => {
            if s.is_empty() {
                None
            } else {
                js_parse_float(s)
            }
        }
        _ => None,
    }
}

/// Web `num(v)`: `None` for null/undefined/`""` and for non-finite parses.
fn num(v: Option<&Value>) -> Option<f64> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s.is_empty() => None,
        Some(v) => parse_float_value(v),
    }
}

fn js_number_string(n: &serde_json::Number) -> String {
    if let Some(i) = n.as_i64() {
        i.to_string()
    } else if let Some(u) = n.as_u64() {
        u.to_string()
    } else {
        n.as_f64().map(|f| format!("{f}")).unwrap_or_default()
    }
}

/// Web `clean(v)`: `None` for null/undefined/`""`/`"nil"`, `"∞"` for `"inf"`.
fn clean_str(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if s.is_empty() || s == "nil" {
                None
            } else if s == "inf" {
                Some("∞".to_owned())
            } else {
                Some(s.clone())
            }
        }
        Some(Value::Number(n)) => Some(js_number_string(n)),
        Some(Value::Bool(b)) => Some(b.to_string()),
        Some(_) => None,
    }
}

/// Removes HTML tags (`/<[^>]*>/g`).
fn strip_tags(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('<') {
        out.push_str(&rest[..i]);
        let after = &rest[i + 1..];
        match after.find('>') {
            Some(j) => rest = &after[j + 1..],
            None => {
                out.push('<');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Collapses whitespace (`/\s+/g` -> `' '` + trim).
fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Web `text(v)` content: clean + strip tags + collapse whitespace, `None` when empty.
fn clean_text(v: Option<&Value>) -> Option<String> {
    let c = clean_str(v)?;
    let s = collapse_ws(&strip_tags(&c));
    if s.is_empty() { None } else { Some(s) }
}

/// Web `text(v)` rendering: `"—"` for missing/empty values.
fn text_or_dash(v: Option<&Value>) -> String {
    clean_text(v).unwrap_or_else(|| DASH.to_owned())
}

/// Web `stripTags(v)`: cleaned, tag-free, whitespace-collapsed text (empty string when null).
fn strip_tags_value(v: Option<&Value>) -> String {
    match clean_str(v) {
        Some(c) => collapse_ws(&strip_tags(&c)),
        None => String::new(),
    }
}

/// Web `raw || null` for text columns (no cleaning besides empty -> null).
fn raw_text(v: Option<&Value>) -> Option<String> {
    match v {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => {
            if s.is_empty() {
                None
            } else {
                Some(s.clone())
            }
        }
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => None,
        Some(Value::Bool(false)) => None,
        Some(other) => clean_str(Some(other)).filter(|s| !s.is_empty()),
    }
}

fn group_thousands(digits: &str) -> String {
    let n = digits.chars().count();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (n - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Web `fmt(n, d)`: `en-US` separators, at most `d` decimals (trailing zeros trimmed), `"—"` for
/// null/non-finite. Rounds half away from zero like JS (`toLocaleString`).
fn fmt_dec(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return DASH.to_owned();
    }
    let factor = 10f64.powi(decimals as i32);
    let scaled = v * factor;
    let rounded = if scaled.is_finite() {
        scaled.round() / factor
    } else {
        v
    };
    let rounded = if rounded == 0.0 { 0.0 } else { rounded };
    let neg = rounded < 0.0;
    let abs = rounded.abs();
    let mut s = format!("{abs:.decimals$}");
    if decimals > 0 {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    let (int_part, frac_part) = match s.split_once('.') {
        Some((i, f)) => (i.to_owned(), Some(f.to_owned())),
        None => (s, None),
    };
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&group_thousands(&int_part));
    if let Some(f) = frac_part {
        out.push('.');
        out.push_str(&f);
    }
    out
}

/// Web `pct(n, d)`: `fmt(n * 100, d) + "%"`.
fn fmt_pct_dec(v: f64, decimals: usize) -> String {
    if !v.is_finite() {
        return DASH.to_owned();
    }
    format!("{}%", fmt_dec(v * 100.0, decimals))
}

fn fmt_0(v: f64) -> String {
    fmt_dec(v, 0)
}
fn fmt_1(v: f64) -> String {
    fmt_dec(v, 1)
}
fn fmt_2(v: f64) -> String {
    fmt_dec(v, 2)
}
fn fmt_pct0(v: f64) -> String {
    fmt_pct_dec(v, 0)
}
fn fmt_pct1(v: f64) -> String {
    fmt_pct_dec(v, 1)
}
fn fmt_x2(v: f64) -> String {
    format!("{}×", fmt_dec(v, 2))
}
fn fmt_s2(v: f64) -> String {
    format!("{}s", fmt_dec(v, 2))
}

/// Web `numText(v, d, suffix)`: `num(v)` then `fmt(n, d ?? 0)`; `"—"` when not numeric.
fn num_text(v: Option<&Value>, decimals: usize, suffix: &str) -> String {
    match num(v) {
        Some(n) => format!("{}{}", fmt_dec(n, decimals), suffix),
        None => DASH.to_owned(),
    }
}

/// Numeric field of a `calc_entry` JSON object (`None` for null/missing/non-finite).
fn opt_f64(m: &Value, key: &str) -> Option<f64> {
    m.get(key).and_then(Value::as_f64).filter(|x| x.is_finite())
}

// ---------------------------------------------------------------------------
// Catalog cache (built once from the exact `WebCatalog`)
// ---------------------------------------------------------------------------

struct WeaponRow {
    w: WebWeapon,
    /// `calc_entry(w.main_entry(), slot)`, as in `Weapon.m`.
    m_main: Value,
}

const RANK_KEYS: [&str; 11] = [
    "critEff",
    "expDmg",
    "baseDps",
    "expDps",
    "critBonus",
    "procs",
    "crits",
    "burst",
    "sustained",
    "magDmg",
    "lifetime",
];

#[derive(Default)]
struct SlotCache {
    rows: Vec<WeaponRow>,
    classes: Vec<String>,
    /// Per metric: finite main-attack values of every weapon in the slot, sorted descending.
    ranks: HashMap<&'static str, Vec<f64>>,
}

#[derive(Default)]
struct WeaponCache {
    primary: SlotCache,
    secondary: SlotCache,
    melee: SlotCache,
    robotic: SlotCache,
}

impl WeaponCache {
    fn slot(&self, slot: Slot) -> &SlotCache {
        match slot {
            Slot::Primary => &self.primary,
            Slot::Secondary => &self.secondary,
            Slot::Melee => &self.melee,
            Slot::Robotic => &self.robotic,
        }
    }
}

static WEAPON_CACHE: OnceLock<WeaponCache> = OnceLock::new();

fn cache() -> &'static WeaponCache {
    WEAPON_CACHE.get_or_init(build_cache)
}

fn name_key(s: &str) -> String {
    s.to_lowercase()
}

fn build_slot(cat: &WebCatalog, slot: Slot) -> SlotCache {
    let label = slot.label();
    let mut rows: Vec<WeaponRow> = cat
        .weapon_names(label)
        .into_iter()
        .filter_map(|name| cat.weapon(label, &name))
        .map(|w| {
            let m_main = calc_entry(w.main_entry(), label);
            WeaponRow { w, m_main }
        })
        .collect();
    // Web: `bySlot[slot].sort((a, b) => a.name.localeCompare(b.name, 'en', {sensitivity: 'base'}))`
    rows.sort_by(|a, b| name_key(&a.w.name).cmp(&name_key(&b.w.name)));
    let mut classes: Vec<String> = rows
        .iter()
        .map(|r| r.w.cls.clone())
        .filter(|c| !c.is_empty())
        .collect();
    classes.sort();
    classes.dedup();
    let mut ranks = HashMap::new();
    for key in RANK_KEYS {
        let mut vals: Vec<f64> = rows
            .iter()
            .filter_map(|r| opt_f64(&r.m_main, key))
            .collect();
        vals.sort_by(|a, b| b.total_cmp(a));
        ranks.insert(key, vals);
    }
    SlotCache {
        rows,
        classes,
        ranks,
    }
}

fn build_cache() -> WeaponCache {
    match catalog() {
        Ok(cat) => WeaponCache {
            primary: build_slot(cat, Slot::Primary),
            secondary: build_slot(cat, Slot::Secondary),
            melee: build_slot(cat, Slot::Melee),
            robotic: build_slot(cat, Slot::Robotic),
        },
        Err(_) => WeaponCache::default(),
    }
}

/// Web `catalog.ts::rank` position over descending finite values: ties share position
/// (`pos = 1 + number of values strictly greater`, `of = number of finite values`).
fn rank_pos(sorted_desc: &[f64], value: f64) -> Option<(usize, usize)> {
    if !value.is_finite() {
        return None;
    }
    let mut lo = 0usize;
    let mut hi = sorted_desc.len();
    while lo < hi {
        let mid = (lo + hi) / 2;
        if sorted_desc[mid] > value {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    Some((lo + 1, sorted_desc.len()))
}

fn rank_of(slot_cache: &SlotCache, metric: &str, value: Option<f64>) -> Option<(usize, usize)> {
    let value = value?;
    let arr = slot_cache.ranks.get(metric)?;
    rank_pos(arr, value)
}

fn slot_from_label(label: &str) -> Slot {
    match label {
        "Secondary" => Slot::Secondary,
        "Melee" => Slot::Melee,
        "Robotic" => Slot::Robotic,
        _ => Slot::Primary,
    }
}

// ---------------------------------------------------------------------------
// Page state & actions
// ---------------------------------------------------------------------------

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
    pub advanced_stats: bool,
    /// Selected attack mode in the detail panel (validated against `entries.len()`).
    pub attack_index: usize,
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
            advanced_stats: false,
            attack_index: 0,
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
    UseInBuild(WebWeapon, usize),
    CompareRiven(WebWeapon, usize),
}

// ---------------------------------------------------------------------------
// Table columns (web `COLS` in WeaponsPage.tsx)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy)]
struct Column {
    id: &'static str,
    label: &'static str,
    adv: bool,
    ranged: bool,
    tip: &'static str,
    fmt: fn(f64) -> String,
}

const fn text_col(id: &'static str, label: &'static str, tip: &'static str) -> Column {
    Column {
        id,
        label,
        adv: false,
        ranged: false,
        tip,
        fmt: fmt_0,
    }
}

const fn num_col(
    id: &'static str,
    label: &'static str,
    fmt: fn(f64) -> String,
    tip: &'static str,
    adv: bool,
    ranged: bool,
) -> Column {
    Column {
        id,
        label,
        adv,
        ranged,
        tip,
        fmt,
    }
}

const COLS: &[Column] = &[
    text_col(
        "name",
        "Nombre",
        "Nombre del arma. Selecciónala para ver su detalle.",
    ),
    text_col(
        "class",
        "Clase",
        "Clase del arma, como Rifle, Escopeta o Espada.",
    ),
    Column {
        ranged: true,
        ..text_col(
            "trigger",
            "Trigger",
            "Cómo dispara el arma: Auto, Semi, Ráfaga, Carga, Sostenido…",
        )
    },
    num_col(
        "damage",
        "Daño",
        fmt_1,
        "Daño base total del ataque principal, antes de críticos.",
        false,
        false,
    ),
    num_col(
        "crit",
        "Crítico",
        fmt_pct1,
        "Probabilidad de crítico.",
        false,
        false,
    ),
    num_col(
        "critmult",
        "Mult. crítico",
        fmt_x2,
        "Multiplicador crítico.",
        false,
        false,
    ),
    num_col(
        "status",
        "Estado",
        fmt_pct1,
        "Probabilidad de estado.",
        false,
        false,
    ),
    num_col(
        "rate",
        "Cadencia",
        fmt_2,
        "Disparos por segundo (velocidad de ataque en melee).",
        false,
        false,
    ),
    num_col(
        "reload",
        "Recarga",
        fmt_s2,
        "Tiempo de recarga en segundos.",
        false,
        true,
    ),
    num_col(
        "mastery",
        "MR",
        fmt_0,
        "Rango de Maestría requerido.",
        false,
        false,
    ),
    num_col(
        "critEff",
        "Eficacia crítica",
        fmt_pct0,
        "1 + prob. crítica × (mult. crítico − 1): multiplicador medio de daño por críticos.",
        true,
        false,
    ),
    num_col(
        "expDmg",
        "Daño esperado",
        fmt_0,
        "Daño medio por disparo incluyendo multishot y críticos.",
        true,
        false,
    ),
    num_col(
        "baseDps",
        "DPS base",
        fmt_0,
        "Daño por segundo ignorando críticos.",
        true,
        false,
    ),
    num_col(
        "expDps",
        "DPS esperado",
        fmt_0,
        "Daño medio por segundo incluyendo críticos.",
        true,
        false,
    ),
    num_col(
        "critBonus",
        "Bono DPS crítico",
        fmt_0,
        "Daño extra por segundo aportado por los críticos.",
        true,
        false,
    ),
    num_col(
        "procs",
        "Procs/s",
        fmt_2,
        "Procs de estado medios por segundo.",
        true,
        false,
    ),
    num_col(
        "crits",
        "Críticos/s",
        fmt_2,
        "Golpes críticos medios por segundo.",
        true,
        false,
    ),
    num_col(
        "burst",
        "DPS ráfaga",
        fmt_0,
        "Daño por segundo mientras se dispara, sin recargas.",
        true,
        true,
    ),
    num_col(
        "sustained",
        "DPS sostenido",
        fmt_0,
        "Daño por segundo incluyendo el tiempo de recarga.",
        true,
        true,
    ),
    num_col(
        "magDmg",
        "Daño del cargador",
        fmt_0,
        "Daño esperado de un cargador completo.",
        true,
        true,
    ),
    num_col(
        "lifetime",
        "Daño de por vida",
        fmt_0,
        "Daño esperado con toda la munición.",
        true,
        true,
    ),
];

/// Visible columns in `COLS` order: advanced columns only with "Estadísticas avanzadas",
/// ranged-only columns hidden for melee.
fn visible_columns(slot: Slot, advanced: bool) -> Vec<&'static Column> {
    let melee = slot == Slot::Melee;
    COLS.iter()
        .filter(|c| (!c.adv || advanced) && (!c.ranged || !melee))
        .collect()
}

fn column_label(col: &Column, slot: Slot) -> &'static str {
    if col.id == "rate" && slot == Slot::Melee {
        "Velocidad de ataque"
    } else {
        col.label
    }
}

/// Keeps `sort_by`/`sort_desc` valid for the visible columns; otherwise `name` ascending.
fn resolve_sort(slot: Slot, sort_by: &str, sort_desc: bool, advanced: bool) -> (String, bool) {
    if visible_columns(slot, advanced)
        .iter()
        .any(|c| c.id == sort_by)
    {
        (sort_by.to_owned(), sort_desc)
    } else {
        ("name".to_owned(), false)
    }
}

#[derive(Debug, Clone, PartialEq)]
enum CellValue {
    Null,
    Text(String),
    Num(f64),
}

fn value_for(row: &WeaponRow, col: &Column) -> CellValue {
    let main = row.w.main_entry();
    match col.id {
        "name" => CellValue::Text(row.w.name.clone()),
        "class" => {
            if row.w.cls.is_empty() {
                CellValue::Null
            } else {
                CellValue::Text(row.w.cls.clone())
            }
        }
        "trigger" => match raw_text(main.get("Trigger")) {
            Some(s) => CellValue::Text(s),
            None => CellValue::Null,
        },
        // Web: `w.main.Mastery === undefined ? null : parseFloat(w.main.Mastery) || 0`
        "mastery" => match main.get("Mastery") {
            None => CellValue::Null,
            Some(v) => CellValue::Num(parse_float_value(v).unwrap_or(0.0)),
        },
        // Column ids map to `AttackCalc` keys (web `COLS[].val`): damage -> total, crit -> cc,
        // critmult -> cm, status -> sc; the remaining numeric ids match their calc keys.
        key => {
            let metric = match key {
                "damage" => "total",
                "crit" => "cc",
                "critmult" => "cm",
                "status" => "sc",
                other => other,
            };
            match opt_f64(&row.m_main, metric) {
                Some(n) => CellValue::Num(n),
                None => CellValue::Null,
            }
        }
    }
}

fn format_value(col: &Column, v: &CellValue) -> String {
    match v {
        CellValue::Null => DASH.to_owned(),
        CellValue::Text(s) => s.clone(),
        CellValue::Num(n) => (col.fmt)(*n),
    }
}

/// Web `compare` in WeaponsPage.tsx: nulls always last (in both directions), numbers by
/// difference, text case-insensitively.
fn compare_values(a: &CellValue, b: &CellValue, desc: bool) -> Ordering {
    let ord = match (a, b) {
        (CellValue::Null, CellValue::Null) => return Ordering::Equal,
        (CellValue::Null, _) => return Ordering::Greater,
        (_, CellValue::Null) => return Ordering::Less,
        (CellValue::Num(x), CellValue::Num(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (CellValue::Text(x), CellValue::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        (CellValue::Num(x), CellValue::Text(y)) => fmt_dec(*x, 6).cmp(&y.to_lowercase()),
        (CellValue::Text(x), CellValue::Num(y)) => x.to_lowercase().cmp(&fmt_dec(*y, 6)),
    };
    if desc { ord.reverse() } else { ord }
}

fn compare_rows(a: &WeaponRow, b: &WeaponRow, col: &Column, desc: bool) -> Ordering {
    compare_values(&value_for(a, col), &value_for(b, col), desc)
}

#[cfg(test)]
fn sort_cell_values(vals: &[CellValue], desc: bool) -> Vec<CellValue> {
    let mut v = vals.to_vec();
    v.sort_by(|a, b| compare_values(a, b, desc));
    v
}

// ---------------------------------------------------------------------------
// Detail panel data (web `WeaponDetailPage.tsx`)
// ---------------------------------------------------------------------------

const fn hex_rgb(hex: u32) -> Color32 {
    Color32::from_rgb(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

/// Web `TYPE_COLORS` order and colors.
const TYPE_COLORS: [(&str, Color32); 18] = [
    ("Impact", hex_rgb(0x8c93a8)),
    ("Puncture", hex_rgb(0xa7adc0)),
    ("Slash", hex_rgb(0xc7ccdb)),
    ("Heat", hex_rgb(0xff8a4c)),
    ("Cold", hex_rgb(0x6ad4ff)),
    ("Electricity", hex_rgb(0xb78cff)),
    ("Toxin", hex_rgb(0x6fdc7d)),
    ("Blast", hex_rgb(0xffb84d)),
    ("Radiation", hex_rgb(0xffe46b)),
    ("Gas", hex_rgb(0x7fe0b0)),
    ("Magnetic", hex_rgb(0x6a8cff)),
    ("Viral", hex_rgb(0xe6e6e6)),
    ("Corrosive", hex_rgb(0xb5d85a)),
    ("Void", hex_rgb(0xd36bff)),
    ("Tau", hex_rgb(0xf0c36d)),
    ("Bind", hex_rgb(0xff9d6c)),
    ("Marrow", hex_rgb(0x9ad9ff)),
    ("Rend", hex_rgb(0xff7e93)),
];

struct PerfRow {
    label: &'static str,
    key: &'static str,
    fmt: fn(f64) -> String,
    ranged_only: bool,
}

/// Web `PERF` rows (same metrics and formats as the advanced columns).
const PERF: &[PerfRow] = &[
    PerfRow {
        label: "Eficacia crítica",
        key: "critEff",
        fmt: fmt_pct0,
        ranged_only: false,
    },
    PerfRow {
        label: "Daño esperado por disparo",
        key: "expDmg",
        fmt: fmt_0,
        ranged_only: false,
    },
    PerfRow {
        label: "DPS base (sin críticos)",
        key: "baseDps",
        fmt: fmt_0,
        ranged_only: false,
    },
    PerfRow {
        label: "DPS esperado",
        key: "expDps",
        fmt: fmt_0,
        ranged_only: false,
    },
    PerfRow {
        label: "Bono DPS crítico",
        key: "critBonus",
        fmt: fmt_0,
        ranged_only: false,
    },
    PerfRow {
        label: "Procs de estado por segundo",
        key: "procs",
        fmt: fmt_2,
        ranged_only: false,
    },
    PerfRow {
        label: "Golpes críticos por segundo",
        key: "crits",
        fmt: fmt_2,
        ranged_only: false,
    },
    PerfRow {
        label: "DPS ráfaga",
        key: "burst",
        fmt: fmt_0,
        ranged_only: true,
    },
    PerfRow {
        label: "DPS sostenido",
        key: "sustained",
        fmt: fmt_0,
        ranged_only: true,
    },
    PerfRow {
        label: "Daño del cargador",
        key: "magDmg",
        fmt: fmt_0,
        ranged_only: true,
    },
    PerfRow {
        label: "Daño de por vida",
        key: "lifetime",
        fmt: fmt_0,
        ranged_only: true,
    },
];

/// Rank bar width in percent: `max(3, (1 - (pos - 1) / of) * 100)`.
fn rank_bar_pct(pos: usize, of: usize) -> f64 {
    if of == 0 {
        return 3.0;
    }
    let raw = (1.0 - (pos as f64 - 1.0) / of as f64) * 100.0;
    raw.max(3.0).min(100.0)
}

fn attack_label(entry: &Value) -> String {
    raw_text(entry.get("AttackName")).unwrap_or_else(|| "Normal Attack".to_owned())
}

// ---------------------------------------------------------------------------
// UI
// ---------------------------------------------------------------------------

fn right_label(ui: &mut egui::Ui, width: f32, text: RichText) -> egui::Response {
    ui.allocate_ui_with_layout(
        egui::vec2(width, 18.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| ui.label(text),
    )
    .inner
}

/// Detail row: label on the left, bold value on the right (web `.row`).
fn info_row(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(13.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(value).size(13.0).strong().color(TEXT));
        });
    });
}

/// Card used inside the detail panel (web `.panel`, title in gold small caps).
fn detail_panel(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::NONE
        .fill(PANEL_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(5.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(
                RichText::new(title.to_uppercase())
                    .size(11.5)
                    .strong()
                    .color(GOLD),
            );
            let (rect, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 0.0, GOLD.linear_multiply(0.35));
            ui.add_space(5.0);
            add(ui);
        });
}

fn damage_crit_card(ui: &mut egui::Ui, e: &Value, m: &Value, melee: bool) {
    info_row(ui, "Daño total", &num_text(e.get("TotalDamage"), 1, ""));
    let cc = opt_f64(m, "cc").unwrap_or(0.0);
    let cc_text = if cc != 0.0 {
        fmt_pct_dec(cc, 1)
    } else {
        "0%".to_owned()
    };
    info_row(ui, "Probabilidad crítica", &cc_text);
    info_row(
        ui,
        "Multiplicador crítico",
        &format!("{}×", fmt_dec(opt_f64(m, "cm").unwrap_or(1.0), 2)),
    );
    info_row(
        ui,
        "Probabilidad de estado",
        &fmt_pct_dec(opt_f64(m, "sc").unwrap_or(0.0), 1),
    );
    if !melee {
        info_row(
            ui,
            "Multishot",
            &fmt_dec(opt_f64(m, "ms").unwrap_or(1.0), 2),
        );
    }
    info_row(
        ui,
        if melee {
            "Daño medio por golpe"
        } else {
            "Daño medio por disparo"
        },
        &fmt_dec(opt_f64(m, "expDmg").unwrap_or(0.0), 1),
    );
}

fn damage_types_card(ui: &mut egui::Ui, e: &Value) {
    let total: f64 = TYPE_COLORS
        .iter()
        .map(|(k, _)| num(e.get(*k)).unwrap_or(0.0))
        .sum();
    let types: Vec<(&'static str, Color32, f64)> = TYPE_COLORS
        .iter()
        .map(|(k, c)| (*k, *c, num(e.get(*k)).unwrap_or(0.0)))
        .filter(|(_, _, v)| *v > 0.0)
        .collect();
    if types.is_empty() {
        ui.add_space(4.0);
        ui.label(
            RichText::new("No hay desglose de daño para este ataque.")
                .size(13.0)
                .color(MUTED),
        );
        return;
    }
    let bar_w = (ui.available_width() - 170.0).clamp(80.0, 320.0);
    for (k, color, v) in types {
        ui.horizontal(|ui| {
            ui.add_sized(
                [86.0, 18.0],
                egui::Label::new(RichText::new(k).size(13.0).color(TEXT)),
            );
            let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 10.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(rect, 2.0, Color32::from_rgb(26, 26, 31));
            if total > 0.0 {
                let frac = (v / total).clamp(0.0, 1.0) as f32;
                let mut fill = rect;
                fill.set_width((rect.width() * frac).max(2.0).min(rect.width()));
                ui.painter().rect_filled(fill, 2.0, color);
            }
            right_label(ui, 54.0, RichText::new(fmt_dec(v, 1)).strong().color(TEXT));
        });
    }
}

fn fire_ammo_card(ui: &mut egui::Ui, e: &Value, m: &Value) {
    info_row(ui, "Trigger", &text_or_dash(e.get("Trigger")));
    info_row(ui, "Cadencia base", &num_text(e.get("FireRate"), 2, ""));
    info_row(
        ui,
        "Cadencia efectiva",
        &fmt_dec(opt_f64(m, "rate").unwrap_or(0.0), 2),
    );
    let mag_text = match opt_f64(m, "mag") {
        Some(v) if v != 0.0 => fmt_dec(v, 0),
        _ => DASH.to_owned(),
    };
    info_row(ui, "Cargador", &mag_text);
    let reload_text = match opt_f64(m, "reload") {
        Some(v) => format!("{} s", fmt_dec(v, 2)),
        None => DASH.to_owned(),
    };
    info_row(ui, "Recarga", &reload_text);
    info_row(ui, "Munición máxima", &num_text(e.get("AmmoMax"), 0, ""));
    info_row(
        ui,
        "Munición por disparo",
        &num_text(e.get("AmmoCost"), 2, ""),
    );
    info_row(ui, "Tipo de disparo", &text_or_dash(e.get("ShotType")));
    info_row(
        ui,
        "Velocidad de proyectil",
        &num_text(e.get("ShotSpeed"), 1, ""),
    );
    info_row(ui, "Precisión", &num_text(e.get("Accuracy"), 1, ""));
}

fn melee_card(ui: &mut egui::Ui, e: &Value, m: &Value) {
    info_row(
        ui,
        "Velocidad de ataque",
        &fmt_dec(opt_f64(m, "rate").unwrap_or(0.0), 2),
    );
    info_row(ui, "Alcance", &num_text(e.get("MeleeRange"), 2, " m"));
    info_row(
        ui,
        "Radio de barrido",
        &num_text(e.get("SweepRadius"), 2, " m"),
    );
    info_row(
        ui,
        "Duración de combo",
        &num_text(e.get("ComboDur"), 1, " s"),
    );
    // Forced procs may be a long wiki-markup list once tags are stripped: wrap below the label.
    let forced = strip_tags_value(e.get("ForcedProcs"));
    if forced.is_empty() {
        info_row(ui, "Procs forzados", DASH);
    } else {
        ui.add_space(2.0);
        ui.label(RichText::new("Procs forzados").size(13.0).color(MUTED));
        ui.add(egui::Label::new(RichText::new(&forced).size(12.5).color(TEXT)).wrap());
    }
}

fn perf_card(ui: &mut egui::Ui, m: &Value, slot: Slot, ranks: &SlotCache, melee: bool) {
    let slot_lower = slot.label().to_lowercase();
    egui::Grid::new("weapon_perf_grid")
        .num_columns(4)
        .spacing(egui::vec2(14.0, 6.0))
        .show(ui, |ui| {
            for row in PERF.iter().filter(|p| !p.ranged_only || !melee) {
                let v = opt_f64(m, row.key);
                let r = rank_of(ranks, row.key, v);
                ui.label(RichText::new(row.label).size(13.0).color(MUTED));
                let val_text = match v {
                    Some(x) => (row.fmt)(x),
                    None => DASH.to_owned(),
                };
                ui.label(RichText::new(val_text).size(13.0).strong().color(TEXT));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(96.0, 8.0), egui::Sense::hover());
                if let Some((pos, of)) = r {
                    ui.painter()
                        .rect_filled(rect, 2.0, Color32::from_rgb(27, 27, 32));
                    let pct = rank_bar_pct(pos, of) / 100.0;
                    let mut fill = rect;
                    fill.set_width((rect.width() * pct as f32).max(3.0).min(rect.width()));
                    ui.painter().rect_filled(fill, 2.0, GOLD);
                }
                match r {
                    Some((pos, of)) => {
                        ui.label(
                            RichText::new(format!("#{pos} / {of}"))
                                .size(12.0)
                                .strong()
                                .color(GOLD),
                        )
                        .on_hover_text(format!("Ranking entre {of} armas {slot_lower}"));
                    }
                    None => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}

/// Riven availability text (web: `/exalted/i.test(w.cls) ? 'Not available' : fixed range`).
fn riven_label(cls: &str) -> &'static str {
    if cls.to_lowercase().contains("exalted") {
        "No disponible"
    } else {
        "Rango fijo (como la antigua disposición 1.2)"
    }
}

fn general_info_card(ui: &mut egui::Ui, w: &WebWeapon, e: &Value, melee: bool) {
    info_row(ui, "Slot", &w.slot);
    info_row(ui, "Clase", &text_or_dash(e.get("Class")));
    info_row(ui, "Familia", &text_or_dash(e.get("Family")));
    info_row(ui, "Riven", riven_label(&w.cls));
    info_row(ui, "Maestría", &num_text(e.get("Mastery"), 0, ""));
    if !melee {
        let silent = e.get("IsSilent").and_then(Value::as_str) == Some("true");
        info_row(ui, "Silenciosa", if silent { "Sí" } else { "No" });
    }
    let intro = {
        let base = text_or_dash(e.get("Introduced"));
        match clean_str(e.get("IntroducedDate")) {
            Some(_) => {
                let raw = match e.get("IntroducedDate") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => clean_str(Some(other)).unwrap_or_default(),
                    None => String::new(),
                };
                format!("{base} ({raw})")
            }
            None => base,
        }
    };
    info_row(ui, "Introducida", &intro);

    // Long internal name: monospace, wrapped on its own lines.
    ui.add_space(2.0);
    ui.label(RichText::new("Nombre interno").size(13.0).color(MUTED));
    ui.add(
        egui::Label::new(
            RichText::new(text_or_dash(e.get("InternalName")))
                .monospace()
                .size(12.0)
                .color(TEXT),
        )
        .wrap(),
    );
    ui.add_space(2.0);

    ui.horizontal(|ui| {
        ui.label(RichText::new("Wiki").size(13.0).color(MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if w.wiki.is_empty() {
                ui.label(RichText::new(DASH).color(MUTED));
            } else {
                ui.hyperlink_to(format!("{} en WARFRAME Wiki", w.name), w.wiki.as_str())
                    .on_hover_text(w.wiki.as_str());
            }
        });
    });
}

fn show_detail(
    ui: &mut egui::Ui,
    row: &WeaponRow,
    slot: Slot,
    ranks: &SlotCache,
    attack_index: &mut usize,
    action: &mut Action,
) {
    let w = &row.w;
    let melee = slot == Slot::Melee;
    let len = w.entries.len();
    if len == 0 {
        return;
    }
    let mut idx = *attack_index;
    if idx >= len {
        idx = w.main_idx.min(len - 1);
    }
    let mut attack_changed_to = idx;

    card(ui, |ui| {
        // Header: name + badges.
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&w.name).size(20.0).strong().color(TEXT));
            badge(ui, w.slot.as_str(), CYAN);
            let cls_label = if w.cls.is_empty() {
                "Sin clase"
            } else {
                w.cls.as_str()
            };
            badge(ui, cls_label, GOLD);
            if w.incarnon {
                badge(ui, "Incarnon", GOLD);
            }
        });

        // Attack mode picker (only when the weapon has more than one entry).
        if len > 1 {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Modo de ataque").color(MUTED));
                let options: Vec<String> = w.entries.iter().map(attack_label).collect();
                let mut pick = idx;
                if combo_index(ui, "weapon_attack_mode", &mut pick, &options) {
                    idx = pick;
                    attack_changed_to = pick;
                }
                ui.label(
                    RichText::new(format!("{len} modos"))
                        .size(12.0)
                        .color(MUTED),
                );
            });
        }

        // Selected attack entry and its calculation (never the main attack by default).
        let e = w.entry(idx);
        let m = calc_entry(e, &w.slot);
        let mr = num_text(e.get("Mastery"), 0, "");

        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("Maestría {mr}")).color(MUTED));
            if !w.wiki.is_empty() {
                ui.label(RichText::new("·").color(MUTED));
                ui.hyperlink_to("Abrir wiki", w.wiki.as_str())
                    .on_hover_text(format!("{} en WARFRAME Wiki", w.name));
            }
            ui.separator();
            if primary_button(ui, "Build mods").clicked() {
                *action = Action::UseInBuild(w.clone(), idx);
            }
            if secondary_button(ui, "Comparar Rivens").clicked() {
                *action = Action::CompareRiven(w.clone(), idx);
            }
            if !w.wiki.is_empty()
                && secondary_button(ui, "Wiki")
                    .on_hover_text(format!("{} en WARFRAME Wiki", w.name))
                    .clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(w.wiki.as_str()));
            }
        });

        ui.add_space(8.0);
        let two_cols = ui.available_width() >= 760.0;
        if two_cols {
            ui.columns(2, |cols| {
                detail_panel(&mut cols[0], "Daño y crítico", |ui| {
                    damage_crit_card(ui, e, &m, melee)
                });
                detail_panel(&mut cols[1], "Tipos de daño", |ui| {
                    damage_types_card(ui, e)
                });
            });
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                if melee {
                    detail_panel(&mut cols[0], "Melee", |ui| melee_card(ui, e, &m));
                } else {
                    detail_panel(&mut cols[0], "Disparo y munición", |ui| {
                        fire_ammo_card(ui, e, &m)
                    });
                }
                detail_panel(&mut cols[1], "Información general", |ui| {
                    general_info_card(ui, w, e, melee)
                });
            });
            ui.add_space(8.0);
            detail_panel(ui, "Rendimiento y ranking", |ui| {
                perf_card(ui, &m, slot, ranks, melee)
            });
        } else {
            detail_panel(ui, "Daño y crítico", |ui| {
                damage_crit_card(ui, e, &m, melee)
            });
            ui.add_space(8.0);
            detail_panel(ui, "Tipos de daño", |ui| damage_types_card(ui, e));
            ui.add_space(8.0);
            if melee {
                detail_panel(ui, "Melee", |ui| melee_card(ui, e, &m));
            } else {
                detail_panel(ui, "Disparo y munición", |ui| fire_ammo_card(ui, e, &m));
            }
            ui.add_space(8.0);
            detail_panel(ui, "Rendimiento y ranking", |ui| {
                perf_card(ui, &m, slot, ranks, melee)
            });
            ui.add_space(8.0);
            detail_panel(ui, "Información general", |ui| {
                general_info_card(ui, w, e, melee)
            });
        }

        ui.add_space(8.0);
        let slot_lower = slot.label().to_lowercase();
        egui::CollapsingHeader::new(
            RichText::new("¿Cómo se calculan estos números?")
                .strong()
                .color(GOLD),
        )
        .id_salt("weapon_how_calc")
        .show(ui, |ui| {
            let bullets = [
                "Eficacia crítica = 1 + probabilidad crítica × (multiplicador crítico − 1)."
                    .to_owned(),
                "El daño esperado usa el valor medio por disparo de la wiki, que ya incluye multishot y críticos."
                    .to_owned(),
                "DPS esperado = daño esperado × cadencia; el DPS base quita el bono de críticos."
                    .to_owned(),
                "El DPS sostenido añade el tiempo de recarga entre cargadores; el DPS ráfaga lo ignora."
                    .to_owned(),
                format!(
                    "Los rankings comparan este ataque con el ataque principal de todas las armas del slot {slot_lower}. Los empates comparten posición."
                ),
            ];
            for b in bullets {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("• {b}"))
                            .size(12.5)
                            .color(MUTED),
                    )
                    .wrap(),
                );
                ui.add_space(2.0);
            }
        });
    });

    *attack_index = attack_changed_to;
}

fn apply_action(app: &mut WarframeApp, action: Action) {
    match action {
        Action::None => {}
        Action::UseInBuild(w, idx) => {
            let slot = slot_from_label(&w.slot);
            let idx = idx.min(w.entries.len().saturating_sub(1));
            let form = &mut app.build.form;
            let weapon_changed = form.weapon_slot != slot || form.weapon_name != w.name;
            form.weapon_slot = slot;
            form.weapon_name = w.name.clone();
            form.attack_index = idx;
            if weapon_changed {
                form.arcane_name.clear();
                form.exilus_name.clear();
                form.progenitor.clear();
                form.incarnon = [-1, -1, -1];
                form.forced_names.clear();
            }
            form.arc_state = ArcaneState::default();
            app.build.result = None;
            app.build.error = None;
            app.page = Page::Build;
        }
        Action::CompareRiven(w, idx) => {
            let slot = slot_from_label(&w.slot);
            let idx = idx.min(w.entries.len().saturating_sub(1));
            let form = &mut app.riven.form;
            form.weapon_slot = slot;
            form.weapon_name = w.name.clone();
            form.attack_index = idx;
            form.arcane_name.clear();
            form.progenitor.clear();
            form.incarnon = [-1, -1, -1];
            form.arc_state = ArcaneState::default();
            app.riven.result = None;
            app.riven.error = None;
            app.page = Page::Riven;
        }
    }
}

pub fn show(app: &mut WarframeApp, ui: &mut egui::Ui) {
    let cache = cache();
    let mut st = app.weapons.clone();
    let mut action = Action::None;

    egui::ScrollArea::vertical()
        .id_salt("weapons_page_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.heading(RichText::new("Catálogo de armas").size(24.0).color(TEXT));
                ui.label(
                    RichText::new(
                        "Todas las armas de un vistazo. Pulsa una columna para ordenar o selecciona un arma para ver su desglose completo.",
                    )
                    .color(MUTED),
                );
            });
            ui.add_space(6.0);

            // ---------------- Toolbar ----------------
            card(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Slot").color(MUTED));
                    for s in Slot::all() {
                        let count = cache.slot(s).rows.len();
                        let selected = st.slot == s;
                        let text = RichText::new(format!("{}  {}", s.label(), count))
                            .strong()
                            .color(if selected {
                                Color32::from_rgb(24, 14, 14)
                            } else {
                                TEXT
                            });
                        let button = egui::Button::new(text);
                        let button = if selected {
                            button.fill(ACCENT).stroke(Stroke::new(1.0, GOLD))
                        } else {
                            button
                        };
                        if ui.add(button).clicked() && !selected {
                            st.slot = s;
                            st.class_filter.clear();
                            st.selected = None;
                            st.attack_index = 0;
                        }
                    }
                });
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Buscar").color(MUTED));
                    ui.add(
                        egui::TextEdit::singleline(&mut st.query)
                            .id_salt("weapons_query")
                            .hint_text("Buscar por nombre…")
                            .desired_width(240.0),
                    );
                    if !st.query.is_empty()
                        && ui
                            .small_button("×")
                            .on_hover_text("Limpiar búsqueda")
                            .clicked()
                    {
                        st.query.clear();
                    }
                    ui.separator();
                    ui.label(RichText::new("Clase").color(MUTED));
                    let classes = &cache.slot(st.slot).classes;
                    let all_label = "Todas las clases";
                    let mut class_sel = if st.class_filter.is_empty() {
                        all_label.to_owned()
                    } else {
                        st.class_filter.clone()
                    };
                    let mut class_changed = false;
                    egui::ComboBox::from_id_salt("weapons_class_combo")
                        .width(190.0)
                        .selected_text(class_sel.clone())
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_value(
                                    &mut class_sel,
                                    all_label.to_owned(),
                                    all_label,
                                )
                                .changed()
                            {
                                class_changed = true;
                            }
                            for c in classes {
                                if ui
                                    .selectable_value(&mut class_sel, c.clone(), c)
                                    .changed()
                                {
                                    class_changed = true;
                                }
                            }
                        });
                    if class_changed {
                        st.class_filter = if class_sel == all_label {
                            String::new()
                        } else {
                            class_sel
                        };
                    }
                    ui.checkbox(&mut st.incarnon_only, "Solo Incarnon");
                    ui.checkbox(&mut st.advanced_stats, "Estadísticas avanzadas");
                });
            });
            ui.add_space(6.0);

            // ---------------- Filters, sort validation & rows ----------------
            let slot_cache = cache.slot(st.slot);
            let cols = visible_columns(st.slot, st.advanced_stats);
            let (sort_by, sort_desc) =
                resolve_sort(st.slot, &st.sort_by, st.sort_desc, st.advanced_stats);
            st.sort_by = sort_by;
            st.sort_desc = sort_desc;
            let sort_col = cols
                .iter()
                .find(|c| c.id == st.sort_by)
                .copied()
                .unwrap_or(cols[0]);

            if !st.class_filter.is_empty()
                && !slot_cache.classes.iter().any(|c| *c == st.class_filter)
            {
                st.class_filter.clear();
            }
            // Drop a selected weapon that is no longer in the exact catalog.
            if let Some((sel_slot, sel_name)) = &st.selected {
                if !cache
                    .slot(*sel_slot)
                    .rows
                    .iter()
                    .any(|r| r.w.name == *sel_name)
                {
                    st.selected = None;
                    st.attack_index = 0;
                }
            }

            let q = st.query.trim().to_lowercase();
            let mut rows: Vec<&WeaponRow> = slot_cache
                .rows
                .iter()
                .filter(|r| {
                    (!st.incarnon_only || r.w.incarnon)
                        && (st.class_filter.is_empty() || r.w.cls == st.class_filter)
                        && (q.is_empty() || r.w.name.to_lowercase().contains(&q))
                })
                .collect();
            rows.sort_by(|a, b| compare_rows(a, b, sort_col, st.sort_desc));

            let slot_adj = match st.slot {
                Slot::Primary => "primarias",
                Slot::Secondary => "secundarias",
                Slot::Melee => "melee",
                Slot::Robotic => "robóticas",
            };
            let suffix = if st.incarnon_only {
                " (solo Incarnon)"
            } else {
                ""
            };
            ui.label(
                RichText::new(format!(
                    "Mostrando {} de {} armas {}{}.",
                    rows.len(),
                    slot_cache.rows.len(),
                    slot_adj,
                    suffix
                ))
                .size(12.5)
                .color(MUTED),
            );
            ui.add_space(4.0);

            // ---------------- Table ----------------
            if rows.is_empty() {
                card(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("No hay armas que coincidan con los filtros")
                                .size(17.0)
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new("Prueba con otro nombre o restablece los filtros.")
                                .color(MUTED),
                        );
                        ui.add_space(6.0);
                        if primary_button(ui, "Restablecer filtros").clicked() {
                            st.query.clear();
                            st.class_filter.clear();
                            st.incarnon_only = false;
                        }
                        ui.add_space(6.0);
                    });
                });
            } else {
                let sel_in_table = st.selected.as_ref().and_then(|(s, n)| {
                    if *s == st.slot {
                        rows.iter().position(|r| r.w.name == *n)
                    } else {
                        None
                    }
                });
                // Size the table to a whole number of rows (header + N rows) so the viewport
                // does not cut a row in half at the default window sizes.
                let view_h = (ui.ctx().content_rect().height() * 0.36).clamp(180.0, 340.0);
                let row_h = 31.5_f32;
                let rows_fit = ((view_h / row_h).floor() as usize).max(4);
                let table_h = 12.5 + row_h * (rows_fit + 1) as f32;
                // A different filter/column set gets a fresh scroll state (top-left), like the
                // browser clamping `scrollLeft` when the table shrinks.
                let table_salt = (
                    "weapons_table_scroll",
                    st.slot,
                    q.clone(),
                    st.class_filter.clone(),
                    st.incarnon_only,
                    st.advanced_stats,
                );
                egui::Frame::NONE
                    .fill(CARD)
                    .stroke(Stroke::new(1.0, BORDER))
                    .corner_radius(6.0)
                    .inner_margin(6.0)
                    .show(ui, |ui| {
                        egui::ScrollArea::both()
                            .id_salt(table_salt)
                            .auto_shrink([false, false])
                            .max_height(table_h)
                            .show(ui, |ui| {
                                let sel_row = sel_in_table.map(|i| i + 1);
                                egui::Grid::new("weapons_grid")
                                    .striped(true)
                                    .with_row_color(move |row, _style| {
                                        if sel_row == Some(row) {
                                            Some(SELECTED_ROW_BG)
                                        } else if row % 2 == 1 {
                                            Some(STRIPED_ROW_BG)
                                        } else {
                                            None
                                        }
                                    })
                                    .min_row_height(24.0)
                                    .spacing(egui::vec2(12.0, 6.0))
                                    .show(ui, |ui| {
                                        // Sortable headers + non-sortable actions column. The
                                        // active sort column shows a painted triangle (▲/▼) that
                                        // does not depend on font glyph coverage.
                                        let sort_desc_now = st.sort_desc;
                                        for col in &cols {
                                            let active = col.id == st.sort_by;
                                            let label = column_label(col, st.slot);
                                            let clicked = ui
                                                .horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let btn = egui::Button::new(
                                                        RichText::new(label).strong().color(
                                                            if active { GOLD } else { TEXT },
                                                        ),
                                                    )
                                                    .frame(false);
                                                    let clicked =
                                                        ui.add(btn).on_hover_text(col.tip).clicked();
                                                    let (rect, _) = ui.allocate_exact_size(
                                                        egui::vec2(9.0, 14.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    if active {
                                                        let c = rect.center();
                                                        let pts = if sort_desc_now {
                                                            vec![
                                                                egui::pos2(c.x - 4.0, c.y - 2.5),
                                                                egui::pos2(c.x + 4.0, c.y - 2.5),
                                                                egui::pos2(c.x, c.y + 3.0),
                                                            ]
                                                        } else {
                                                            vec![
                                                                egui::pos2(c.x - 4.0, c.y + 2.5),
                                                                egui::pos2(c.x + 4.0, c.y + 2.5),
                                                                egui::pos2(c.x, c.y - 3.0),
                                                            ]
                                                        };
                                                        ui.painter().add(
                                                            egui::Shape::convex_polygon(
                                                                pts,
                                                                GOLD,
                                                                Stroke::NONE,
                                                            ),
                                                        );
                                                    }
                                                    clicked
                                                })
                                                .inner;
                                            if clicked {
                                                if st.sort_by == col.id {
                                                    st.sort_desc = !st.sort_desc;
                                                } else {
                                                    st.sort_by = col.id.to_owned();
                                                    st.sort_desc = true;
                                                }
                                            }
                                        }
                                        ui.label(
                                            RichText::new("Acciones").strong().color(GOLD),
                                        );
                                        ui.end_row();

                                        for row in &rows {
                                            let is_sel = st.selected.as_ref().is_some_and(
                                                |(s, n)| {
                                                    *s == st.slot && n == &row.w.name
                                                },
                                            );
                                            for col in &cols {
                                                if col.id == "name" {
                                                    ui.horizontal(|ui| {
                                                        ui.spacing_mut().item_spacing.x = 6.0;
                                                        let name_color = if is_sel {
                                                            Color32::from_rgb(24, 14, 14)
                                                        } else {
                                                            TEXT
                                                        };
                                                        if ui
                                                            .selectable_label(
                                                                is_sel,
                                                                RichText::new(&row.w.name)
                                                                    .strong()
                                                                    .color(name_color),
                                                            )
                                                            .clicked()
                                                            && !is_sel
                                                        {
                                                            st.selected = Some((
                                                                st.slot,
                                                                row.w.name.clone(),
                                                            ));
                                                            st.attack_index = row.w.main_idx;
                                                        }
                                                        if row.w.incarnon {
                                                            badge(ui, "Incarnon", GOLD);
                                                        }
                                                    });
                                                } else {
                                                    let v = value_for(row, col);
                                                    let text = format_value(col, &v);
                                                    if v == CellValue::Null {
                                                        ui.label(
                                                            RichText::new(text).color(MUTED),
                                                        );
                                                    } else {
                                                        ui.label(
                                                            RichText::new(text).color(TEXT),
                                                        );
                                                    }
                                                }
                                            }
                                            ui.horizontal(|ui| {
                                                ui.spacing_mut().item_spacing.x = 4.0;
                                                if ui
                                                    .small_button("Build")
                                                    .on_hover_text("Usar en Build")
                                                    .clicked()
                                                {
                                                    action = Action::UseInBuild(
                                                        row.w.clone(),
                                                        row.w.main_idx,
                                                    );
                                                }
                                                if ui
                                                    .small_button("Riven")
                                                    .on_hover_text(
                                                        "Comparar Rivens con esta arma",
                                                    )
                                                    .clicked()
                                                {
                                                    action = Action::CompareRiven(
                                                        row.w.clone(),
                                                        row.w.main_idx,
                                                    );
                                                }
                                            });
                                            ui.end_row();
                                        }
                                    });
                            });
                    });
            }

            // ---------------- Detail ----------------
            ui.add_space(10.0);
            let selected_row = st.selected.clone().and_then(|(sel_slot, sel_name)| {
                cache
                    .slot(sel_slot)
                    .rows
                    .iter()
                    .find(|r| r.w.name == sel_name)
                    .map(|r| (sel_slot, r))
            });
            if let Some((sel_slot, row)) = selected_row {
                show_detail(
                    ui,
                    row,
                    sel_slot,
                    cache.slot(sel_slot),
                    &mut st.attack_index,
                    &mut action,
                );
            } else {
                st.selected = None;
                card(ui, |ui| {
                    ui.label(
                        RichText::new(
                            "Selecciona un arma de la tabla para ver su detalle: daño y crítico, tipos de daño, disparo/munición y ranking.",
                        )
                        .color(MUTED),
                    );
                });
            }
            ui.add_space(12.0);
        });

    app.weapons = st;
    apply_action(app, action);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn col_ids(slot: Slot, adv: bool) -> Vec<&'static str> {
        visible_columns(slot, adv).iter().map(|c| c.id).collect()
    }

    fn find_row(slot: Slot, name: &str) -> &'static WeaponRow {
        cache()
            .slot(slot)
            .rows
            .iter()
            .find(|r| r.w.name == name)
            .unwrap_or_else(|| panic!("missing weapon {name} in {slot:?}"))
    }

    #[test]
    fn cache_counts_ordering_and_known_weapons() {
        assert_eq!(cache().slot(Slot::Primary).rows.len(), 202);
        assert_eq!(cache().slot(Slot::Secondary).rows.len(), 157);
        assert_eq!(cache().slot(Slot::Melee).rows.len(), 264);
        assert_eq!(cache().slot(Slot::Robotic).rows.len(), 21);

        // Each slot is pre-sorted by name (case-insensitive, stable).
        for slot in Slot::all() {
            let names: Vec<&str> = cache()
                .slot(slot)
                .rows
                .iter()
                .map(|r| r.w.name.as_str())
                .collect();
            assert!(
                names.windows(2).all(|w| name_key(w[0]) <= name_key(w[1])),
                "slot {slot:?} is not sorted by name"
            );
        }
        // Default sort is name ascending and stays valid.
        assert_eq!(
            resolve_sort(Slot::Primary, "name", false, false),
            ("name".to_owned(), false)
        );

        // Classes are unique, non-empty and sorted.
        let primary = &cache().slot(Slot::Primary);
        assert!(primary.classes.iter().any(|c| c == "Rifle"));
        assert!(primary.classes.iter().all(|c| !c.is_empty()));
        assert!(primary.classes.windows(2).all(|w| w[0] < w[1]));

        // Known weapons.
        let soma = find_row(Slot::Primary, "Soma Prime");
        assert!(soma.w.incarnon);
        assert_eq!(soma.w.slot, "Primary");
        assert_eq!(soma.w.cls, "Rifle");
        assert_eq!(soma.w.entries.len(), 2);
        assert_eq!(soma.w.main_idx, 0);
        assert_eq!(attack_label(soma.w.main_entry()), "Fully Spooled");
        assert!(soma.w.wiki.contains("Soma_Prime"));
        assert_eq!(
            opt_f64(&soma.m_main, "total"),
            opt_f64(&calc_entry(soma.w.main_entry(), "Primary"), "total")
        );

        // Lex Prime carries an Incarnon Form row in the dataset; Epitaph has none.
        let lex = find_row(Slot::Secondary, "Lex Prime");
        assert!(lex.w.incarnon);
        assert_eq!(lex.w.slot, "Secondary");
        assert_eq!(lex.w.cls, "Pistol");
        assert_eq!(lex.w.main_idx, 0);
        assert_eq!(attack_label(lex.w.main_entry()), "Normal Attack");
        let epitaph = find_row(Slot::Secondary, "Epitaph");
        assert!(!epitaph.w.incarnon);
        assert_eq!(epitaph.w.entries.len(), 3);
        assert_eq!(attack_label(epitaph.w.main_entry()), "Charged Shot");

        // Incarnon: Skana is in the melee list; Skana Prime is not (web `MELEE_INCARNON`).
        let skana = find_row(Slot::Melee, "Skana");
        assert!(skana.w.incarnon);
        assert_eq!(skana.w.slot, "Melee");
        assert_eq!(skana.w.cls, "Sword");
        let skana_prime = find_row(Slot::Melee, "Skana Prime");
        assert!(!skana_prime.w.incarnon);
        assert_eq!(skana_prime.w.entries.len(), 3);
        assert_eq!(attack_label(skana_prime.w.main_entry()), "Normal Attack");

        // Robotic (sentinel/companion) weapons: Verglas Prime is a battery Rifle weapon.
        let verglas = find_row(Slot::Robotic, "Verglas Prime");
        assert_eq!(verglas.w.slot, "Robotic");
        assert_eq!(verglas.w.cls, "Rifle");
        assert!(verglas.w.wiki.contains("Verglas_Prime"));
        assert_eq!(
            warframe_core::web_engine::model::family_for(&verglas.w),
            "rifle"
        );
        assert_eq!(slot_from_label("Robotic"), Slot::Robotic);
    }

    #[test]
    fn numeric_and_text_sorting_keeps_nulls_last_both_ways() {
        let nums = [
            CellValue::Num(2.0),
            CellValue::Null,
            CellValue::Num(10.0),
            CellValue::Num(2.5),
        ];
        assert_eq!(
            sort_cell_values(&nums, false),
            vec![
                CellValue::Num(2.0),
                CellValue::Num(2.5),
                CellValue::Num(10.0),
                CellValue::Null
            ]
        );
        assert_eq!(
            sort_cell_values(&nums, true),
            vec![
                CellValue::Num(10.0),
                CellValue::Num(2.5),
                CellValue::Num(2.0),
                CellValue::Null
            ]
        );

        let texts = [
            CellValue::Text("beta".into()),
            CellValue::Null,
            CellValue::Text("Alpha".into()),
            CellValue::Text("gamma".into()),
        ];
        assert_eq!(
            sort_cell_values(&texts, false),
            vec![
                CellValue::Text("Alpha".into()),
                CellValue::Text("beta".into()),
                CellValue::Text("gamma".into()),
                CellValue::Null
            ]
        );
        assert_eq!(
            sort_cell_values(&texts, true),
            vec![
                CellValue::Text("gamma".into()),
                CellValue::Text("beta".into()),
                CellValue::Text("Alpha".into()),
                CellValue::Null
            ]
        );

        // Text comparison is case-insensitive and stable for equal keys.
        assert_eq!(
            compare_values(
                &CellValue::Text("alpha".into()),
                &CellValue::Text("ALPHA".into()),
                false
            ),
            Ordering::Equal
        );

        // Real cached rows: numeric order by damage (desc) and text order by name (desc).
        let rows: Vec<&WeaponRow> = cache().slot(Slot::Primary).rows.iter().collect();
        let dmg = COLS.iter().find(|c| c.id == "damage").unwrap();
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| compare_rows(a, b, dmg, true));
        let vals: Vec<f64> = sorted
            .iter()
            .filter_map(|r| opt_f64(&r.m_main, "total"))
            .collect();
        assert_eq!(vals.len(), sorted.len());
        assert!(vals.windows(2).all(|w| w[0] >= w[1]));

        let name = COLS.iter().find(|c| c.id == "name").unwrap();
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| compare_rows(a, b, name, true));
        assert!(
            sorted
                .windows(2)
                .all(|w| name_key(&w[0].w.name) >= name_key(&w[1].w.name))
        );
        // Ascending name sort reproduces the cached slot order.
        let mut sorted = rows.clone();
        sorted.sort_by(|a, b| compare_rows(a, b, name, false));
        let cached: Vec<&str> = rows.iter().map(|r| r.w.name.as_str()).collect();
        let resorted: Vec<&str> = sorted.iter().map(|r| r.w.name.as_str()).collect();
        assert_eq!(cached, resorted);

        // Null cells always sort after non-null cells regardless of direction: use a metric
        // where the slot has nulls (melee burst/sustained/magDmg/lifetime are all null).
        let melee_rows: Vec<&WeaponRow> = cache().slot(Slot::Melee).rows.iter().collect();
        let burst = COLS.iter().find(|c| c.id == "burst").unwrap();
        for desc in [false, true] {
            let mut s = melee_rows.clone();
            s.sort_by(|a, b| compare_rows(a, b, burst, desc));
            assert!(s.iter().all(|r| value_for(r, burst) == CellValue::Null));
        }
        // Mixed null/non-null column: `trigger` is always null for melee (ranged-only), while
        // a synthetic row list mirrors missing values for e.g. `lifetime` on some weapons.
        let mut mixed = vec![
            CellValue::Num(5.0),
            CellValue::Null,
            CellValue::Num(1.0),
            CellValue::Null,
        ];
        mixed.sort_by(|a, b| compare_values(a, b, false));
        assert_eq!(
            mixed,
            vec![
                CellValue::Num(1.0),
                CellValue::Num(5.0),
                CellValue::Null,
                CellValue::Null
            ]
        );
        mixed.sort_by(|a, b| compare_values(a, b, true));
        assert_eq!(
            mixed,
            vec![
                CellValue::Num(5.0),
                CellValue::Num(1.0),
                CellValue::Null,
                CellValue::Null
            ]
        );
    }

    #[test]
    fn visible_columns_follow_slot_and_advanced_flag() {
        assert_eq!(
            col_ids(Slot::Primary, false),
            vec![
                "name", "class", "trigger", "damage", "crit", "critmult", "status", "rate",
                "reload", "mastery"
            ]
        );
        assert_eq!(
            col_ids(Slot::Secondary, false),
            col_ids(Slot::Primary, false)
        );
        assert_eq!(col_ids(Slot::Robotic, false), col_ids(Slot::Primary, false));
        assert_eq!(
            col_ids(Slot::Melee, false),
            vec![
                "name", "class", "damage", "crit", "critmult", "status", "rate", "mastery"
            ]
        );
        assert_eq!(
            col_ids(Slot::Primary, true),
            vec![
                "name",
                "class",
                "trigger",
                "damage",
                "crit",
                "critmult",
                "status",
                "rate",
                "reload",
                "mastery",
                "critEff",
                "expDmg",
                "baseDps",
                "expDps",
                "critBonus",
                "procs",
                "crits",
                "burst",
                "sustained",
                "magDmg",
                "lifetime"
            ]
        );
        assert_eq!(
            col_ids(Slot::Melee, true),
            vec![
                "name",
                "class",
                "damage",
                "crit",
                "critmult",
                "status",
                "rate",
                "mastery",
                "critEff",
                "expDmg",
                "baseDps",
                "expDps",
                "critBonus",
                "procs",
                "crits"
            ]
        );

        // Rate label depends on the slot.
        let rate = COLS.iter().find(|c| c.id == "rate").unwrap();
        assert_eq!(column_label(rate, Slot::Primary), "Cadencia");
        assert_eq!(column_label(rate, Slot::Secondary), "Cadencia");
        assert_eq!(column_label(rate, Slot::Melee), "Velocidad de ataque");
        assert_eq!(column_label(rate, Slot::Robotic), "Cadencia");

        // Sort validation: hidden columns fall back to name/asc.
        assert_eq!(
            resolve_sort(Slot::Primary, "reload", true, false),
            ("reload".to_owned(), true)
        );
        assert_eq!(
            resolve_sort(Slot::Melee, "reload", true, false),
            ("name".to_owned(), false)
        );
        assert_eq!(
            resolve_sort(Slot::Primary, "burst", true, false),
            ("name".to_owned(), false)
        );
        assert_eq!(
            resolve_sort(Slot::Primary, "burst", true, true),
            ("burst".to_owned(), true)
        );
        assert_eq!(
            resolve_sort(Slot::Melee, "burst", true, true),
            ("name".to_owned(), false)
        );
        assert_eq!(
            resolve_sort(Slot::Melee, "trigger", true, true),
            ("name".to_owned(), false)
        );
        assert_eq!(
            resolve_sort(Slot::Primary, "acciones", false, true),
            ("name".to_owned(), false)
        );

        // Actions column is not a sortable column.
        assert!(COLS.iter().all(|c| c.id != "acciones"));
    }

    #[test]
    fn ranking_ties_share_position() {
        let vals = [10.0, 8.0, 8.0, 5.0];
        assert_eq!(rank_pos(&vals, 10.0), Some((1, 4)));
        assert_eq!(rank_pos(&vals, 8.0), Some((2, 4))); // tie -> same position
        assert_eq!(rank_pos(&vals, 5.0), Some((4, 4)));
        assert_eq!(rank_pos(&vals, 7.0), Some((4, 4))); // 10, 8, 8 are greater -> #4
        assert_eq!(rank_pos(&vals, 11.0), Some((1, 4)));
        assert_eq!(rank_pos(&vals, f64::NAN), None);
        assert_eq!(rank_pos(&vals, f64::INFINITY), None);
        assert_eq!(rank_pos(&vals, f64::NEG_INFINITY), None);

        // Null values have no ranking.
        let primary = &cache().slot(Slot::Primary);
        assert_eq!(rank_of(primary, "sustained", None), None);
        assert_eq!(rank_of(primary, "doesNotExist", Some(1.0)), None);

        // Every finite primary main-attack value ranks as 1 + count of strictly greater values.
        for key in RANK_KEYS {
            let all: Vec<f64> = primary
                .rows
                .iter()
                .filter_map(|r| opt_f64(&r.m_main, key))
                .collect();
            for r in &primary.rows {
                if let Some(x) = opt_f64(&r.m_main, key) {
                    let expected = 1 + all.iter().filter(|y| **y > x).count();
                    assert_eq!(
                        rank_of(primary, key, Some(x)),
                        Some((expected, all.len())),
                        "metric {key} for {}",
                        r.w.name
                    );
                }
            }
        }

        // Equal values share the same (pos, of).
        let mut seen: HashMap<u64, (usize, usize)> = HashMap::new();
        for r in &primary.rows {
            if let Some(x) = opt_f64(&r.m_main, "critEff") {
                let rk = rank_of(primary, "critEff", Some(x)).unwrap();
                if let Some(prev) = seen.insert(x.to_bits(), rk) {
                    assert_eq!(prev, rk);
                }
            }
        }

        // Soma Prime crit effectiveness matches an independent brute-force count.
        let soma = find_row(Slot::Primary, "Soma Prime");
        let v = opt_f64(&soma.m_main, "critEff").unwrap();
        let greater = primary
            .rows
            .iter()
            .filter_map(|r| opt_f64(&r.m_main, "critEff"))
            .filter(|x| *x > v)
            .count();
        assert_eq!(
            rank_of(primary, "critEff", Some(v)),
            Some((greater + 1, primary.ranks["critEff"].len()))
        );

        // Melee rankings only include finite main-attack values; ranged-only metrics have none.
        let melee = &cache().slot(Slot::Melee);
        assert!(melee.ranks["burst"].is_empty());
        let skana = find_row(Slot::Melee, "Skana Prime");
        assert_eq!(
            rank_of(melee, "burst", opt_f64(&skana.m_main, "burst")),
            None
        );
        let exp_dps = opt_f64(&skana.m_main, "expDps").unwrap();
        let (pos, of) = rank_of(melee, "expDps", Some(exp_dps)).unwrap();
        assert_eq!(of, 264);
        assert!(pos >= 1 && pos <= of);

        // Rank bar width: max(3%, (1 - (pos - 1) / of) * 100).
        assert_eq!(rank_bar_pct(1, 264), 100.0);
        assert!((rank_bar_pct(2, 264) - (1.0 - 1.0 / 264.0) * 100.0).abs() < 1e-9);
        assert_eq!(rank_bar_pct(264, 264), 3.0); // clamped to 3%
        assert_eq!(rank_bar_pct(0, 0), 3.0);
    }

    #[test]
    fn formatting_and_text_cleaning_match_web() {
        // fmt: en-US grouping, at most d decimals, no trailing zeros, half away from zero.
        assert_eq!(fmt_dec(1234.56, 1), "1,234.6");
        assert_eq!(fmt_dec(30.0, 1), "30");
        assert_eq!(fmt_dec(0.0, 0), "0");
        assert_eq!(fmt_dec(2.5, 0), "3");
        assert_eq!(fmt_dec(-2.5, 0), "-3");
        assert_eq!(fmt_dec(1234567.89, 0), "1,234,568");
        assert_eq!(fmt_dec(1234.5, 2), "1,234.5");
        assert_eq!(fmt_dec(0.125, 2), "0.13");
        assert_eq!(fmt_dec(0.001, 2), "0");
        assert_eq!(fmt_dec(f64::NAN, 2), "—");
        assert_eq!(fmt_dec(f64::INFINITY, 0), "—");
        assert_eq!(fmt_pct_dec(0.3, 1), "30%");
        assert_eq!(fmt_pct_dec(0.13456, 0), "13%");
        assert_eq!(fmt_pct_dec(13.456, 0), "1,346%");
        assert_eq!(fmt_pct_dec(f64::NAN, 1), "—");
        assert_eq!(fmt_x2(3.0), "3×");
        assert_eq!(fmt_x2(3.45), "3.45×");
        assert_eq!(fmt_s2(3.0), "3s");
        assert_eq!(fmt_s2(1.25), "1.25s");

        // num: JS parseFloat-like coercion.
        assert_eq!(num(Some(&Value::String("1.2".into()))), Some(1.2));
        assert_eq!(num(Some(&Value::String("  2.5x".into()))), Some(2.5));
        assert_eq!(num(Some(&Value::String("".into()))), None);
        assert_eq!(num(Some(&Value::String("inf".into()))), None);
        assert_eq!(num(Some(&Value::String("nil".into()))), None);
        assert_eq!(num(Some(&serde_json::json!(0))), Some(0.0));
        assert_eq!(num(Some(&serde_json::json!(12))), Some(12.0));
        assert_eq!(num(Some(&Value::Null)), None);
        assert_eq!(num(None), None);
        assert_eq!(num_text(Some(&Value::String("nil".into())), 1, ""), "—");
        assert_eq!(
            num_text(Some(&Value::String("2.5".into())), 2, " m"),
            "2.5 m"
        );
        assert_eq!(num_text(Some(&Value::String("3".into())), 0, ""), "3");
        assert_eq!(num_text(None, 0, ""), "—");

        // clean / text / stripTags.
        assert_eq!(clean_str(Some(&Value::String("nil".into()))), None);
        assert_eq!(clean_str(Some(&Value::String("".into()))), None);
        assert_eq!(
            clean_str(Some(&Value::String("inf".into()))),
            Some("∞".to_owned())
        );
        assert_eq!(
            clean_str(Some(&Value::String("Sword".into()))),
            Some("Sword".to_owned())
        );
        assert_eq!(clean_str(Some(&Value::Null)), None);
        assert_eq!(clean_str(None), None);
        assert_eq!(clean_str(Some(&serde_json::json!(0))), Some("0".to_owned()));
        assert_eq!(
            strip_tags("<b>Hello</b>  <span>world</span>"),
            "Hello  world"
        );
        assert_eq!(
            collapse_ws(&strip_tags("<b>Hello</b>  <span>world</span>")),
            "Hello world"
        );
        // Unterminated '<' is kept, as with the JS regex.
        assert_eq!(strip_tags("a < b"), "a < b");
        assert_eq!(strip_tags("a <b c> d"), "a  d");

        let forced = Value::String("<span class=\"x\">Impact</span>".into());
        assert_eq!(strip_tags_value(Some(&forced)), "Impact");
        let nil = Value::String("nil".into());
        assert_eq!(strip_tags_value(Some(&nil)), "");
        assert_eq!(strip_tags_value(None), "");
        assert_eq!(text_or_dash(Some(&nil)), "—");
        assert_eq!(text_or_dash(Some(&Value::String("<i></i>".into()))), "—");
        assert_eq!(
            text_or_dash(Some(&Value::String("  Sword  ".into()))),
            "Sword"
        );
        assert_eq!(text_or_dash(None), "—");
        assert_eq!(
            text_or_dash(Some(&Value::String("<b>A</b>\n  <i>B</i>".into()))),
            "A B"
        );

        // Cell formatting: nulls -> "—", text verbatim, numbers through the column formatter.
        let critmult = COLS.iter().find(|c| c.id == "critmult").unwrap();
        let crit = COLS.iter().find(|c| c.id == "crit").unwrap();
        let reload = COLS.iter().find(|c| c.id == "reload").unwrap();
        let burst = COLS.iter().find(|c| c.id == "burst").unwrap();
        assert_eq!(format_value(critmult, &CellValue::Num(3.0)), "3×");
        assert_eq!(format_value(crit, &CellValue::Num(0.3)), "30%");
        assert_eq!(format_value(reload, &CellValue::Num(2.5)), "2.5s");
        assert_eq!(format_value(burst, &CellValue::Num(1234.6)), "1,235");
        assert_eq!(format_value(critmult, &CellValue::Null), "—");
        assert_eq!(format_value(critmult, &CellValue::Text("x".into())), "x");

        // Row values: missing Mastery -> null; present non-numeric -> 0 (JS parseFloat || 0).
        let soma = find_row(Slot::Primary, "Soma Prime");
        let mastery = COLS.iter().find(|c| c.id == "mastery").unwrap();
        let cls = COLS.iter().find(|c| c.id == "class").unwrap();
        let trigger = COLS.iter().find(|c| c.id == "trigger").unwrap();
        assert_eq!(value_for(soma, mastery), CellValue::Num(7.0));
        assert_eq!(value_for(soma, cls), CellValue::Text("Rifle".into()));
        assert_eq!(
            value_for(soma, trigger),
            CellValue::Text("Auto-Spool".into())
        );
        // Column ids map to the right calc keys (damage->total, crit->cc, critmult->cm, status->sc).
        let col = |id: &str| COLS.iter().find(|c| c.id == id).unwrap();
        assert_eq!(
            value_for(soma, col("damage")),
            CellValue::Num(opt_f64(&soma.m_main, "total").unwrap())
        );
        assert_eq!(
            value_for(soma, col("crit")),
            CellValue::Num(opt_f64(&soma.m_main, "cc").unwrap())
        );
        assert_eq!(
            value_for(soma, col("critmult")),
            CellValue::Num(opt_f64(&soma.m_main, "cm").unwrap())
        );
        assert_eq!(
            value_for(soma, col("status")),
            CellValue::Num(opt_f64(&soma.m_main, "sc").unwrap())
        );
        assert_eq!(
            value_for(soma, col("rate")),
            CellValue::Num(opt_f64(&soma.m_main, "rate").unwrap())
        );
        assert_eq!(
            value_for(soma, col("reload")),
            CellValue::Num(opt_f64(&soma.m_main, "reload").unwrap())
        );
        assert_eq!(
            format_value(col("damage"), &value_for(soma, col("damage"))),
            "12"
        );
        assert_eq!(
            format_value(col("crit"), &value_for(soma, col("crit"))),
            "30%"
        );
        assert_eq!(
            format_value(col("critmult"), &value_for(soma, col("critmult"))),
            "3×"
        );
        let melee_class = COLS.iter().find(|c| c.id == "class").unwrap();
        let skana = find_row(Slot::Melee, "Skana Prime");
        assert_eq!(
            value_for(skana, melee_class),
            CellValue::Text("Sword".into())
        );
        // Melee trigger cells are null in the raw data.
        let trigger_col = COLS.iter().find(|c| c.id == "trigger").unwrap();
        assert_eq!(value_for(skana, trigger_col), CellValue::Null);
    }

    #[test]
    fn detail_uses_selected_attack_not_main() {
        let soma = find_row(Slot::Primary, "Soma Prime");
        assert_eq!(soma.w.entries.len(), 2);
        let main = calc_entry(soma.w.main_entry(), "Primary");
        let incarnon = calc_entry(soma.w.entry(1), "Primary");
        // `m_main` is the main attack, the detail panel recomputes for the selected entry.
        assert_eq!(opt_f64(&main, "total"), opt_f64(&soma.m_main, "total"));
        assert_ne!(opt_f64(&main, "total"), opt_f64(&incarnon, "total"));
        assert_ne!(opt_f64(&main, "rate"), opt_f64(&incarnon, "rate"));
        assert_eq!(attack_label(soma.w.entry(0)), "Fully Spooled");
        assert_eq!(attack_label(soma.w.entry(1)), "Incarnon Form");

        let skana = find_row(Slot::Melee, "Skana Prime");
        assert_eq!(skana.w.entries.len(), 3);
        assert_eq!(attack_label(skana.w.entry(0)), "Normal Attack");
        assert_eq!(attack_label(skana.w.entry(1)), "Slam Attack");
        assert_eq!(attack_label(skana.w.entry(2)), "Heavy Slam Attack");
        let slam = calc_entry(skana.w.entry(1), "Melee");
        assert!(opt_f64(&slam, "total").is_some_and(|v| v > 0.0));

        // Melee calc has no reload/mag/burst/sustained/magDmg/lifetime (all null).
        for key in ["reload", "mag", "burst", "sustained", "magDmg", "lifetime"] {
            assert!(
                skana.m_main.get(key).is_none_or(Value::is_null),
                "{key} should be null for melee"
            );
        }

        // Damage types order follows TYPE_COLORS and only positive values are shown.
        let types: Vec<&str> = TYPE_COLORS
            .iter()
            .map(|(k, _)| *k)
            .filter(|k| num(soma.w.entry(1).get(*k)).unwrap_or(0.0) > 0.0)
            .collect();
        assert!(!types.is_empty());
        assert!(types.contains(&"Impact"));
        let order: Vec<&str> = TYPE_COLORS.iter().map(|(k, _)| *k).collect();
        assert_eq!(order.len(), 18);
        assert_eq!(order[0], "Impact");
        assert_eq!(order[17], "Rend");
        let forced = strip_tags_value(skana.w.entry(1).get("ForcedProcs"));
        assert!(!forced.contains('<'));
        assert!(!forced.is_empty());

        // Riven availability: Exalted classes are "No disponible" (case-insensitive).
        assert_eq!(
            riven_label("Rifle"),
            "Rango fijo (como la antigua disposición 1.2)"
        );
        assert_eq!(
            riven_label("Sword"),
            "Rango fijo (como la antigua disposición 1.2)"
        );
        assert_eq!(riven_label("Exalted Blade"), "No disponible");
        assert_eq!(riven_label("exalted"), "No disponible");
        assert_eq!(riven_label("EXALTED"), "No disponible");
    }

    #[test]
    fn state_defaults_and_legacy_json_compat() {
        let s = WeaponsPageState::default();
        assert_eq!(s.slot, Slot::Primary);
        assert_eq!(s.query, "");
        assert!(s.selected.is_none());
        assert_eq!(s.sort_by, "name");
        assert!(!s.sort_desc);
        assert_eq!(s.class_filter, "");
        assert!(!s.incarnon_only);
        assert!(!s.advanced_stats);
        assert_eq!(s.attack_index, 0);

        // Legacy persisted state (without advanced_stats / attack_index) still loads.
        let old = r#"{
            "slot": "Melee",
            "query": "skana",
            "selected": ["Melee", "Skana Prime"],
            "sort_by": "damage",
            "sort_desc": true,
            "class_filter": "Sword",
            "incarnon_only": true
        }"#;
        let st: WeaponsPageState = serde_json::from_str(old).unwrap();
        assert_eq!(st.slot, Slot::Melee);
        assert_eq!(st.query, "skana");
        assert_eq!(
            st.selected.as_ref().map(|(s, n)| (*s, n.as_str())),
            Some((Slot::Melee, "Skana Prime"))
        );
        assert_eq!(st.sort_by, "damage");
        assert!(st.sort_desc);
        assert_eq!(st.class_filter, "Sword");
        assert!(st.incarnon_only);
        assert!(!st.advanced_stats);
        assert_eq!(st.attack_index, 0);

        // Round-trip keeps the new fields.
        let mut s2 = st.clone();
        s2.advanced_stats = true;
        s2.attack_index = 2;
        let json = serde_json::to_string(&s2).unwrap();
        let back: WeaponsPageState = serde_json::from_str(&json).unwrap();
        assert!(back.advanced_stats);
        assert_eq!(back.attack_index, 2);
        assert_eq!(back.slot, Slot::Melee);
    }
}
