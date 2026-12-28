//! Everything the map calls things.

use super::Map;

pub const HEADS: [&str; 26] = [
    "Ald", "Ash", "Bram", "Cald", "Dun", "Elm", "Fair", "Gren", "Hal", "Kes", "Lang", "Mar", "Nor",
    "Oak", "Pen", "Rav", "Stan", "Thorn", "Wey", "Wil", "Crow", "Ember", "Fen", "Harl", "Mill",
    "Sel",
];
pub const TAILS: [&str; 14] = [
    "ford", "by", "ham", "ton", "wick", "stead", "bury", "den", "mere", "holt", "combe", "well",
    "field", "worth",
];
const RIVER_TAILS: [&str; 5] = ["en", "a", "er", "ow", "el"];
pub const SHIPS: [&str; 9] = [
    "Mary Anne",
    "Providence",
    "Sea Hart",
    "Endeavour",
    "Constance",
    "Black Swan",
    "Good Intent",
    "Falcon",
    "Margaret",
];
pub const WARLORDS: [&str; 8] = [
    "Grushnak",
    "Uzgash",
    "Mokrul",
    "Snagur",
    "Borzag",
    "Ghul the Lame",
    "Varkuk",
    "Three-Tooth",
];
pub const DRAGONS: [&str; 4] = ["Skarn", "Old Cinder", "Vhaskaryn", "the Red Widow"];
pub const RANKS: [&str; 5] = ["Kingdom", "Duchy", "Principality", "March", "Earldom"];
pub const DOMAINS: [&str; 5] = ["mar", "land", "reach", "gard", "vale"];

pub const MONTHS: [&str; 12] = [
    "Deepwinter",
    "Thawmonth",
    "Seedtide",
    "Rainmoot",
    "Blossomtide",
    "Highsun",
    "Goldentide",
    "Harvestmoot",
    "Leaffall",
    "Mistmonth",
    "Frostfall",
    "Longnight",
];

/// What a map reckons its years from.
#[derive(Clone, Copy)]
pub struct Calendar {
    pub age: &'static str,
    pub short: &'static str,
}

const fn calendar(age: &'static str, short: &'static str) -> Calendar {
    Calendar { age, short }
}

pub const CALENDARS: [Calendar; 6] = [
    calendar("of the Third Age", "T.A."),
    calendar("since the Sundering", "S.S."),
    calendar("of the Iron Crown", "I.C."),
    calendar("after the Dragonfall", "A.D.F."),
    calendar("of the Elder Reckoning", "E.R."),
    calendar("since the Long Night", "L.N."),
];

impl Map {
    /// A town name that this map has not used.
    pub(super) fn town_name(&mut self) -> String {
        for _ in 0..40 {
            let name = format!("{}{}", self.rng.pick(&HEADS), self.rng.pick(&TAILS));
            if self.used.insert(name.clone()) {
                return name;
            }
        }
        "Newton".to_string()
    }

    pub(super) fn river_name(&mut self) -> String {
        for _ in 0..40 {
            let name = format!(
                "R. {}{}",
                self.rng.pick(&HEADS),
                self.rng.pick(&RIVER_TAILS)
            );
            if self.used.insert(name.clone()) {
                return name;
            }
        }
        "R. Long".to_string()
    }
}
