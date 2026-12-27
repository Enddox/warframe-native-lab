//! Riven stat definitions and legal value ranges.
//!
//! Source: WARFRAME Wiki `Riven_Mods` (Overview Table, Base Values, Spliced Traits and Attribute
//! Value Formula; revision of 19 Dec 2026). Riven disposition is retired and every Riven uses the
//! normalized 1.20x range. Values are at max rank and already converted to the percentages/shown
//! units the user types in the form (for Faction Damage, the game's `x1.36 a x1.74` multiplier maps
//! to `+36 a +74`%). The ranges below are the absolute minimum/maximum across the four roll shapes
//! (`+3-1`, `+2-1`, `+3-0`, `+2-0`): not every intermediate value is legal for a given shape, but a
//! value outside them is never a legal Riven stat.

use crate::riven::RivenStats;
use crate::web_engine::model::WebWeapon;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RivenClass {
    Rifle,
    Shotgun,
    Pistol,
    Archgun,
    Melee,
}

impl RivenClass {
    pub const ALL: [RivenClass; 5] = [
        RivenClass::Rifle,
        RivenClass::Shotgun,
        RivenClass::Pistol,
        RivenClass::Archgun,
        RivenClass::Melee,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Rifle => "Rifle",
            Self::Shotgun => "Shotgun",
            Self::Pistol => "Pistola",
            Self::Archgun => "Archgun",
            Self::Melee => "Melee",
        }
    }

    /// Wiki Riven class for a catalog weapon. Bows, snipers and other non-shotgun primaries use the
    /// Rifle table; Kitguns use Pistol and Zaws use Melee.
    pub fn from_weapon(w: &WebWeapon) -> Self {
        let robotic = w.slot == "Robotic";
        if w.slot == "Melee" || (robotic && matches!(w.cls.as_str(), "Glaive" | "Hound")) {
            Self::Melee
        } else if w.slot == "Secondary" || (robotic && w.cls == "Pistol") {
            Self::Pistol
        } else if w.cls == "Shotgun" {
            Self::Shotgun
        } else if w.cls == "Archgun" || w.cls == "Arch-Gun" {
            Self::Archgun
        } else {
            Self::Rifle
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RivenGroup {
    /// Shared damage / critical / status stats.
    Offense,
    /// Elemental damage, faction damage and physical damage types.
    Elements,
    /// Spliced-only attributes (always positive, at most one per Riven).
    Spliced,
    /// Ranged magazine, reload and utility stats.
    Ranged,
    /// Melee-only normal attributes.
    Melee,
}

#[derive(Debug, Clone, Copy)]
pub struct RivenStatDef {
    pub key: &'static str,
    pub label: &'static str,
    pub unit: &'static str,
    pub group: RivenGroup,
    pub spliced: bool,
    pub modeled: bool,
    /// Rendered with its own element/faction selector (`elv` / `facv`).
    pub selector: bool,
}

impl RivenStatDef {
    pub fn label_with_unit(&self) -> String {
        match self.unit {
            "" => self.label.to_string(),
            "%" => format!("{} %", self.label),
            u => format!("{} ({})", self.label, u),
        }
    }
}

/// All 36 Riven stat keys, in form presentation order. `elv` and `facv` are represented by
/// `element`/`elem_pct` and `faction`/`faction_pct` on [`RivenStats`].
pub const RIVEN_STATS: [RivenStatDef; 36] = [
    RivenStatDef {
        key: "dmg",
        label: "Daño",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "cc",
        label: "Prob. crítico",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "cd",
        label: "Daño crítico",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "sc",
        label: "Prob. estado",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "ms",
        label: "Multishot",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "fr",
        label: "Cadencia",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "dur",
        label: "Duración estado",
        unit: "%",
        group: RivenGroup::Offense,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "elv",
        label: "Elemento",
        unit: "%",
        group: RivenGroup::Elements,
        spliced: false,
        modeled: true,
        selector: true,
    },
    RivenStatDef {
        key: "facv",
        label: "Facción",
        unit: "%",
        group: RivenGroup::Elements,
        spliced: false,
        modeled: true,
        selector: true,
    },
    RivenStatDef {
        key: "impact",
        label: "Impacto",
        unit: "%",
        group: RivenGroup::Elements,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "puncture",
        label: "Perforación",
        unit: "%",
        group: RivenGroup::Elements,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "slash",
        label: "Corte",
        unit: "%",
        group: RivenGroup::Elements,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "status_damage",
        label: "Daño de estado",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "weak_point_damage",
        label: "Daño puntos débiles",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "weak_point_crit",
        label: "Prob. crít. puntos débiles",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "ammo_efficiency",
        label: "Ammo Efficiency",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "reload_holstered",
        label: "Recarga guardado",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "heavy_windup",
        label: "Carga Heavy Attack",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "heavy_attack_damage",
        label: "Daño Heavy Attack",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "parry_angle",
        label: "Ángulo parada",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "slam_damage",
        label: "Daño Slam Attack",
        unit: "%",
        group: RivenGroup::Spliced,
        spliced: true,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "rl",
        label: "Recarga",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "mag",
        label: "Cargador",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: true,
        selector: false,
    },
    RivenStatDef {
        key: "ammo_max",
        label: "Munición máxima",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "proj_speed",
        label: "Velocidad proyectil",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "punch_through",
        label: "Punch Through",
        unit: "m",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "zoom",
        label: "Zoom",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "recoil",
        label: "Retroceso",
        unit: "%",
        group: RivenGroup::Ranged,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "slide_crit",
        label: "Prob. crít. deslizamiento",
        unit: "%",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "finisher",
        label: "Daño remate",
        unit: "%",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "heavy_efficiency",
        label: "Eficiencia Heavy Attack",
        unit: "%",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "initial_combo",
        label: "Combo inicial",
        unit: "",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "combo_duration",
        label: "Duración combo",
        unit: "s",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "range",
        label: "Alcance",
        unit: "m",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "combo_count_chance",
        label: "Prob. combo adicional",
        unit: "%",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
    RivenStatDef {
        key: "combo_gain_chance",
        label: "Prob. ganar combo",
        unit: "%",
        group: RivenGroup::Melee,
        spliced: false,
        modeled: false,
        selector: false,
    },
];

pub const RIVEN_BASIC_ELEMENTS: [&str; 4] = ["Heat", "Cold", "Electricity", "Toxin"];
pub const RIVEN_COMBINED_ELEMENTS: [&str; 6] = [
    "Blast",
    "Corrosive",
    "Gas",
    "Magnetic",
    "Radiation",
    "Viral",
];
pub const RIVEN_ELEMENTS: [&str; 10] = [
    "Heat",
    "Cold",
    "Electricity",
    "Toxin",
    "Blast",
    "Corrosive",
    "Gas",
    "Magnetic",
    "Radiation",
    "Viral",
];
pub const RIVEN_FACTIONS: [&str; 6] = [
    "Grineer", "Corpus", "Infested", "Orokin", "Scaldra", "Techrot",
];
pub const RIVEN_SPLICED_FACTIONS: [&str; 3] = ["Orokin", "Scaldra", "Techrot"];

pub fn is_combined_element(element: &str) -> bool {
    RIVEN_COMBINED_ELEMENTS.contains(&element)
}

pub fn is_basic_element(element: &str) -> bool {
    RIVEN_BASIC_ELEMENTS.contains(&element)
}

pub fn is_spliced_faction(faction: &str) -> bool {
    RIVEN_SPLICED_FACTIONS.contains(&faction)
}

/// A single inclusive interval, in the signed units the user types into the form.
pub type Interval = (f64, f64);

/// Legal intervals for a stat. `bonus` is the positive trait (may display as a negative number for
/// Recoil); `malus` is the negative trait (also signed as typed: e.g. `-45 a -24` for Faction).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RivenStatRanges {
    pub bonus: Option<Interval>,
    pub malus: Option<Interval>,
}

impl RivenStatRanges {
    pub fn accepts(&self, value: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        let within = |(a, b): Interval| {
            let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
            value >= lo - 1e-6 && value <= hi + 1e-6
        };
        self.bonus.is_some_and(within) || self.malus.is_some_and(within)
    }
}

const fn bp(bonus: Interval) -> RivenStatRanges {
    RivenStatRanges {
        bonus: Some(bonus),
        malus: None,
    }
}
const fn bn(malus: Interval) -> RivenStatRanges {
    RivenStatRanges {
        bonus: None,
        malus: Some(malus),
    }
}
const fn bm(bonus: Interval, malus: Interval) -> RivenStatRanges {
    RivenStatRanges {
        bonus: Some(bonus),
        malus: Some(malus),
    }
}

/// Canonical Riven stat definition by key.
pub fn riven_stat_def(key: &str) -> Option<&'static RivenStatDef> {
    RIVEN_STATS.iter().find(|d| d.key == key)
}

pub fn clean_selector(value: &str) -> &str {
    let t = value.trim();
    if t == "(ninguno)" { "" } else { t }
}

/// Absolute legal ranges for a normal Riven stat of a given weapon class. `None` means the stat
/// cannot appear on that class.
pub fn riven_ranges(class: RivenClass, key: &str) -> Option<RivenStatRanges> {
    let rows: [Option<RivenStatRanges>; 5] = match key {
        "dmg" => [
            Some(bm((133.6, 269.5), (-163.3, -88.2))),
            Some(bm((133.4, 269.0), (-163.1, -88.0))),
            Some(bm((177.9, 358.7), (-217.4, -117.4))),
            Some(bm((80.9, 163.2), (-98.9, -53.4))),
            Some(bp((133.4, 269.0))),
        ],
        "cc" => [
            Some(bm((121.5, 245.0), (-148.5, -80.2))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((121.5, 245.0), (-148.5, -80.2))),
            Some(bm((80.9, 163.2), (-98.9, -53.4))),
            Some(bm((145.8, 294.0), (-178.2, -96.2))),
        ],
        "cd" => [
            Some(bm((97.2, 196.0), (-118.8, -64.2))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((64.9, 130.8), (-79.3, -42.8))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
        ],
        "sc" => [
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((48.8, 98.5), (-59.7, -32.2))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
        ],
        "ms" => [
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((97.0, 195.5), (-118.5, -64.0))),
            Some(bm((97.0, 195.5), (-118.5, -64.0))),
            Some(bm((48.8, 98.5), (-59.7, -32.2))),
            None,
        ],
        "fr" => [
            Some(bm((48.6, 98.1), (-59.4, -32.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((60.5, 122.0), (-74.0, -39.9))),
            Some(bm((48.6, 98.1), (-59.4, -32.1))),
            Some(bm((44.5, 89.7), (-54.4, -29.3))),
        ],
        "dur" => [Some(bm((81.0, 163.3), (-99.0, -53.5))); 5],
        "rl" => [
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((80.9, 163.2), (-98.9, -53.4))),
            None,
        ],
        "mag" => [
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((40.5, 81.7), (-49.5, -26.7))),
            Some(bm((48.8, 98.5), (-59.7, -32.2))),
            None,
        ],
        "ammo_max" => [
            Some(bm((40.5, 81.6), (-49.5, -26.7))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((80.9, 163.2), (-98.9, -53.4))),
            None,
        ],
        "proj_speed" => [
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            Some(bm((72.9, 147.0), (-89.1, -48.1))),
            None,
            None,
        ],
        "punch_through" => [
            Some(bp((2.2, 4.4))),
            Some(bp((2.2, 4.4))),
            Some(bp((2.2, 4.4))),
            Some(bp((2.2, 4.4))),
            None,
        ],
        "zoom" => [
            Some(bm((48.6, 98.0), (-59.4, -32.1))),
            Some(bm((34.0, 68.6), (-41.6, -22.4))),
            Some(bm((64.9, 130.8), (-79.3, -42.8))),
            Some(bm((48.6, 98.0), (-59.4, -32.1))),
            None,
        ],
        "recoil" => [
            Some(bm((-147.0, -72.9), (48.1, 89.1))),
            Some(bm((-147.0, -72.9), (48.1, 89.1))),
            Some(bm((-147.0, -72.9), (48.1, 89.1))),
            Some(bm((-147.0, -72.9), (48.1, 89.1))),
            None,
        ],
        "impact" | "puncture" | "slash" => [Some(bm((145.8, 294.0), (-178.2, -96.2))); 5],
        "elv" => [
            Some(bp((72.9, 147.0))),
            Some(bp((72.9, 147.0))),
            Some(bp((72.9, 147.0))),
            Some(bp((97.0, 195.5))),
            Some(bp((72.9, 147.0))),
        ],
        "facv" => [Some(bm((36.0, 74.0), (-45.0, -24.0))); 5],
        "status_damage" => [Some(bp((72.9, 147.0))); 5],
        "weak_point_damage" => [
            Some(bp((182.3, 367.5))),
            Some(bp((182.3, 367.5))),
            Some(bp((182.3, 367.5))),
            Some(bp((182.3, 367.5))),
            None,
        ],
        "weak_point_crit" => [
            Some(bp((200.5, 404.3))),
            Some(bp((200.5, 404.3))),
            Some(bp((200.5, 404.3))),
            Some(bp((200.5, 404.3))),
            None,
        ],
        "ammo_efficiency" => [
            Some(bp((36.4, 73.5))),
            Some(bp((36.4, 73.5))),
            Some(bp((36.4, 73.5))),
            Some(bp((36.4, 73.5))),
            None,
        ],
        "reload_holstered" => [
            Some(bp((72.9, 147.0))),
            Some(bp((72.9, 147.0))),
            Some(bp((72.9, 147.0))),
            None,
            None,
        ],
        "slide_crit" => [
            None,
            None,
            None,
            None,
            Some(bm((97.2, 196.0), (-118.8, -64.2))),
        ],
        "finisher" => [
            None,
            None,
            None,
            None,
            Some(bm((97.0, 195.5), (-118.5, -64.0))),
        ],
        "heavy_efficiency" => [
            None,
            None,
            None,
            None,
            Some(bm((59.5, 120.0), (-72.7, -39.3))),
        ],
        "initial_combo" => [None, None, None, None, Some(bp((19.8, 40.0)))],
        "combo_duration" => [None, None, None, None, Some(bm((6.6, 13.2), (-8.0, -4.3)))],
        "range" => [None, None, None, None, Some(bm((1.6, 3.2), (-1.9, -1.0)))],
        "combo_count_chance" => [None, None, None, None, Some(bp((47.6, 96.0)))],
        "combo_gain_chance" => [None, None, None, None, Some(bn((-103.8, -56.1)))],
        "heavy_windup" => [None, None, None, None, Some(bp((97.0, 195.5)))],
        "heavy_attack_damage" => [None, None, None, None, Some(bp((97.0, 195.5)))],
        "parry_angle" => [None, None, None, None, Some(bp((65.6, 132.3)))],
        "slam_damage" => [None, None, None, None, Some(bp((97.0, 195.5)))],
        _ => return None,
    };
    rows[class as usize]
}

/// Ranges for an elemental damage percentage. The four basic elements are normal attributes; the
/// six combined elements are spliced traits. Neither can be negative.
pub fn riven_element_ranges(class: RivenClass, element: &str) -> Option<RivenStatRanges> {
    if is_combined_element(element) {
        return Some(bp((72.9, 147.0)));
    }
    if is_basic_element(element) {
        return Some(match class {
            RivenClass::Archgun => bp((97.0, 195.5)),
            _ => bp((72.9, 147.0)),
        });
    }
    None
}

/// Ranges for Faction Damage, expressed as the additive percentage typed in the form:
/// bonus `+36 a +74`% (game shows x1.36 a x1.74), malus `-45 a -24`% (game shows x0.55 a x0.76).
pub fn riven_faction_ranges() -> RivenStatRanges {
    bm((36.0, 74.0), (-45.0, -24.0))
}

/// Resolved ranges for a field taking the current element/faction selector values into account.
pub fn riven_field_ranges(
    class: RivenClass,
    def: &RivenStatDef,
    element: &str,
    faction: &str,
) -> Option<RivenStatRanges> {
    match def.key {
        "elv" => {
            let el = clean_selector(element);
            if el.is_empty() {
                None
            } else {
                riven_element_ranges(class, el)
            }
        }
        "facv" => {
            let fac = clean_selector(faction);
            if fac.is_empty() {
                None
            } else {
                Some(riven_faction_ranges())
            }
        }
        _ => riven_ranges(class, def.key),
    }
}

fn fmt_num(v: f64) -> String {
    let r = (v.abs() * 10.0).round() / 10.0;
    if (r - r.round()).abs() < 1e-9 {
        format!("{}", r.round() as i64)
    } else {
        format!("{r:.1}")
    }
}

fn fmt_interval((a, b): Interval) -> String {
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    let signed = |v: f64| {
        if v > 0.0 {
            format!("+{}", fmt_num(v))
        } else {
            format!("-{}", fmt_num(v))
        }
    };
    format!("{} a {}", signed(lo), signed(hi))
}

/// Formats the legal ranges of a stat. `include_unit` appends `%` / `m` / `s` when the caller wants
/// standalone text (validation errors); the form labels already carry the unit.
pub fn format_ranges(ranges: &RivenStatRanges, unit: &str, include_unit: bool) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(b) = ranges.bonus {
        parts.push(fmt_interval(b));
    }
    if let Some(m) = ranges.malus {
        parts.push(fmt_interval(m));
    }
    let mut text = parts.join(" / ");
    if ranges.bonus.is_some() && ranges.malus.is_none() {
        text.push_str(" (solo +)");
    } else if ranges.bonus.is_none() && ranges.malus.is_some() {
        text.push_str(" (solo -)");
    }
    if include_unit && !unit.is_empty() {
        text.push(' ');
        text.push_str(unit);
    }
    text
}

/// Hint text for a form field or validation message.
pub fn riven_stat_hint(
    class: RivenClass,
    def: &RivenStatDef,
    element: &str,
    faction: &str,
    include_unit: bool,
) -> String {
    match def.key {
        "elv" => {
            let el = clean_selector(element);
            if el.is_empty() {
                return "elige un elemento".to_string();
            }
            match riven_element_ranges(class, el) {
                Some(r) => {
                    let mut s = format_ranges(&r, def.unit, include_unit);
                    if is_combined_element(el) {
                        s.push_str(" · spliced");
                    }
                    s
                }
                None => "elemento no válido".to_string(),
            }
        }
        "facv" => {
            let fac = clean_selector(faction);
            if fac.is_empty() {
                return "elige una facción".to_string();
            }
            let s = format_ranges(&riven_faction_ranges(), def.unit, include_unit);
            let mut out = format!("{s} (×1.36 a ×1.74 / ×0.55 a ×0.76)");
            if is_spliced_faction(fac) {
                out.push_str(" · spliced");
            }
            out
        }
        _ => match riven_ranges(class, def.key) {
            Some(r) => format_ranges(&r, def.unit, include_unit),
            None => format!("no disponible para la clase {}", class.label()),
        },
    }
}

/// User-facing field label, with class-specific naming for shared stats.
pub fn riven_stat_display_label(class: RivenClass, def: &RivenStatDef) -> String {
    match (class, def.key) {
        (RivenClass::Melee, "dmg") => "Daño melee %".to_string(),
        (RivenClass::Melee, "cc") => "Prob. crítico (x2 Heavy) %".to_string(),
        (RivenClass::Melee, "fr") => "Velocidad de ataque %".to_string(),
        _ => def.label_with_unit(),
    }
}

/// Riven class availability for a field in the form.
pub fn riven_stat_available(class: RivenClass, def: &RivenStatDef) -> bool {
    def.selector || riven_ranges(class, def.key).is_some()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RivenIssue {
    pub field: &'static str,
    pub message: String,
    /// `true` when the issue prevents using the Riven (missing selector, unavailable stat,
    /// non-finite value). Out-of-range values are warnings (`false`): they are kept and applied.
    pub blocking: bool,
}

fn fmt_value(v: f64, unit: &str) -> String {
    let sign = if v > 0.0 {
        "+"
    } else if v < 0.0 {
        "-"
    } else {
        ""
    };
    match unit {
        "" => format!("{sign}{}", fmt_num(v)),
        "%" => format!("{sign}{} %", fmt_num(v)),
        u => format!("{sign}{} {u}", fmt_num(v)),
    }
}

/// Validates every non-zero Riven stat against its class range and sign rules. Selector values that
/// are needed by a non-zero `elv`/`facv` must be chosen. Unavailable stats for the class are errors.
pub fn validate_riven_stats(class: RivenClass, r: &RivenStats) -> Vec<RivenIssue> {
    let mut issues: Vec<RivenIssue> = Vec::new();
    for def in RIVEN_STATS.iter() {
        let v = r.stat(def.key);
        if v == 0.0 {
            continue;
        }
        if !v.is_finite() {
            issues.push(RivenIssue {
                field: def.key,
                message: format!("{}: valor no válido.", def.label),
                blocking: true,
            });
            continue;
        }
        if def.key == "elv" {
            let el = clean_selector(&r.element);
            if el.is_empty() {
                issues.push(RivenIssue {
                    field: "elv",
                    message: "Elemento: elige un tipo de elemento para aplicar el % indicado."
                        .to_string(),
                    blocking: true,
                });
                continue;
            }
            let Some(ranges) = riven_element_ranges(class, el) else {
                issues.push(RivenIssue {
                    field: "elv",
                    message: format!("Elemento: \"{el}\" no es un elemento de Riven válido."),
                    blocking: true,
                });
                continue;
            };
            if !ranges.accepts(v) {
                let hint = riven_stat_hint(class, def, &r.element, &r.faction, true);
                issues.push(RivenIssue {
                    field: "elv",
                    message: format!(
                        "{}: {} fuera de rango para {} ({}); válido a rango máximo (8): {}.",
                        def.label,
                        fmt_value(v, def.unit),
                        el,
                        class.label(),
                        hint
                    ),
                    blocking: false,
                });
            }
            continue;
        }
        if def.key == "facv" {
            let fac = clean_selector(&r.faction);
            if fac.is_empty() {
                issues.push(RivenIssue {
                    field: "facv",
                    message: "Facción: elige una facción para aplicar el % indicado.".to_string(),
                    blocking: true,
                });
                continue;
            }
            let ranges = riven_faction_ranges();
            if !ranges.accepts(v) {
                let hint = riven_stat_hint(class, def, &r.element, &r.faction, true);
                issues.push(RivenIssue {
                    field: "facv",
                    message: format!(
                        "{}: {} fuera de rango para {}; válido a rango máximo (8): {}.",
                        def.label,
                        fmt_value(v, def.unit),
                        fac,
                        hint
                    ),
                    blocking: false,
                });
            }
            continue;
        }
        let Some(ranges) = riven_ranges(class, def.key) else {
            issues.push(RivenIssue {
                field: def.key,
                message: format!(
                    "{}: no disponible para la clase {} de Riven.",
                    def.label,
                    class.label()
                ),
                blocking: true,
            });
            continue;
        };
        if !ranges.accepts(v) {
            let hint = format_ranges(&ranges, def.unit, true);
            issues.push(RivenIssue {
                field: def.key,
                message: format!(
                    "{}: {} fuera de rango para {}; válido a rango máximo (8): {}.",
                    def.label,
                    fmt_value(v, def.unit),
                    class.label(),
                    hint
                ),
                blocking: false,
            });
        }
    }
    issues
}

impl RivenStats {
    /// Clears stats that cannot appear on the given Riven class (e.g. Multishot after switching
    /// from a rifle to melee). Returns true when a stat was cleared.
    pub fn retain_class(&mut self, class: RivenClass) -> bool {
        let mut changed = false;
        for def in RIVEN_STATS.iter() {
            if def.selector {
                continue;
            }
            if riven_ranges(class, def.key).is_none() && self.stat(def.key) != 0.0 {
                self.set_stat(def.key, 0.0);
                changed = true;
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_stat_has_metadata_and_at_least_one_class() {
        assert_eq!(RIVEN_STATS.len(), 36);
        for def in RIVEN_STATS.iter() {
            let mut any = def.selector;
            for class in RivenClass::ALL {
                if riven_ranges(class, def.key).is_some() {
                    any = true;
                    let r = riven_ranges(class, def.key).unwrap();
                    assert!(r.bonus.is_some() || r.malus.is_some());
                }
            }
            assert!(any, "stat {} has no class", def.key);
            assert!(riven_stat_def(def.key).is_some());
        }
    }

    #[test]
    fn range_tables_match_known_wiki_values() {
        // Spot-check several classes/stats against the wiki overview table.
        let rifle_dmg = riven_ranges(RivenClass::Rifle, "dmg").unwrap();
        assert_eq!(rifle_dmg.bonus, Some((133.6, 269.5)));
        assert_eq!(rifle_dmg.malus, Some((-163.3, -88.2)));
        assert!(rifle_dmg.accepts(133.6) && rifle_dmg.accepts(269.5));
        assert!(rifle_dmg.accepts(-88.2) && rifle_dmg.accepts(-163.3));
        assert!(!rifle_dmg.accepts(270.0) && !rifle_dmg.accepts(-200.0));

        let shotgun_ms = riven_ranges(RivenClass::Shotgun, "ms").unwrap();
        assert_eq!(shotgun_ms.bonus, Some((97.0, 195.5)));
        assert!(!shotgun_ms.accepts(80.0));
        assert!(shotgun_ms.accepts(120.0));

        assert!(riven_ranges(RivenClass::Melee, "ms").is_none());
        assert!(riven_ranges(RivenClass::Archgun, "proj_speed").is_none());
        assert!(riven_ranges(RivenClass::Archgun, "reload_holstered").is_none());
        assert!(riven_ranges(RivenClass::Pistol, "reload_holstered").is_some());

        let recoil = riven_ranges(RivenClass::Rifle, "recoil").unwrap();
        assert!(recoil.accepts(-147.0) && recoil.accepts(-72.9));
        assert!(recoil.accepts(48.1) && recoil.accepts(89.1));
        assert!(!recoil.accepts(0.0) && !recoil.accepts(-60.0) && !recoil.accepts(100.0));

        let combo = riven_ranges(RivenClass::Melee, "combo_gain_chance").unwrap();
        assert!(combo.accepts(-103.8) && combo.accepts(-56.1));
        assert!(!combo.accepts(56.1));

        let fac = riven_faction_ranges();
        assert!(fac.accepts(36.0) && fac.accepts(74.0));
        assert!(fac.accepts(-45.0) && fac.accepts(-24.0));
        assert!(!fac.accepts(30.0) && !fac.accepts(-50.0));

        let combined = riven_element_ranges(RivenClass::Archgun, "Viral").unwrap();
        assert_eq!(combined.bonus, Some((72.9, 147.0)));
        let basic = riven_element_ranges(RivenClass::Archgun, "Heat").unwrap();
        assert_eq!(basic.bonus, Some((97.0, 195.5)));
        assert!(riven_element_ranges(RivenClass::Rifle, "Tau").is_none());
    }
}
