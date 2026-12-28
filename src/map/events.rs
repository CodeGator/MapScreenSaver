//! The things slow enough to watch: orcs on the march, a dragon, a ship at sea.

use super::land::{Point, Queue, chaikin, point};
use super::names::{DRAGONS, SHIPS, WARLORDS};
use super::{Event, EventKind, Map, MarkKind};

/// How long the outcome stays up before the years resume.
const OUTCOME: f64 = 6.0;

impl Map {
    pub(super) fn conflicts(&mut self) {
        // No more than one slow spell every minute and a half or so.
        if self.year >= self.next_event && self.focus.is_none() {
            let roll = self.rng.next();
            let monsters = self.rules.monsters;
            let began = (roll < 0.35 && self.start_voyage())
                || if monsters <= 0.0 {
                    self.start_voyage()
                } else if roll < 0.35 + 0.45 {
                    self.start_invasion()
                } else {
                    self.start_dragon()
                };
            if began {
                // More often if orcs and dragons are asked for often, less if rarely.
                let wait = self.rng.between(70.0, 110.0) / monsters.clamp(0.5, 1.6).max(0.5);
                self.next_event = self.year + wait as i32;
            }
        }
        if self.rng.next() < 0.004 {
            self.plague();
        }
    }

    fn begin(&mut self, event: Event) {
        self.last_news = self.year;
        self.notes.clear();
        self.focus = Some(event);
    }

    /// Orcs come down out of the hills, or in from beyond the edge of the sheet.
    fn start_invasion(&mut self) -> bool {
        let targets = self.living();
        if targets.len() < 3 {
            return false;
        }
        let u = self.unit;
        let grid = self.land.grid;
        for tries in 0..60 {
            let id = *self.rng.pick(&targets);
            let Some((there, name)) = self.town(id).map(|t| (t.at, t.name.clone())) else {
                continue;
            };
            let i = self.rng.below(grid.len());
            let from = grid.center(i);
            let edge = from.x < u * 12.0
                || from.x > self.width - u * 12.0
                || from.y < u * 12.0
                || from.y > self.height - u * 12.0;
            if self.land.sea[i]
                || !self.free(from)
                || (self.land.elevation[i] < 0.42 && !(edge && tries > 30))
                || there.distance(from) < u * 30.0
            {
                continue;
            }
            let Some((_, path)) = self.route(from, there, &[], &self.woods) else {
                continue;
            };
            let chief = self.rng.pick(&WARLORDS).to_string();
            self.begin(Event {
                title: format!("The host of {chief} marches upon {name}"),
                kind: EventKind::Orcs { chief },
                path,
                town: id,
                result: String::new(),
                elapsed: 0.0,
                seconds: 20.0,
                stop: 1.0,
                month: 2,
                months: 5,
                done: None,
            });
            return true;
        }
        false
    }

    fn start_dragon(&mut self) -> bool {
        let targets = self.living();
        let mut lair = self
            .marks
            .iter()
            .find(|m| m.kind == MarkKind::Lair)
            .map(|m| (m.at, m.label.clone()));
        if lair.is_none() {
            let Some(p) = self.spot(|m, i| !m.land.sea[i] && m.land.elevation[i] > 0.42) else {
                return false;
            };
            let label = format!("Lair of {}", self.rng.pick(&DRAGONS));
            self.mark(MarkKind::Lair, p, label.clone());
            self.note("Something stirs beneath the mountains.".to_string());
            lair = Some((p, label));
        }
        let Some((from, label)) = lair else {
            return false;
        };
        if targets.is_empty() {
            return false;
        }
        let id = *self.rng.pick(&targets);
        let Some((there, town)) = self.town(id).map(|t| (t.at, t.name.clone())) else {
            return false;
        };
        let bend = point(
            (from.x + there.x) / 2.0 - (there.y - from.y) * 0.25,
            (from.y + there.y) / 2.0 + (there.x - from.x) * 0.25,
        );
        let path = (0..=60)
            .map(|k| {
                let s = k as f32 / 60.0;
                let q = 1.0 - s;
                point(
                    q * q * from.x + 2.0 * q * s * bend.x + s * s * there.x,
                    q * q * from.y + 2.0 * q * s * bend.y + s * s * there.y,
                )
            })
            .collect();
        let name = label.trim_start_matches("Lair of ").to_string();
        self.begin(Event {
            title: format!("The dragon {name} takes wing toward {town}"),
            kind: EventKind::Dragon { name },
            path,
            town: id,
            result: String::new(),
            elapsed: 0.0,
            seconds: 13.0,
            stop: 1.0,
            month: 6,
            months: 2,
            done: None,
        });
        true
    }

    /// The open water just off a town, if it is on the coast.
    fn harbor(&self, at: Point) -> Option<usize> {
        let grid = self.land.grid;
        (0..grid.len())
            .filter(|&i| self.land.sea[i])
            .map(|i| (grid.center(i).distance(at), i))
            .filter(|&(d, _)| d < self.unit * 5.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, i)| i)
    }

    fn sea_route(&self, from: usize, to: usize) -> Option<Vec<Point>> {
        let grid = self.land.grid;
        let n = grid.len();
        let mut cost = vec![f64::MAX; n];
        let mut back = vec![None; n];
        let mut queue = Queue::default();
        cost[from] = 0.0;
        queue.push(0.0, from);
        while let Some((d, i)) = queue.pop() {
            if i == to {
                break;
            }
            if d > cost[i] {
                continue;
            }
            grid.around(i, |j, w| {
                if !self.land.sea[j] {
                    return;
                }
                let near_shore = if self.land.offshore[j] < 3.0 {
                    3.0
                } else {
                    1.0
                };
                let covered = self.covered(grid.center(j), self.unit);
                let total = d + w * (near_shore + if covered { 40.0 } else { 0.0 });
                if total < cost[j] {
                    cost[j] = total;
                    back[j] = Some(i);
                    queue.push(total, j);
                }
            });
        }
        back[to]?;
        let mut cells = vec![to];
        while let Some(previous) = back[cells[cells.len() - 1]] {
            cells.push(previous);
        }
        cells.reverse();
        let last = cells.len() - 1;
        let path = cells
            .iter()
            .enumerate()
            .filter(|(k, _)| k % 3 == 0 || *k == last)
            .map(|(_, &i)| grid.center(i))
            .collect();
        Some(chaikin(path, 3))
    }

    /// A ship puts out from a coastal town, for another or for lands off the sheet.
    fn start_voyage(&mut self) -> bool {
        let ports: Vec<(u32, Point, usize)> = self
            .towns
            .iter()
            .filter(|t| t.dead.is_none())
            .filter_map(|t| self.harbor(t.at).map(|i| (t.id, t.at, i)))
            .collect();
        if ports.is_empty() {
            return false;
        }
        let u = self.unit;
        let grid = self.land.grid;
        let offing: Vec<usize> = (0..grid.len())
            .step_by(3)
            .filter(|&i| {
                let p = grid.center(i);
                self.land.sea[i]
                    && (p.x < u * 3.0
                        || p.x > self.width - u * 3.0
                        || p.y < u * 3.0
                        || p.y > self.height - u * 3.0)
            })
            .collect();
        for _ in 0..12 {
            let (id, at, start) = *self.rng.pick(&ports);
            let others: Vec<(u32, usize)> = ports
                .iter()
                .filter(|p| p.0 != id && p.1.distance(at) > u * 30.0)
                .map(|p| (p.0, p.2))
                .collect();
            let to_port = !others.is_empty() && (self.rng.next() < 0.6 || offing.is_empty());
            let (destination, end) = if to_port {
                let (other, cell) = *self.rng.pick(&others);
                (Some(other), cell)
            } else if !offing.is_empty() {
                (None, *self.rng.pick(&offing))
            } else {
                continue;
            };
            let Some(path) = self.sea_route(start, end) else {
                continue;
            };
            if path.len() < 40 {
                continue;
            }
            let ship = self.rng.pick(&SHIPS).to_string();
            let lost = self.rng.next() < 0.25;
            let from = self.town(id).map_or_else(String::new, |t| t.name.clone());
            let bound = destination
                .and_then(|d| self.town(d))
                .map_or_else(|| "distant lands".to_string(), |t| t.name.clone());
            let stop = if lost {
                f64::from(self.rng.between(0.4, 0.8))
            } else {
                1.0
            };
            self.begin(Event {
                title: format!("The {ship} sets sail from {from} for {bound}"),
                seconds: (path.len() as f64 / 12.0).clamp(14.0, 24.0),
                kind: EventKind::Voyage {
                    ship,
                    destination,
                    lost,
                },
                path,
                town: id,
                result: String::new(),
                elapsed: 0.0,
                stop,
                month: 3,
                months: 4,
                done: None,
            });
            return true;
        }
        false
    }

    /// Decides how the event in hand comes out.
    pub(super) fn finish(&mut self) {
        let Some(mut event) = self.focus.take() else {
            return;
        };
        event.done = Some(self.clock);
        self.notes.clear();
        self.settle(&event);
        let stamp = self.stamp();
        event.result = self
            .notes
            .last()
            .and_then(|n| n.text.strip_prefix(&stamp))
            .unwrap_or(&event.title)
            .to_string();
        self.notes.clear();
        self.focus = Some(event);
    }

    fn settle(&mut self, event: &Event) {
        let year = self.year;
        if let EventKind::Voyage {
            ship,
            destination,
            lost,
        } = &event.kind
        {
            let reached = (event.path.len() as f64 * event.stop).ceil() as usize;
            let p = event.path[reached.clamp(1, event.path.len()) - 1];
            if *lost {
                self.mark(MarkKind::Wreck, p, format!("Wreck of the {ship}, {year}"));
                self.note(format!("The {ship} founders, and is lost with all hands."));
            } else if let Some(port) = destination.and_then(|d| self.town(d)) {
                let (id, name, size) = (port.id, port.name.clone(), port.size);
                if size < 3 && self.rng.next() < 0.5 {
                    let now = self.clock;
                    if let Some(town) = self.town_mut(id) {
                        town.size += 1;
                        town.inked = now;
                    }
                }
                self.note(format!("The {ship} makes port at {name}."));
            } else {
                self.note(format!("The {ship} passes beyond the edge of the map."));
            }
            return;
        }

        let Some((id, name, at, size, dead)) = self
            .town(event.town)
            .map(|t| (t.id, t.name.clone(), t.at, t.size, t.dead.is_some()))
        else {
            self.note("The raiders find nothing but empty fields.".to_string());
            return;
        };
        if dead {
            self.note(format!("The raiders find {name} already empty."));
            return;
        }
        let end = event.path[event.path.len().saturating_sub(14)];
        match &event.kind {
            EventKind::Dragon { name: beast } => {
                self.clear_around(at, self.unit * 8.0);
                self.ruin(id, 2);
                self.mark(MarkKind::Fire, end, format!("Burning of {name}, {year}"));
                self.note(format!("{name} is burned by {beast}."));
            }
            EventKind::Orcs { chief } => {
                if self.rng.next() < 0.25 + f32::from(size) * 0.14 {
                    self.mark(MarkKind::Battle, end, format!("Orcs routed, {year}"));
                    self.note(format!("{chief} is routed before the walls of {name}!"));
                    let u = self.unit;
                    let fortified = self
                        .marks
                        .iter()
                        .any(|m| m.kind == MarkKind::Fort && m.at.distance(at) < u * 14.0);
                    if !fortified
                        && let Some(p) = self.spot(|m, i| {
                            !m.land.sea[i]
                                && !m.wet[i]
                                && m.land.grid.center(i).distance(at) < u * 14.0
                        })
                    {
                        self.mark(MarkKind::Fort, p, format!("Fort {name}"));
                    }
                } else {
                    let mut loss = 1 + u8::from(self.rng.next() < 0.4);
                    // Most villages rebuild.
                    if size <= loss && self.rng.next() < 0.65 {
                        loss = size - 1;
                        self.clear_around(at, self.unit * 2.0);
                    }
                    let emptied = self.ruin(id, loss);
                    self.mark(MarkKind::Battle, end, format!("Sack of {name}, {year}"));
                    self.note(if emptied {
                        format!("{name} is put to the torch and left empty.")
                    } else {
                        format!("{name} is sacked by the orcs.")
                    });
                }
            }
            EventKind::Voyage { .. } => {}
        }
    }

    /// Runs the event, holds on its outcome for a moment, then lets the years flow again.
    pub(super) fn step_focus(&mut self, seconds: f64) {
        let Some(event) = &mut self.focus else { return };
        event.elapsed += seconds;
        let arrives = event.seconds * event.stop;
        let (elapsed, done) = (event.elapsed, event.done.is_some());
        if !done && elapsed >= arrives {
            self.finish();
        }
        if self
            .focus
            .as_ref()
            .is_some_and(|e| e.done.is_some() && e.elapsed >= arrives + OUTCOME)
            && let Some(event) = self.focus.take()
        {
            self.past.push(event);
            self.last_news = self.year;
        }
    }

    fn plague(&mut self) {
        let towns: Vec<u32> = self
            .towns
            .iter()
            .filter(|t| t.dead.is_none() && t.size > 1)
            .map(|t| t.id)
            .collect();
        if towns.is_empty() {
            return;
        }
        let id = *self.rng.pick(&towns);
        let Some((at, name)) = self.town(id).map(|t| (t.at, t.name.clone())) else {
            return;
        };
        self.ruin(id, 1);
        let p = point(at.x - self.unit * 4.0, at.y - self.unit * 3.0);
        self.mark(MarkKind::Plague, p, format!("Plague, {}", self.year));
        self.note(format!("A pestilence visits {name}."));
    }
}
