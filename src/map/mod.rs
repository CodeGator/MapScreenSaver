//! The living map: one country, its history, and the clock that moves it on.

mod events;
mod history;
mod land;
mod names;
mod night;
mod paint;
mod realms;
mod text;

pub use night::Phase;
pub use paint::Painter;

use land::{Grid, Land, Noise, Point, Rng, point};
use names::{CALENDARS, Calendar};

/// How long a new map takes to fade in, and an old one to fade out.
const FADE: f64 = 4.0;
/// How long the screen is black between two maps.
const DARK: f64 = 2.0;
/// Years that pass in a second, at the middle pace.
const YEARS: f64 = 0.8;
/// Years of history a map already has when it appears.
const HISTORY: i32 = 130;
/// The height of every map, in its own units. Screens differ only in how finely it is drawn.
pub const HEIGHT: f32 = 900.0;

/// What the settings ask of the map.
#[derive(Clone, Copy)]
pub struct Rules {
    /// Multiplies how fast everything happens.
    pub pace: f32,
    /// How often orcs and dragons trouble the land: 0 for never, 1 as usual.
    pub monsters: f32,
    /// How long each map lasts, in seconds.
    pub life: f64,
}

/// A rectangle on the map.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Area {
    pub fn around(center: Point, w: f32, h: f32) -> Self {
        Self {
            x: center.x - w / 2.0,
            y: center.y - h / 2.0,
            w,
            h,
        }
    }

    pub fn overlaps(&self, other: &Area) -> bool {
        self.x < other.x + other.w
            && other.x < self.x + self.w
            && self.y < other.y + other.h
            && other.y < self.y + self.h
    }

    /// Whether `p` is inside, with `margin` to spare on each side.
    pub fn holds(&self, p: Point, margin: f32) -> bool {
        p.x > self.x - margin
            && p.x < self.x + self.w + margin
            && p.y > self.y - margin
            && p.y < self.y + self.h + margin
    }
}

pub struct River {
    pub path: Vec<Point>,
    pub name: String,
}

pub struct Town {
    pub id: u32,
    pub at: Point,
    pub name: String,
    /// What it was called before it was last abandoned.
    pub former: Option<String>,
    /// From a hamlet, 1, to a city, 4.
    pub size: u8,
    /// The year it was abandoned, if it is.
    pub dead: Option<i32>,
    /// When it was last drawn anew, on the map's clock.
    pub inked: f64,
}

pub struct Road {
    pub cells: Vec<usize>,
    pub path: Vec<Point>,
    pub from: u32,
    pub to: u32,
    /// When it fell out of use, on the map's clock.
    pub gone: Option<f64>,
    pub inked: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Wreck,
    Battle,
    Light,
    Mill,
    Stones,
    Serpent,
    Lair,
    Fire,
    Plague,
    Fort,
}

pub struct Mark {
    pub kind: MarkKind,
    pub at: Point,
    pub label: String,
    pub year: i32,
    pub inked: f64,
}

/// An old river bed, dotted in while it fades.
pub struct Ghost {
    pub path: Vec<Point>,
    pub born: f64,
}

pub struct Note {
    pub text: String,
    pub born: f64,
}

pub struct Realm {
    pub name: String,
    /// The capital, by the town's id.
    pub seat: u32,
    pub tint: usize,
    pub power: f64,
    /// Places where its name could be lettered, the most central first.
    pub spots: Vec<Point>,
}

pub enum EventKind {
    Orcs {
        chief: String,
    },
    Dragon {
        name: String,
    },
    Voyage {
        ship: String,
        destination: Option<u32>,
        lost: bool,
    },
}

/// Something that happens slowly enough to watch, while the years stand still.
pub struct Event {
    pub kind: EventKind,
    pub path: Vec<Point>,
    /// The town it set out for, or from.
    pub town: u32,
    pub title: String,
    pub result: String,
    pub elapsed: f64,
    pub seconds: f64,
    /// The share of the path it gets along.
    pub stop: f64,
    pub month: usize,
    pub months: usize,
    /// When it was settled, on the map's clock.
    pub done: Option<f64>,
}

impl Event {
    /// How far along its path it has come, from 0 to 1.
    pub fn along(&self) -> f32 {
        if self.done.is_some() {
            self.stop as f32
        } else {
            (self.elapsed / self.seconds).min(self.stop) as f32
        }
    }

    pub fn month(&self) -> &'static str {
        let gone = (self.elapsed / self.seconds).min(self.stop);
        let month = self.month + (self.months as f64 * gone) as usize;
        names::MONTHS[month.min(names::MONTHS.len() - 1)]
    }
}

pub struct Map {
    pub rules: Rules,
    rng: Rng,
    pub width: f32,
    pub height: f32,
    /// The size of one small thing on the map; everything drawn is measured in it.
    pub unit: f32,
    pub land: Land,
    woods: Noise,
    pub forest: Vec<bool>,
    wet: Vec<bool>,
    pub rivers: Vec<River>,
    pub towns: Vec<Town>,
    pub roads: Vec<Road>,
    pub marks: Vec<Mark>,
    pub ghosts: Vec<Ghost>,
    pub notes: Vec<Note>,
    pub realms: Vec<Realm>,
    /// Which realm holds each cell.
    pub owner: Vec<Option<u8>>,
    pub focus: Option<Event>,
    /// Events that are over, whose tracks are fading.
    pub past: Vec<Event>,
    pub year: i32,
    pub calendar: Calendar,
    pub county: String,
    /// The title block, and the compass once it has been placed.
    pub title: Area,
    pub rose: Point,
    night: night::Night,
    used: std::collections::HashSet<String>,
    next_id: u32,
    next_road: i32,
    next_river: i32,
    next_event: i32,
    next_realm: i32,
    last_news: i32,
    /// Seconds since this map was begun, never going back.
    pub clock: f64,
    /// Seconds this map has been on show.
    pub age: f64,
    /// The part of the current year that has passed.
    pub owed: f64,
    /// Counts up when the woods change, so that they are drawn again.
    pub woods_drawn: u64,
    /// Likewise for the borders, and when they last changed.
    pub borders_drawn: u64,
    pub repainted: f64,
    /// The corner the title block is in.
    corner: usize,
}

impl Map {
    /// A new country for a screen that is `aspect` times as wide as it is high.
    pub fn new(rules: Rules, aspect: f32, seed: u32, corner: usize) -> Self {
        let mut rng = Rng(seed);
        let height = HEIGHT;
        let width = HEIGHT * aspect.clamp(0.4, 4.0);
        let unit = (width / 160.0).min(height / 90.0).max(5.0);
        let cell = unit * 0.75;
        let grid = Grid {
            cols: (width / cell).ceil() as usize,
            rows: (height / cell).ceil() as usize,
            cell,
        };

        let calendar = *rng.pick(&CALENDARS);
        let county = format!(
            "THE LANDS OF {}MERE",
            rng.pick(&names::HEADS).to_uppercase()
        );
        let (w, h) = (unit * 34.0, unit * 16.0);
        let title = Area {
            x: if corner % 2 == 1 {
                width - w - unit * 3.0
            } else {
                unit * 3.0
            },
            y: if corner > 1 {
                height - h - unit * 6.0
            } else {
                unit * 3.0
            },
            w,
            h,
        };
        let land = Land::new(grid, width, height, &mut rng);
        let woods = Noise::new(&mut rng);
        let apart = width.min(height) * 0.28;
        let courses = land.rivers(apart);
        let year = 1400 + rng.below(60) as i32 - HISTORY;

        let mut map = Self {
            rules,
            width,
            height,
            unit,
            woods,
            forest: vec![false; grid.len()],
            wet: vec![false; grid.len()],
            rivers: Vec::new(),
            towns: Vec::new(),
            roads: Vec::new(),
            marks: Vec::new(),
            ghosts: Vec::new(),
            notes: Vec::new(),
            realms: Vec::new(),
            owner: vec![None; grid.len()],
            focus: None,
            past: Vec::new(),
            year,
            calendar,
            county,
            title,
            rose: point(width / 2.0, height / 2.0),
            night: Default::default(),
            used: Default::default(),
            next_id: 0,
            next_road: year + 30,
            next_river: year + 20,
            next_event: year + 100,
            next_realm: i32::MAX,
            last_news: year,
            clock: 0.0,
            age: 0.0,
            owed: 0.0,
            woods_drawn: 0,
            borders_drawn: 0,
            repainted: -1e9,
            corner,
            land,
            rng,
        };
        map.place_rose();
        for path in courses {
            let name = map.river_name();
            map.rivers.push(River { path, name });
        }
        map.mark_wet();
        map.seed_forest();
        map.grow_a_past();
        let (chance, when) = (map.rng.next(), map.rng.next());
        let since = map.calendar.age.contains("Long Night");
        map.night = night::Night::foretell(chance, when, map.year, &map.rules, since);
        map
    }

    /// The history a map already has when it is first seen.
    fn grow_a_past(&mut self) {
        // Long enough ago that nothing is still being drawn or fading.
        self.clock = -1e6;
        for _ in 0..HISTORY {
            self.advance();
            if self.focus.is_some() {
                self.finish();
                self.focus = None;
            }
        }
        self.clock = 0.0;
        self.notes.clear();
        self.ghosts.clear();
        self.past.clear();
        self.roads.retain(|r| r.gone.is_none());
        // The first changes come soon after the map appears.
        self.next_road = self.year + 12;
        self.next_river = self.year + 28;
        self.next_event = self.year + 14;
        self.found_realms();
        self.next_realm = self.year + 18;
    }

    /// Whether this map has had its time and a new one is due.
    pub fn over(&self) -> bool {
        self.age >= self.rules.life + DARK
    }

    /// The corner for the next map's title block: never this one's.
    pub fn next_corner(&mut self) -> usize {
        (self.corner + 1 + self.rng.below(3)) % 4
    }

    /// How bright the map is as it comes and goes, from 0 to 1.
    pub fn shown(&self) -> f32 {
        (self.age / FADE)
            .min((self.rules.life - self.age) / FADE)
            .clamp(0.0, 1.0) as f32
    }

    /// Moves time on by `seconds`.
    pub fn step(&mut self, seconds: f64) {
        let pace = f64::from(self.rules.pace);
        self.clock += seconds;
        self.age += seconds;
        if self.focus.is_some() {
            // An event is never cut short by the map's end.
            self.age = self.age.min(self.rules.life - FADE - 0.1);
            self.step_focus(seconds * pace);
        } else if self.night().is_some() {
            // Nor is the night.
            self.age = self.age.min(self.rules.life - FADE - 0.1);
            self.owed += seconds * YEARS * pace * night::CRAWL;
        } else {
            self.owed += seconds * YEARS * pace;
        }
        self.step_night(seconds * pace);
        while self.owed >= 1.0 && self.focus.is_none() {
            self.advance();
            self.owed -= 1.0;
        }
        self.owed = self.owed.min(1.0);
        let now = self.clock;
        self.ghosts.retain(|g| now - g.born < 120.0);
        self.roads.retain(|r| r.gone.is_none_or(|g| now - g < 90.0));
        self.past.retain(|e| e.done.is_some_and(|d| now - d < 25.0));
        self.notes.retain(|n| now - n.born < 8.0);
    }

    pub fn stamp(&self) -> String {
        format!("{} {} ", self.year, self.calendar.short)
    }

    fn note(&mut self, text: String) {
        self.last_news = self.year;
        let text = self.stamp() + &text;
        self.notes.push(Note {
            text,
            born: self.clock,
        });
    }

    pub fn town(&self, id: u32) -> Option<&Town> {
        self.towns.iter().find(|t| t.id == id)
    }

    fn town_mut(&mut self, id: u32) -> Option<&mut Town> {
        self.towns.iter_mut().find(|t| t.id == id)
    }

    fn living(&self) -> Vec<u32> {
        self.towns
            .iter()
            .filter(|t| t.dead.is_none())
            .map(|t| t.id)
            .collect()
    }

    /// Whether something may be drawn at `p`: inside the border, and clear of the title and compass.
    pub fn free(&self, p: Point) -> bool {
        let u = self.unit;
        let rose = Area {
            x: self.rose.x - u * 7.0,
            y: self.rose.y - u * 8.5,
            w: u * 14.0,
            h: u * 15.5,
        };
        p.x > u * 3.0
            && p.x < self.width - u * 3.0
            && p.y > u * 3.0
            && p.y < self.height - u * 4.0
            && !self.covered(p, u * 2.0)
            && !rose.holds(p, 0.0)
    }

    /// Whether the title block is over `p`, or within `margin` of it.
    fn covered(&self, p: Point, margin: f32) -> bool {
        self.title.holds(p, margin)
    }

    /// The compass goes on the widest stretch of open water.
    fn place_rose(&mut self) {
        let u = self.unit;
        let grid = self.land.grid;
        let mut deepest = -1.0;
        for i in 0..grid.len() {
            if !self.land.sea[i] {
                continue;
            }
            let p = grid.center(i);
            let room = (self.land.offshore[i] as f32 * grid.cell)
                .min(p.x)
                .min(self.width - p.x)
                .min(p.y)
                .min(self.height - p.y);
            let t = self.title;
            let hidden = p.x > t.x - u * 8.0
                && p.x < t.x + t.w + u * 8.0
                && p.y > t.y - u * 9.0
                && p.y < t.y + t.h + u * 11.0;
            if room > deepest && !hidden {
                deepest = room;
                self.rose = p;
            }
        }
    }

    fn mark_wet(&mut self) {
        self.wet.fill(false);
        for river in &self.rivers {
            for &p in &river.path {
                if !self.land.sea_at(p) {
                    self.wet[self.land.grid.at(p)] = true;
                }
            }
        }
    }

    fn seed_forest(&mut self) {
        let grid = self.land.grid;
        let scale = 9.0 / self.width.max(self.height);
        for i in 0..grid.len() {
            let c = grid.center(i);
            self.forest[i] = !self.land.sea[i]
                && !self.wet[i]
                && self.land.elevation[i] < 0.42
                && self.woods.at(c.x * scale, c.y * scale) > 0.55;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules() -> Rules {
        Rules {
            pace: 1.0,
            monsters: 1.0,
            life: 900.0,
        }
    }

    #[test]
    fn a_map_opens_in_the_fourteen_hundreds() {
        for seed in 1..6 {
            let map = Map::new(rules(), 16.0 / 9.0, seed, 0);
            assert!((1400..1460).contains(&map.year), "{}", map.year);
        }
    }

    #[test]
    fn runs_its_whole_life_and_then_is_over() {
        for seed in 1..4 {
            let mut map = Map::new(rules(), 16.0 / 9.0, seed, 1);
            let opened = map.year;
            // An event holds the map's age, so it may last longer than its life.
            let mut steps = 0;
            while !map.over() {
                map.step(0.1);
                steps += 1;
                assert!(steps < 40_000, "the map never ends");
            }
            assert!(map.year > opened + 100);
            assert!(map.towns.iter().any(|t| t.dead.is_none()));
        }
    }

    #[test]
    fn no_monsters_when_there_are_to_be_none() {
        let calm = Rules {
            monsters: 0.0,
            ..rules()
        };
        let mut map = Map::new(calm, 16.0 / 9.0, 9, 2);
        for _ in 0..6000 {
            map.step(0.1);
            let voyage_or_nothing = map
                .focus
                .as_ref()
                .is_none_or(|e| matches!(e.kind, EventKind::Voyage { .. }));
            assert!(voyage_or_nothing);
        }
        assert!(map.marks.iter().all(|m| m.kind != MarkKind::Lair));
    }

    #[test]
    fn draws_up_tall_and_wide_screens() {
        for aspect in [0.5625, 4.0 / 3.0, 32.0 / 9.0] {
            Map::new(rules(), aspect, 5, 3).step(1.0);
        }
    }
}
