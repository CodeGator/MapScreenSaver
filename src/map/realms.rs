//! Kingdoms: who holds what, and how it changes hands.

use super::land::{Point, Queue};
use super::names::{DOMAINS, HEADS, RANKS, TAILS};
use super::{Map, MarkKind, Realm};

/// The number of colors there are for realms.
const TINTS: usize = 5;

impl Map {
    fn new_realm(&mut self, seat: u32) -> Option<String> {
        let tint = (0..TINTS).find(|&t| !self.realms.iter().any(|r| r.tint == t))?;
        let name = format!(
            "{} of {}{}",
            self.rng.pick(&RANKS),
            self.rng.pick(&HEADS),
            self.rng.pick(&DOMAINS)
        );
        self.realms.push(Realm {
            name: name.clone(),
            seat,
            tint,
            power: 1.0,
            spots: Vec::new(),
        });
        Some(name)
    }

    /// The town farthest from every existing capital.
    fn remote_town(&self) -> Option<u32> {
        let seats: Vec<Point> = self
            .realms
            .iter()
            .filter_map(|r| self.town(r.seat).map(|t| t.at))
            .collect();
        let gap = |p: Point| seats.iter().map(|s| s.distance(p)).fold(1e9, f32::min);
        self.towns
            .iter()
            .filter(|t| t.dead.is_none() && !self.realms.iter().any(|r| r.seat == t.id))
            .max_by(|a, b| gap(a.at).total_cmp(&gap(b.at)))
            .map(|t| t.id)
    }

    /// Each realm spreads out from its capital. Hills and rivers slow it, so borders tend to
    /// follow them.
    fn claim_land(&mut self) {
        let grid = self.land.grid;
        let n = grid.len();
        let mut owner: Vec<Option<u8>> = vec![None; n];
        let mut cost = vec![f64::MAX; n];
        let mut queue = Queue::default();
        for (k, realm) in self.realms.iter().enumerate() {
            if let Some(seat) = self.town(realm.seat) {
                let i = grid.at(seat.at);
                cost[i] = 0.0;
                owner[i] = Some(k as u8);
                queue.push(0.0, i);
            }
        }
        while let Some((d, i)) = queue.pop() {
            if d > cost[i] {
                continue;
            }
            let Some(k) = owner[i] else { continue };
            let power = self.realms[usize::from(k)].power;
            grid.around(i, |j, w| {
                let rough = if self.land.sea[j] {
                    3.0
                } else {
                    1.0 + f64::from((self.land.elevation[j] - 0.25).max(0.0)) * 9.0
                        + if self.wet[j] { 6.0 } else { 0.0 }
                };
                let total = d + rough * w / power;
                if total < cost[j] {
                    cost[j] = total;
                    owner[j] = Some(k);
                    queue.push(total, j);
                }
            });
        }
        self.owner = owner;
    }

    /// How much of the neighbourhood of each cell belongs to realm `k`, from 0 to 1.
    pub(super) fn hold(&self, k: usize) -> Vec<f32> {
        let grid = self.land.grid;
        let mut field: Vec<f32> = self
            .owner
            .iter()
            .map(|&o| if o == Some(k as u8) { 1.0 } else { 0.0 })
            .collect();
        for _ in 0..2 {
            field = (0..grid.len())
                .map(|i| {
                    let (mut sum, mut n) = (field[i], 1.0);
                    grid.around(i, |j, _| {
                        sum += field[j];
                        n += 1.0;
                    });
                    sum / n
                })
                .collect();
        }
        field
    }

    /// Works out the borders afresh, and where each realm's name could go.
    fn redraw_borders(&mut self) {
        self.claim_land();
        let grid = self.land.grid;
        for k in 0..self.realms.len() {
            let field = self.hold(k);
            let mut mine: Vec<Point> = (0..grid.len())
                .filter(|&i| self.owner[i] == Some(k as u8) && !self.land.sea[i] && field[i] > 0.9)
                .map(|i| grid.center(i))
                .filter(|&p| self.free(p))
                .collect();
            if !mine.is_empty() {
                let count = mine.len() as f32;
                let middle = Point {
                    x: mine.iter().map(|p| p.x).sum::<f32>() / count,
                    y: mine.iter().map(|p| p.y).sum::<f32>() / count,
                };
                mine.sort_by(|a, b| a.distance(middle).total_cmp(&b.distance(middle)));
            }
            self.realms[k].spots = mine.into_iter().step_by(9).collect();
        }
        self.borders_drawn += 1;
        self.repainted = self.clock;
    }

    pub(super) fn found_realms(&mut self) {
        self.realms.clear();
        for _ in 0..3 {
            if let Some(town) = self.remote_town() {
                self.new_realm(town);
            }
        }
        self.redraw_borders();
        // The first borders are simply there.
        self.repainted = -1e9;
    }

    fn neighbours(&self, k: usize) -> Vec<usize> {
        let grid = self.land.grid;
        let mut found = [false; TINTS];
        for i in 0..grid.len() {
            if self.owner[i] == Some(k as u8) {
                grid.around(i, |j, _| {
                    if let Some(other) = self.owner[j]
                        && usize::from(other) != k
                        && !self.land.sea[j]
                    {
                        found[usize::from(other)] = true;
                    }
                });
            }
        }
        (0..self.realms.len()).filter(|&i| found[i]).collect()
    }

    fn next_to(&self, i: usize, k: usize) -> bool {
        let grid = self.land.grid;
        let mut yes = false;
        grid.around(i, |j, _| {
            grid.around(j, |m, _| yes |= self.owner[m] == Some(k as u8))
        });
        yes
    }

    pub(super) fn politics(&mut self) {
        let mut changed = false;
        // A capital that falls empty: the court moves, or the realm is finished.
        let mut k = 0;
        while k < self.realms.len() {
            let seat = self.town(self.realms[k].seat);
            if seat.is_some_and(|t| t.dead.is_none()) {
                k += 1;
                continue;
            }
            let next = self
                .towns
                .iter()
                .filter(|t| {
                    t.dead.is_none() && self.owner[self.land.grid.at(t.at)] == Some(k as u8)
                })
                .max_by_key(|t| t.size)
                .map(|t| (t.id, t.name.clone()));
            let realm = self.realms[k].name.clone();
            match next {
                Some((id, town)) => {
                    self.realms[k].seat = id;
                    self.note(format!("The court of the {realm} removes to {town}."));
                    k += 1;
                }
                None => {
                    self.realms.remove(k);
                    self.note(format!("The {realm} is no more."));
                }
            }
            self.claim_land();
            changed = true;
        }

        if self.year >= self.next_realm {
            self.next_realm = self.year + self.rng.between(30.0, 55.0) as i32;
            let rising = self.realms.len() < 2 || (self.realms.len() < 4 && self.rng.next() < 0.25);
            let seat = rising.then(|| self.remote_town()).flatten();
            if let Some(seat) = seat {
                let town = self.town(seat).map_or_else(String::new, |t| t.name.clone());
                if let Some(realm) = self.new_realm(seat) {
                    self.note(format!(
                        "{town} throws off its masters: the {realm} is proclaimed."
                    ));
                    changed = true;
                }
            } else if self.realms.len() > 1 {
                self.war();
                changed = true;
            }
        }
        if changed {
            self.redraw_borders();
        }
    }

    /// One realm takes from another, and may swallow it whole.
    fn war(&mut self) {
        let a = self.rng.below(self.realms.len());
        let neighbours = self.neighbours(a);
        let b = if neighbours.is_empty() {
            let others: Vec<usize> = (0..self.realms.len()).filter(|&k| k != a).collect();
            *self.rng.pick(&others)
        } else {
            *self.rng.pick(&neighbours)
        };
        self.realms[a].power = (self.realms[a].power * 1.35).min(1.9);
        self.realms[b].power = (self.realms[b].power / 1.3).max(0.5);
        // Everyone slowly recovers toward an even footing.
        for r in &mut self.realms {
            r.power += (1.0 - r.power) * 0.12;
        }
        self.claim_land();
        let overrun = self
            .town(self.realms[b].seat)
            .is_none_or(|t| self.owner[self.land.grid.at(t.at)] != Some(b as u8));
        let lost = overrun || (self.realms[b].power < 0.82 && self.rng.next() < 0.4);
        let (winner, loser) = (self.realms[a].name.clone(), self.realms[b].name.clone());
        if lost {
            let capital = self
                .town(self.realms[b].seat)
                .map_or_else(|| "Its capital".to_string(), |t| t.name.clone());
            self.realms.remove(b);
            self.note(format!(
                "{capital} falls. The {loser} is swallowed by the {winner}."
            ));
        } else {
            self.note(format!("The {winner} seizes lands from the {loser}."));
            let spot = self.spot(|m, i| {
                !m.land.sea[i] && !m.wet[i] && m.owner[i] == Some(a as u8) && m.next_to(i, b)
            });
            if let Some(p) = spot {
                let field = format!("{}{}", self.rng.pick(&HEADS), self.rng.pick(&TAILS));
                self.mark(
                    MarkKind::Battle,
                    p,
                    format!("Field of {field}, {}", self.year),
                );
            }
        }
    }
}
