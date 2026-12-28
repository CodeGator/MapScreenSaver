//! The Long Night: on some worlds the sun fails for a time, and everything freezes.

use super::{Map, YEARS};

/// How long the dark takes to fall, how long it lasts and how long the thaw takes, in seconds.
const FALL: f64 = 30.0;
const DEEP: f64 = 30.0;
const THAW: f64 = 25.0;
/// The years crawl while it is night.
pub(super) const CRAWL: f64 = 0.3;

/// Where the night has got to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Falling,
    Deep,
    Thawing,
}

#[derive(Default)]
pub(super) struct Night {
    /// The year it is to come, if it is to come to this world at all.
    due: Option<i32>,
    /// Seconds since it began, while it lasts.
    elapsed: Option<f64>,
}

impl Night {
    /// Whether, and when, this world will see one. A world that reckons its years from the last
    /// is the likelier to see another.
    pub(super) fn foretell(
        chance: f32,
        when: f32,
        year: i32,
        rules: &super::Rules,
        since: bool,
    ) -> Self {
        let odds = if since { 0.5 } else { 0.22 };
        // Somewhere in the first half of the map's life, so that the thaw is seen too.
        let years = rules.life * YEARS * f64::from(rules.pace);
        let wait = years * f64::from(0.15 + when * 0.35);
        Self {
            due: (chance < odds).then(|| year + wait as i32),
            elapsed: None,
        }
    }
}

impl Map {
    /// Brings the night on in a few seconds, whatever was foretold. For looking at it.
    pub fn summon_night(&mut self) {
        self.night.due = Some(self.year + 6);
    }

    /// Which part of the night this is, if it is night.
    pub fn night(&self) -> Option<Phase> {
        self.night.elapsed.map(|t| {
            if t < FALL {
                Phase::Falling
            } else if t < FALL + DEEP {
                Phase::Deep
            } else {
                Phase::Thawing
            }
        })
    }

    /// How deep the night and the cold are, from 0 to 1.
    pub fn cold(&self) -> f32 {
        let Some(t) = self.night.elapsed else {
            return 0.0;
        };
        let level = (t / FALL).min((FALL + DEEP + THAW - t) / THAW);
        let level = level.clamp(0.0, 1.0) as f32;
        level * level * (3.0 - 2.0 * level)
    }

    /// Moves the night on, starting it when its year has come and nothing else is afoot.
    pub(super) fn step_night(&mut self, seconds: f64) {
        match &mut self.night.elapsed {
            Some(t) => {
                *t += seconds;
                if *t >= FALL + DEEP + THAW {
                    self.night.elapsed = None;
                    self.last_news = self.year;
                    self.next_event = self.next_event.max(self.year + 25);
                    self.note("The sun returns, and the ice gives way.".to_string());
                }
            }
            None => {
                if self.focus.is_none() && self.night.due.is_some_and(|y| self.year >= y) {
                    self.night.due = None;
                    self.night.elapsed = Some(0.0);
                    self.notes.clear();
                    self.note("The days grow short.".to_string());
                }
            }
        }
    }

    /// A year of the night: nothing is built or grows, and the cold takes its toll.
    pub(super) fn winter(&mut self) {
        let living = self.living();
        if self.night() != Some(Phase::Thawing) && living.len() > 3 && self.rng.next() < 0.3 {
            let id = *self.rng.pick(&living);
            let Some(name) = self.town(id).map(|t| t.name.clone()) else {
                return;
            };
            if self.ruin(id, 1) {
                self.note(format!("{name} is lost to the cold."));
            } else {
                self.note(format!("Hunger stalks {name}."));
            }
        } else if self.rng.next() < 0.25 {
            let text = match self.night() {
                Some(Phase::Thawing) => "A pale light is seen in the east.",
                _ => *self.rng.pick(&[
                    "The rivers are stopped with ice.",
                    "Wolves come down from the hills.",
                    "The sea freezes along the shore.",
                    "Fires are kept burning day and night.",
                    "The harvest fails.",
                ]),
            };
            self.note(text.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Rules;

    #[test]
    fn the_night_falls_and_passes() {
        let rules = Rules {
            pace: 1.0,
            monsters: 1.0,
            life: 900.0,
        };
        let mut map = Map::new(rules, 16.0 / 9.0, 4, 0);
        map.summon_night();
        let (mut deepest, mut seen) = (0.0_f32, false);
        for _ in 0..3000 {
            map.step(0.1);
            deepest = deepest.max(map.cold());
            seen |= map.night().is_some();
        }
        assert!(seen && deepest > 0.99);
        assert_eq!(map.night(), None);
        assert_eq!(map.cold(), 0.0);
        assert!(map.towns.iter().filter(|t| t.dead.is_none()).count() >= 3);
    }

    #[test]
    fn only_some_worlds_see_it() {
        let rules = Rules {
            pace: 1.0,
            monsters: 1.0,
            life: 900.0,
        };
        let destined = (0..100)
            .filter(|n| {
                Night::foretell(*n as f32 / 100.0, 0.5, 1400, &rules, false)
                    .due
                    .is_some()
            })
            .count();
        assert_eq!(destined, 22);
    }
}
