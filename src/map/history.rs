//! What a year brings: villages, roads, rivers, woods and passing happenings.

use super::land::{Point, Queue, chaikin, point};
use super::names::SHIPS;
use super::{Ghost, Map, Mark, MarkKind, Noise, Road, Town};

impl Map {
    /// One year.
    pub(super) fn advance(&mut self) {
        self.year += 1;
        if self.night().is_some() {
            self.winter();
            return;
        }
        let (year, now) = (self.year, self.clock);
        self.grow_forest();
        self.marks.retain(|m| {
            let lasts = match m.kind {
                MarkKind::Stones | MarkKind::Light | MarkKind::Lair | MarkKind::Fort => 600,
                MarkKind::Plague => 60,
                _ => 220,
            };
            year - m.year < lasts
        });

        let living = self.living();
        let settle = if living.len() < 6 {
            self.rng.next() < 0.2
        } else {
            living.len() < 12 && self.rng.next() < 0.025
        };
        if settle {
            self.found_town();
        }
        for &id in &living {
            let grand = self.big_towns(3);
            let city = self.big_towns(4);
            let cap = if grand >= 3 {
                2
            } else if city > 0 {
                3
            } else {
                4
            };
            let Some(size) = self.town(id).map(|t| t.size) else {
                continue;
            };
            if size > 1 && self.rng.next() < 0.0015 {
                let name = self.resize_town(id, size - 1);
                self.note(format!("Trade declines at {name}."));
            } else if self.rng.next() < 0.0025 && size < cap {
                let name = self.resize_town(id, size + 1);
                if let Some(at) = self.town(id).map(|t| t.at) {
                    self.clear_around(at, self.unit * (2.5 + f32::from(size + 1) * 1.4));
                }
                self.note(match size + 1 {
                    3 => format!("{name} is now a market town."),
                    4 => format!("{name} is made a city."),
                    _ => format!("{name} grows."),
                });
            } else if self.rng.next() < 0.0011 && living.len() > 3 {
                let name = self.abandon(id);
                self.note(format!("{name} is deserted."));
            }
        }
        if self.rng.next() < 0.014 {
            self.resettle();
        }

        // Ruins stay long enough to be found again, but only a few at a time.
        let mut ruins: Vec<(i32, u32)> = self
            .towns
            .iter()
            .filter_map(|t| t.dead.map(|d| (d, t.id)))
            .collect();
        ruins.sort_by_key(|r| std::cmp::Reverse(r.0));
        let crowded: Vec<u32> = ruins.iter().skip(4).map(|r| r.1).collect();
        self.towns.retain(|t| {
            t.dead
                .is_none_or(|d| year - d < 320 && !crowded.contains(&t.id))
        });
        self.roads.retain(|r| r.gone.is_none_or(|g| now - g < 90.0));

        self.conflicts();
        if !self.realms.is_empty() || year >= self.next_realm {
            self.politics();
        }
        if self.rng.next() < 0.045 {
            self.happening();
        }
        if year >= self.next_road && self.move_road() {
            self.next_road = year + self.rng.between(30.0, 50.0) as i32;
        }
        if year >= self.next_river && self.shift_river() {
            self.next_river = year + self.rng.between(40.0, 65.0) as i32;
        }
        if year - self.last_news >= 9 {
            self.happening();
        }
    }

    fn big_towns(&self, size: u8) -> usize {
        self.towns
            .iter()
            .filter(|t| t.dead.is_none() && t.size >= size)
            .count()
    }

    fn resize_town(&mut self, id: u32, size: u8) -> String {
        let now = self.clock;
        match self.town_mut(id) {
            Some(town) => {
                if size > town.size {
                    town.inked = now;
                }
                town.size = size;
                town.name.clone()
            }
            None => String::new(),
        }
    }

    /// Empties a town, and lets its roads fall out of use.
    pub(super) fn abandon(&mut self, id: u32) -> String {
        let (year, now) = (self.year, self.clock);
        for road in &mut self.roads {
            if road.gone.is_none() && (road.from == id || road.to == id) {
                road.gone = Some(now);
            }
        }
        match self.town_mut(id) {
            Some(town) => {
                town.dead = Some(year);
                town.size = 1;
                town.name.clone()
            }
            None => String::new(),
        }
    }

    /// Takes `loss` from a town's size, abandoning it if nothing is left. True if it was.
    pub(super) fn ruin(&mut self, id: u32, loss: u8) -> bool {
        let now = self.clock;
        let Some(town) = self.town_mut(id) else {
            return false;
        };
        if town.size > loss {
            town.size -= loss;
            town.inked = now;
            false
        } else {
            self.abandon(id);
            true
        }
    }

    fn found_town(&mut self) {
        let u = self.unit;
        let grid = self.land.grid;
        let mut best: Option<Point> = None;
        let mut score = f32::MIN;
        for _ in 0..250 {
            let i = self.rng.below(grid.len());
            let p = grid.center(i);
            if self.land.sea[i] || self.wet[i] || !self.free(p) || self.land.elevation[i] > 0.42 {
                continue;
            }
            let near = self
                .towns
                .iter()
                .map(|t| t.at.distance(p))
                .fold(f32::MAX, f32::min);
            if near < u * 11.0 || self.marks.iter().any(|m| m.at.distance(p) < u * 4.0) {
                continue;
            }
            let mut water: f32 = 0.0;
            grid.around(i, |j, _| {
                grid.around(j, |k, _| {
                    if self.wet[k] {
                        water += 0.5;
                    }
                    if self.land.sea[k] {
                        water += 0.15;
                    }
                });
            });
            let far = if near > u * 40.0 { 2.0 } else { 0.0 };
            let s = water.min(5.0) - self.land.elevation[i] * 6.0 + self.rng.next() * 5.0 - far;
            if s > score {
                score = s;
                best = Some(p);
            }
        }
        let Some(at) = best else { return };
        let name = self.town_name();
        let id = self.next_id;
        self.next_id += 1;
        self.towns.push(Town {
            id,
            at,
            name: name.clone(),
            former: None,
            size: 1,
            dead: None,
            inked: self.clock,
        });
        self.clear_around(at, u * 3.5);
        self.note(format!("A settlement is made at {name}."));
        self.link(id);
    }

    /// Someone comes upon the ruins, gives the place a new name and tries again.
    fn resettle(&mut self) {
        let ruins: Vec<u32> = self
            .towns
            .iter()
            .filter(|t| {
                t.dead.is_some_and(|d| self.year - d > 30) && !self.wet[self.land.grid.at(t.at)]
            })
            .map(|t| t.id)
            .collect();
        if ruins.is_empty() || self.living().len() >= 12 {
            return;
        }
        let id = *self.rng.pick(&ruins);
        let Some((was, at)) = self.town(id).map(|t| (t.name.clone(), t.at)) else {
            return;
        };
        let stem = ["New ", "Old ", "Little "]
            .iter()
            .fold(was.as_str(), |s, p| s.strip_prefix(p).unwrap_or(s));
        let renewed = format!("New {stem}");
        let fresh = if self.rng.next() < 0.3 && !self.used.contains(&renewed) {
            renewed
        } else {
            self.town_name()
        };
        self.used.insert(fresh.clone());
        let now = self.clock;
        if let Some(town) = self.town_mut(id) {
            town.name = fresh.clone();
            town.former = Some(was.clone());
            town.dead = None;
            town.size = 1;
            town.inked = now;
        }
        self.clear_around(at, self.unit * 3.5);
        self.note(format!(
            "The ruins of {was} are found again, and settled as {fresh}."
        ));
        self.link(id);
    }

    /// The easiest way over land from one place to another, and the cells it crosses.
    pub(super) fn route(
        &self,
        a: Point,
        b: Point,
        avoid: &[usize],
        woods: &Noise,
    ) -> Option<(Vec<usize>, Vec<Point>)> {
        let grid = self.land.grid;
        let (start, goal) = (grid.at(a), grid.at(b));
        let n = grid.len();
        let mut cost = vec![f64::MAX; n];
        let mut from = vec![None; n];
        let mut road = vec![false; n];
        for r in self.roads.iter().filter(|r| r.gone.is_none()) {
            for &i in &r.cells {
                road[i] = true;
            }
        }
        let mut avoided = vec![false; n];
        for &i in avoid {
            avoided[i] = true;
        }
        let mut queue = Queue::default();
        cost[start] = 0.0;
        queue.push(0.0, start);
        let (gx, gy) = ((goal % grid.cols) as f64, (goal / grid.cols) as f64);
        while let Some((_, i)) = queue.pop() {
            if i == goal {
                break;
            }
            grid.around(i, |j, w| {
                if self.land.sea[j] {
                    return;
                }
                let p = grid.center(j);
                let e = &self.land.elevation;
                let mut c = 1.0
                    + f64::from((e[j] - e[i]).abs()) * 45.0
                    + f64::from((e[j] - 0.25).max(0.0)) * 14.0
                    + if self.forest[j] { 0.8 } else { 0.0 }
                    + if self.wet[j] { 5.0 } else { 0.0 }
                    + f64::from(woods.at(p.x / 37.0, p.y / 37.0)) * 1.4;
                if self.covered(p, self.unit) {
                    c += 40.0;
                }
                if road[j] {
                    c *= 0.45;
                }
                if avoided[j] {
                    c += 3.0;
                }
                let total = cost[i] + c * w;
                if total < cost[j] {
                    cost[j] = total;
                    from[j] = Some(i);
                    let left = ((j % grid.cols) as f64 - gx).hypot((j / grid.cols) as f64 - gy);
                    queue.push(total + left * 0.5, j);
                }
            });
        }
        from[goal]?;
        let mut cells = vec![goal];
        while let Some(previous) = from[cells[cells.len() - 1]] {
            cells.push(previous);
        }
        cells.reverse();
        let last = cells.len() - 1;
        let mut path: Vec<Point> = cells
            .iter()
            .enumerate()
            .filter(|(k, _)| k % 3 == 0 || *k == last)
            .map(|(_, &i)| grid.center(i))
            .collect();
        if path.len() < 2 {
            path.push(b);
        }
        path[0] = a;
        let end = path.len() - 1;
        path[end] = b;
        Some((cells, chaikin(path, 3)))
    }

    /// Builds roads from a new town to its nearest neighbours.
    fn link(&mut self, id: u32) {
        let Some(at) = self.town(id).map(|t| t.at) else {
            return;
        };
        let mut others: Vec<(f32, u32, Point)> = self
            .towns
            .iter()
            .filter(|t| t.id != id && t.dead.is_none())
            .map(|t| (t.at.distance(at), t.id, t.at))
            .collect();
        others.sort_by(|a, b| a.0.total_cmp(&b.0));
        let wanted = if others.len() > 3 && self.rng.next() < 0.4 {
            2
        } else {
            1
        };
        for &(_, other, there) in others.iter().take(wanted) {
            if let Some((cells, path)) = self.route(at, there, &[], &self.woods) {
                self.roads.push(Road {
                    cells,
                    path,
                    from: id,
                    to: other,
                    gone: None,
                    inked: self.clock,
                });
            }
        }
    }

    fn move_road(&mut self) -> bool {
        let mut live: Vec<usize> = (0..self.roads.len())
            .filter(|&k| self.roads[k].gone.is_none() && self.roads[k].cells.len() > 10)
            .collect();
        while !live.is_empty() {
            let k = live.swap_remove(self.rng.below(live.len()));
            let (from, to) = (self.roads[k].from, self.roads[k].to);
            let (Some(a), Some(b)) = (self.town(from), self.town(to)) else {
                continue;
            };
            let (a_at, b_at) = (a.at, b.at);
            let (a_name, b_name) = (a.name.clone(), b.name.clone());
            let old = self.roads[k].cells.clone();
            let avoid = old[3..old.len() - 3].to_vec();
            self.roads[k].gone = Some(self.clock);
            let country = Noise::new(&mut self.rng);
            let found = self.route(a_at, b_at, &avoid, &country);
            let moved = found.filter(|(cells, _)| {
                let mut used = vec![false; self.land.grid.len()];
                for &i in &old {
                    used[i] = true;
                }
                let kept = cells.iter().filter(|&&i| used[i]).count() as f32 / cells.len() as f32;
                kept <= 0.7 && cells.len() as f32 <= old.len() as f32 * 1.8
            });
            let Some((cells, path)) = moved else {
                self.roads[k].gone = None;
                continue;
            };
            self.roads.push(Road {
                cells,
                path,
                from,
                to,
                gone: None,
                inked: self.clock,
            });
            self.note(format!(
                "The road from {a_name} to {b_name} now goes another way."
            ));
            return true;
        }
        false
    }

    fn shift_river(&mut self) -> bool {
        let u = self.unit;
        if self.rivers.is_empty() {
            return false;
        }
        for _ in 0..30 {
            let r = self.rng.below(self.rivers.len());
            let length = self.rivers[r].path.len();
            if length < 48 {
                continue;
            }
            let most = 80.0_f32.min(length as f32 - 16.0);
            let len = self.rng.between(24.0, most) as usize;
            let i = self.rng.between(6.0, (length - len - 6) as f32) as usize;
            let (a, b) = (self.rivers[r].path[i], self.rivers[r].path[i + len]);
            let d = a.distance(b).max(1.0);
            let (nx, ny) = (-(b.y - a.y) / d, (b.x - a.x) / d);
            let way = if self.rng.next() < 0.5 { 1.0 } else { -1.0 };
            let swing = self.rng.between(2.0, 3.6) * u * way;
            let next: Vec<Point> = self.rivers[r].path[i..=i + len]
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let s = (std::f32::consts::PI * k as f32 / len as f32).sin();
                    point(p.x + nx * swing * s * s, p.y + ny * swing * s * s)
                })
                .collect();
            let from_the_sea = self.land.sea_at(a);
            let blocked = next.iter().any(|&p| {
                (self.land.sea_at(p) && !from_the_sea)
                    || !self.free(p)
                    || self
                        .towns
                        .iter()
                        .any(|t| t.dead.is_none() && t.at.distance(p) < u * 2.2)
            });
            if blocked {
                continue;
            }
            for &p in &next {
                let cell = self.land.grid.at(p);
                self.forest[cell] = false;
            }
            let old: Vec<Point> = self.rivers[r].path.splice(i..=i + len, next).collect();
            self.ghosts.push(Ghost {
                path: old,
                born: self.clock,
            });
            if self.ghosts.len() > 6 {
                self.ghosts.remove(0);
            }
            self.mark_wet();
            let name = self.rivers[r].name.clone();
            self.note(format!("The {name} has taken a new course."));
            return true;
        }
        false
    }

    pub(super) fn clear_around(&mut self, at: Point, radius: f32) {
        let grid = self.land.grid;
        let mut y = at.y - radius;
        while y <= at.y + radius {
            let mut x = at.x - radius;
            while x <= at.x + radius {
                let p = point(x, y);
                if p.distance(at) < radius * self.rng.between(0.6, 1.1) {
                    self.forest[grid.at(p)] = false;
                }
                x += grid.cell;
            }
            y += grid.cell;
        }
        self.woods_drawn += 1;
    }

    /// Woods creep outward from their edges, except near people.
    fn grow_forest(&mut self) {
        let grid = self.land.grid;
        for _ in 0..grid.len() / 260 {
            let i = self.rng.below(grid.len());
            if !self.forest[i] {
                continue;
            }
            let mut target = None;
            grid.around(i, |j, _| {
                if self.rng.next() < 0.2 {
                    target = Some(j);
                }
            });
            let Some(t) = target else { continue };
            if self.land.sea[t] || self.wet[t] || self.land.elevation[t] > 0.42 {
                continue;
            }
            let p = grid.center(t);
            let settled = self.towns.iter().any(|town| {
                town.dead.is_none()
                    && town.at.distance(p) < self.unit * (3.0 + f32::from(town.size) * 1.6)
            });
            if !settled {
                self.forest[t] = true;
            }
        }
        self.woods_drawn += 1;
    }

    /// Puts something on the map, letting the oldest of its kind drop off if there are too many.
    pub(super) fn mark(&mut self, kind: MarkKind, at: Point, label: String) {
        use MarkKind::*;
        let most = match kind {
            Wreck | Battle | Mill | Fort => 3,
            Light | Fire => 2,
            Stones | Serpent | Lair | Plague => 1,
        };
        if self.marks.iter().filter(|m| m.kind == kind).count() >= most
            && let Some(oldest) = self.marks.iter().position(|m| m.kind == kind)
        {
            self.marks.remove(oldest);
        }
        self.marks.push(Mark {
            kind,
            at,
            label,
            year: self.year,
            inked: self.clock,
        });
        if self.marks.len() > 18 {
            self.marks.remove(0);
        }
    }

    /// An empty place that passes `test`, if a few hundred tries find one.
    pub(super) fn spot(&mut self, test: impl Fn(&Map, usize) -> bool) -> Option<Point> {
        let grid = self.land.grid;
        for _ in 0..300 {
            let i = self.rng.below(grid.len());
            let p = grid.center(i);
            if self.free(p)
                && test(self, i)
                && !self
                    .marks
                    .iter()
                    .any(|m| m.at.distance(p) < self.unit * 7.0)
                && !self
                    .towns
                    .iter()
                    .any(|t| t.at.distance(p) < self.unit * 5.0)
            {
                return Some(p);
            }
        }
        None
    }

    fn near_river(&self, i: usize) -> bool {
        let grid = self.land.grid;
        let mut yes = false;
        grid.around(i, |j, _| grid.around(j, |k, _| yes |= self.wet[k]));
        yes
    }

    pub(super) fn happening(&mut self) {
        let roll = self.rng.next();
        let year = self.year;
        if roll < 0.34 {
            let Some(p) = self.spot(|m, i| {
                m.land.sea[i] && m.land.offshore[i] > 2.0 && m.land.offshore[i] < 12.0
            }) else {
                return;
            };
            let ship = *self.rng.pick(&SHIPS);
            self.mark(MarkKind::Wreck, p, format!("Wreck of the {ship}, {year}"));
            self.note(format!("The {ship} is lost off this coast."));
        } else if roll < 0.47 {
            let Some(p) =
                self.spot(|m, i| !m.land.sea[i] && !m.forest[i] && m.land.elevation[i] < 0.3)
            else {
                return;
            };
            self.mark(MarkKind::Battle, p, format!("Battle, {year}"));
            let near = self
                .towns
                .iter()
                .filter(|t| t.dead.is_none())
                .min_by(|a, b| a.at.distance(p).total_cmp(&b.at.distance(p)))
                .map(|t| t.name.clone());
            self.note(match near {
                Some(name) => format!("A battle is fought near {name}."),
                None => "A battle is fought.".to_string(),
            });
        } else if roll < 0.62 {
            let Some(p) = self.spot(|m, i| !m.land.sea[i] && !m.wet[i] && m.land.by_the_sea(i))
            else {
                return;
            };
            self.mark(MarkKind::Light, p, "Light Ho.".to_string());
            self.note("A light is raised upon the shore.".to_string());
        } else if roll < 0.76 {
            let Some(p) = self.spot(|m, i| {
                !m.land.sea[i] && !m.wet[i] && m.land.elevation[i] < 0.3 && m.near_river(i)
            }) else {
                return;
            };
            self.mark(MarkKind::Mill, p, "Mill".to_string());
            self.note("A mill is built beside the water.".to_string());
        } else if roll < 0.88 {
            let Some(p) = self.spot(|m, i| !m.land.sea[i] && m.land.elevation[i] > 0.12) else {
                return;
            };
            self.mark(MarkKind::Stones, p, "Old Stones".to_string());
            self.note("Ancient stones are discovered.".to_string());
        } else {
            let Some(p) = self.spot(|m, i| m.land.sea[i] && m.land.offshore[i] > 10.0) else {
                return;
            };
            self.mark(MarkKind::Serpent, p, "here a serpent was seen".to_string());
            self.note("Sailors report a serpent.".to_string());
        }
    }
}
