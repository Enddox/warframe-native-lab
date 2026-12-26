//! Riven per-roll-shape ranges for the stats modeled by the damage engine.
//!
//! Generated from the WARFRAME Wiki `Riven_Mods` Overview Table (revision 19 Dec 2026;
//! normalized 1.20x disposition). Interval order for `bonus` is `[+3 -1, +2 -1, +3 -0,
//! +2 -0]`; interval order for `malus` is `[+3 -1, +2 -1]`. Faction Damage is converted from
//! the wiki multiplier to the additive percentage typed in the form.

use crate::riven_stats::RivenClass;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeIntervals {
    pub bonus: [Option<(f64, f64)>; 4],
    pub malus: [Option<(f64, f64)>; 2],
}

/// Exact per-shape intervals for a modeled Riven stat and weapon class.
#[allow(unreachable_patterns)]
pub fn shape_ranges(class: RivenClass, key: &str) -> Option<ShapeIntervals> {
    match key {
        "cc" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((151.9, 185.6)),
                    Some((200.5, 245.0)),
                    Some((121.5, 148.5)),
                    Some((160.4, 196.0)),
                ],
                malus: [Some((-148.5, -121.5)), Some((-98.0, -80.2))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((151.9, 185.6)),
                    Some((200.5, 245.0)),
                    Some((121.5, 148.5)),
                    Some((160.4, 196.0)),
                ],
                malus: [Some((-148.5, -121.5)), Some((-98.0, -80.2))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((101.1, 123.6)),
                    Some((133.5, 163.2)),
                    Some((80.9, 98.9)),
                    Some((106.8, 130.5)),
                ],
                malus: [Some((-98.9, -80.9)), Some((-65.3, -53.4))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            _ => return None,
        }),
        "cd" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((121.5, 148.5)),
                    Some((160.4, 196.0)),
                    Some((97.2, 118.8)),
                    Some((128.3, 156.8)),
                ],
                malus: [Some((-118.8, -97.2)), Some((-78.4, -64.2))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((81.1, 99.1)),
                    Some((107.1, 130.8)),
                    Some((64.9, 79.3)),
                    Some((85.6, 104.7)),
                ],
                malus: [Some((-79.3, -64.9)), Some((-52.3, -42.8))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            _ => return None,
        }),
        "dmg" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((167.1, 204.2)),
                    Some((220.5, 269.5)),
                    Some((133.6, 163.3)),
                    Some((176.4, 215.6)),
                ],
                malus: [Some((-163.3, -133.6)), Some((-107.8, -88.2))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((166.8, 203.8)),
                    Some((220.1, 269.0)),
                    Some((133.4, 163.1)),
                    Some((176.1, 215.2)),
                ],
                malus: [Some((-163.1, -133.4)), Some((-107.6, -88.0))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((222.3, 271.8)),
                    Some((293.5, 358.7)),
                    Some((177.9, 217.4)),
                    Some((234.8, 287.0)),
                ],
                malus: [Some((-217.4, -177.9)), Some((-143.5, -117.4))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((101.1, 123.6)),
                    Some((133.5, 163.2)),
                    Some((80.9, 98.9)),
                    Some((106.8, 130.5)),
                ],
                malus: [Some((-98.9, -80.9)), Some((-65.3, -53.4))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((166.8, 203.8)),
                    Some((220.1, 269.0)),
                    Some((133.4, 163.1)),
                    Some((176.1, 215.2)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        "dur" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((101.2, 123.7)),
                    Some((133.6, 163.3)),
                    Some((81.0, 99.0)),
                    Some((106.9, 130.7)),
                ],
                malus: [Some((-99.0, -81.0)), Some((-65.3, -53.5))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((101.2, 123.7)),
                    Some((133.6, 163.3)),
                    Some((81.0, 99.0)),
                    Some((106.9, 130.7)),
                ],
                malus: [Some((-99.0, -81.0)), Some((-65.3, -53.5))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((101.2, 123.7)),
                    Some((133.6, 163.3)),
                    Some((81.0, 99.0)),
                    Some((106.9, 130.7)),
                ],
                malus: [Some((-99.0, -81.0)), Some((-65.3, -53.5))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((101.2, 123.7)),
                    Some((133.6, 163.3)),
                    Some((81.0, 99.0)),
                    Some((106.9, 130.7)),
                ],
                malus: [Some((-99.0, -81.0)), Some((-65.3, -53.5))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((101.2, 123.7)),
                    Some((133.6, 163.3)),
                    Some((81.0, 99.0)),
                    Some((106.9, 130.7)),
                ],
                malus: [Some((-99.0, -81.0)), Some((-65.3, -53.5))],
            },
            _ => return None,
        }),
        "elv_basic" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((121.2, 148.1)),
                    Some((160.0, 195.5)),
                    Some((97.0, 118.5)),
                    Some((128.0, 156.4)),
                ],
                malus: [None, None],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        "elv_combined" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        "facv" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((46.0, 56.0)),
                    Some((60.0, 74.0)),
                    Some((36.0, 45.0)),
                    Some((48.0, 59.0)),
                ],
                malus: [Some((-45.0, -36.0)), Some((-29.0, -24.0))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((46.0, 56.0)),
                    Some((60.0, 74.0)),
                    Some((36.0, 45.0)),
                    Some((48.0, 59.0)),
                ],
                malus: [Some((-45.0, -36.0)), Some((-29.0, -24.0))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((46.0, 56.0)),
                    Some((60.0, 74.0)),
                    Some((36.0, 45.0)),
                    Some((48.0, 59.0)),
                ],
                malus: [Some((-45.0, -36.0)), Some((-29.0, -24.0))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((46.0, 56.0)),
                    Some((60.0, 74.0)),
                    Some((36.0, 45.0)),
                    Some((48.0, 59.0)),
                ],
                malus: [Some((-45.0, -36.0)), Some((-29.0, -24.0))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((46.0, 56.0)),
                    Some((60.0, 74.0)),
                    Some((36.0, 45.0)),
                    Some((48.0, 59.0)),
                ],
                malus: [Some((-45.0, -36.0)), Some((-29.0, -24.0))],
            },
            _ => return None,
        }),
        "fr" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((60.8, 74.3)),
                    Some((80.2, 98.1)),
                    Some((48.6, 59.4)),
                    Some((64.2, 78.4)),
                ],
                malus: [Some((-59.4, -48.6)), Some((-39.2, -32.1))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((75.6, 92.4)),
                    Some((99.8, 122.0)),
                    Some((60.5, 74.0)),
                    Some((79.9, 97.6)),
                ],
                malus: [Some((-74.0, -60.5)), Some((-48.8, -39.9))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((60.8, 74.3)),
                    Some((80.2, 98.1)),
                    Some((48.6, 59.4)),
                    Some((64.2, 78.4)),
                ],
                malus: [Some((-59.4, -48.6)), Some((-39.2, -32.1))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((55.6, 67.9)),
                    Some((73.4, 89.7)),
                    Some((44.5, 54.4)),
                    Some((58.7, 71.7)),
                ],
                malus: [Some((-54.4, -44.5)), Some((-35.9, -29.3))],
            },
            _ => return None,
        }),
        "mag" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((61.1, 74.6)),
                    Some((80.6, 98.5)),
                    Some((48.8, 59.7)),
                    Some((64.5, 78.8)),
                ],
                malus: [Some((-59.7, -48.8)), Some((-39.4, -32.2))],
            },
            _ => return None,
        }),
        "ms" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((121.2, 148.1)),
                    Some((160.0, 195.5)),
                    Some((97.0, 118.5)),
                    Some((128.0, 156.4)),
                ],
                malus: [Some((-118.5, -97.0)), Some((-78.2, -64.0))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((121.2, 148.1)),
                    Some((160.0, 195.5)),
                    Some((97.0, 118.5)),
                    Some((128.0, 156.4)),
                ],
                malus: [Some((-118.5, -97.0)), Some((-78.2, -64.0))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((61.1, 74.6)),
                    Some((80.6, 98.5)),
                    Some((48.8, 59.7)),
                    Some((64.5, 78.8)),
                ],
                malus: [Some((-59.7, -48.8)), Some((-39.4, -32.2))],
            },
            _ => return None,
        }),
        "physical" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((182.2, 222.8)),
                    Some((240.6, 294.0)),
                    Some((145.8, 178.2)),
                    Some((192.5, 235.2)),
                ],
                malus: [Some((-178.2, -145.8)), Some((-117.6, -96.2))],
            },
            _ => return None,
        }),
        "rl" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((50.6, 61.9)),
                    Some((66.8, 81.7)),
                    Some((40.5, 49.5)),
                    Some((53.5, 65.3)),
                ],
                malus: [Some((-49.5, -40.5)), Some((-32.7, -26.7))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((101.1, 123.6)),
                    Some((133.5, 163.2)),
                    Some((80.9, 98.9)),
                    Some((106.8, 130.5)),
                ],
                malus: [Some((-98.9, -80.9)), Some((-65.3, -53.4))],
            },
            _ => return None,
        }),
        "sc" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((61.1, 74.6)),
                    Some((80.6, 98.5)),
                    Some((48.8, 59.7)),
                    Some((64.5, 78.8)),
                ],
                malus: [Some((-59.7, -48.8)), Some((-39.4, -32.2))],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [Some((-89.1, -72.9)), Some((-58.8, -48.1))],
            },
            _ => return None,
        }),
        "status_damage" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            RivenClass::Melee => ShapeIntervals {
                bonus: [
                    Some((91.1, 111.4)),
                    Some((120.3, 147.0)),
                    Some((72.9, 89.1)),
                    Some((96.2, 117.6)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        "weak_point_crit" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((250.6, 306.3)),
                    Some((330.8, 404.3)),
                    Some((200.5, 245.0)),
                    Some((264.6, 323.4)),
                ],
                malus: [None, None],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((250.6, 306.3)),
                    Some((330.8, 404.3)),
                    Some((200.5, 245.0)),
                    Some((264.6, 323.4)),
                ],
                malus: [None, None],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((250.6, 306.3)),
                    Some((330.8, 404.3)),
                    Some((200.5, 245.0)),
                    Some((264.6, 323.4)),
                ],
                malus: [None, None],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((250.6, 306.3)),
                    Some((330.8, 404.3)),
                    Some((200.5, 245.0)),
                    Some((264.6, 323.4)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        "weak_point_damage" => Some(match class {
            RivenClass::Rifle => ShapeIntervals {
                bonus: [
                    Some((227.8, 278.4)),
                    Some((300.7, 367.5)),
                    Some((182.3, 222.8)),
                    Some((240.6, 294.0)),
                ],
                malus: [None, None],
            },
            RivenClass::Shotgun => ShapeIntervals {
                bonus: [
                    Some((227.8, 278.4)),
                    Some((300.7, 367.5)),
                    Some((182.3, 222.8)),
                    Some((240.6, 294.0)),
                ],
                malus: [None, None],
            },
            RivenClass::Pistol => ShapeIntervals {
                bonus: [
                    Some((227.8, 278.4)),
                    Some((300.7, 367.5)),
                    Some((182.3, 222.8)),
                    Some((240.6, 294.0)),
                ],
                malus: [None, None],
            },
            RivenClass::Archgun => ShapeIntervals {
                bonus: [
                    Some((227.8, 278.4)),
                    Some((300.7, 367.5)),
                    Some((182.3, 222.8)),
                    Some((240.6, 294.0)),
                ],
                malus: [None, None],
            },
            _ => return None,
        }),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RivenShape {
    ThreeOne,
    #[default]
    TwoOne,
    ThreeZero,
    TwoZero,
}

impl RivenShape {
    pub fn bonus_index(self) -> usize {
        match self {
            Self::ThreeOne => 0,
            Self::TwoOne => 1,
            Self::ThreeZero => 2,
            Self::TwoZero => 3,
        }
    }

    pub fn malus_index(self) -> Option<usize> {
        match self {
            Self::ThreeOne => Some(0),
            Self::TwoOne => Some(1),
            Self::ThreeZero | Self::TwoZero => None,
        }
    }

    pub fn positives(self) -> usize {
        match self {
            Self::ThreeOne | Self::ThreeZero => 3,
            Self::TwoOne | Self::TwoZero => 2,
        }
    }

    pub fn has_negative(self) -> bool {
        matches!(self, Self::ThreeOne | Self::TwoOne)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ThreeOne => "+3 -1",
            Self::TwoOne => "+2 -1",
            Self::ThreeZero => "+3 -0",
            Self::TwoZero => "+2 -0",
        }
    }
}

/// Maximum (best) positive roll for a stat at the given roll shape.
pub fn shape_bonus_value(class: RivenClass, key: &str, shape: RivenShape) -> Option<f64> {
    let ranges = shape_ranges(class, key)?;
    let (_, high) = ranges.bonus[shape.bonus_index()]?;
    if high.is_finite() { Some(high) } else { None }
}

/// Best (closest to zero) and worst legal rolls for a negative trait at the given shape.
/// Both values are signed as typed in the form (normally negative).
pub fn shape_malus_values(class: RivenClass, key: &str, shape: RivenShape) -> Option<(f64, f64)> {
    let ranges = shape_ranges(class, key)?;
    let (low, high) = ranges.malus[shape.malus_index()?]?;
    Some((high, low))
}
