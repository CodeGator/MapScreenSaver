//! The lie of the land: chance, the grid, the coast, the rivers and the woods.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

pub fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

impl Point {
    pub fn distance(self, other: Point) -> f32 {
        (self.x - other.x).hypot(self.y - other.y)
    }
}

/// A small, repeatable source of chance (mulberry32).
pub struct Rng(pub u32);

impl Rng {
    /// From 0 up to 1.
    pub fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x6D2B_79F5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        // The top 24 bits, so that the result can never round up to 1.
        ((t ^ (t >> 14)) >> 8) as f32 / 16_777_216.0
    }

    pub fn between(&mut self, a: f32, b: f32) -> f32 {
        a + self.next() * (b - a)
    }

    /// From 0 up to `n`, which must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        ((self.next() * n as f32) as usize).min(n - 1)
    }

    pub fn pick<'a, T>(&mut self, list: &'a [T]) -> &'a T {
        &list[self.below(list.len())]
    }
}

/// Smooth value noise, from 0 to 1.
pub struct Noise(Vec<f32>);

impl Noise {
    pub fn new(rng: &mut Rng) -> Self {
        Noise((0..4096).map(|_| rng.next()).collect())
    }

    fn smooth(&self, x: f32, y: f32) -> f32 {
        let (xi, yi) = (x.floor(), y.floor());
        let (fx, fy) = (x - xi, y - yi);
        let at = |x: i32, y: i32| self.0[((x & 63) + (y & 63) * 64) as usize];
        let (xi, yi) = (xi as i32, yi as i32);
        let (u, v) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
        (at(xi, yi) * (1.0 - u) + at(xi + 1, yi) * u) * (1.0 - v)
            + (at(xi, yi + 1) * (1.0 - u) + at(xi + 1, yi + 1) * u) * v
    }

    pub fn at(&self, x: f32, y: f32) -> f32 {
        self.smooth(x, y) * 0.55
            + self.smooth(x * 2.1 + 17.0, y * 2.1) * 0.27
            + self.smooth(x * 4.3, y * 4.3 + 31.0) * 0.12
            + self.smooth(x * 9.0, y * 9.0) * 0.06
    }
}

/// An entry of a priority queue that gives up its smallest key first.
struct Item(f64, usize);

impl PartialEq for Item {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Item {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

#[derive(Default)]
pub struct Queue(BinaryHeap<Item>);

impl Queue {
    pub fn push(&mut self, key: f64, value: usize) {
        self.0.push(Item(key, value));
    }

    pub fn pop(&mut self) -> Option<(f64, usize)> {
        self.0.pop().map(|i| (i.0, i.1))
    }
}

/// The square cells that the country is worked out on.
#[derive(Clone, Copy)]
pub struct Grid {
    pub cols: usize,
    pub rows: usize,
    /// The side of a cell, in map units.
    pub cell: f32,
}

impl Grid {
    pub fn len(&self) -> usize {
        self.cols * self.rows
    }

    pub fn index(&self, x: usize, y: usize) -> usize {
        y * self.cols + x
    }

    pub fn at(&self, p: Point) -> usize {
        let clamp = |v: f32, n: usize| ((v / self.cell).floor().max(0.0) as usize).min(n - 1);
        self.index(clamp(p.x, self.cols), clamp(p.y, self.rows))
    }

    pub fn center(&self, i: usize) -> Point {
        point(
            ((i % self.cols) as f32 + 0.5) * self.cell,
            ((i / self.cols) as f32 + 0.5) * self.cell,
        )
    }

    /// Calls `f` with each cell next to `i`, and how far away it is.
    pub fn around(&self, i: usize, mut f: impl FnMut(usize, f64)) {
        let (x, y) = ((i % self.cols) as isize, (i / self.cols) as isize);
        for dy in -1..=1 {
            for dx in -1..=1 {
                let (nx, ny) = (x + dx, y + dy);
                if (dx, dy) != (0, 0)
                    && nx >= 0
                    && nx < self.cols as isize
                    && ny >= 0
                    && ny < self.rows as isize
                {
                    let far = if dx != 0 && dy != 0 { 1.414 } else { 1.0 };
                    f(self.index(nx as usize, ny as usize), far);
                }
            }
        }
    }
}

/// What never changes: heights, the sea, and which way water runs.
pub struct Land {
    pub grid: Grid,
    pub elevation: Vec<f32>,
    pub sea: Vec<bool>,
    /// How many cells each stretch of water is from the shore.
    pub offshore: Vec<f64>,
    /// The next cell downhill, on the way to the sea.
    down: Vec<Option<usize>>,
}

impl Land {
    pub fn new(grid: Grid, width: f32, height: f32, rng: &mut Rng) -> Self {
        let noise = Noise::new(rng);
        let side = rng.below(4);
        let n = grid.len();
        let scale = 4.2 / width.max(height);
        let elevation: Vec<f32> = (0..n)
            .map(|i| {
                let c = grid.center(i);
                let (nx, ny) = (c.x / width, c.y / height);
                let inland = [nx, 1.0 - nx, ny, 1.0 - ny][side];
                (noise.at(c.x * scale, c.y * scale) - 0.5) * 1.5 + (inland - 0.36) * 0.72
            })
            .collect();
        let sea: Vec<bool> = elevation.iter().map(|&e| e < 0.0).collect();

        let mut offshore = vec![1e9_f64; n];
        let mut queue = Queue::default();
        for i in 0..n {
            if !sea[i] {
                offshore[i] = 0.0;
                queue.push(0.0, i);
            }
        }
        while let Some((d, i)) = queue.pop() {
            if d > offshore[i] {
                continue;
            }
            grid.around(i, |j, w| {
                if d + w < offshore[j] {
                    offshore[j] = d + w;
                    queue.push(d + w, j);
                }
            });
        }

        // Every land cell drains to the sea: flood uphill from the coast.
        let mut down = vec![None; n];
        let mut seen = vec![false; n];
        let mut flood = Queue::default();
        for i in 0..n {
            if sea[i] {
                seen[i] = true;
                flood.push(f64::from(elevation[i]), i);
            }
        }
        while let Some((level, i)) = flood.pop() {
            grid.around(i, |j, _| {
                if !seen[j] {
                    seen[j] = true;
                    down[j] = Some(i);
                    let height = level.max(f64::from(elevation[j]));
                    flood.push(height + f64::from(rng.next()) * 0.012, j);
                }
            });
        }

        Self {
            grid,
            elevation,
            sea,
            offshore,
            down,
        }
    }

    pub fn sea_at(&self, p: Point) -> bool {
        self.sea[self.grid.at(p)]
    }

    pub fn by_the_sea(&self, i: usize) -> bool {
        let mut yes = false;
        self.grid.around(i, |j, _| yes |= self.sea[j]);
        yes
    }

    /// The courses of up to five rivers, from high ground down to the sea or into one another.
    pub fn rivers(&self, apart: f32) -> Vec<Vec<Point>> {
        let grid = self.grid;
        let mut sources: Vec<usize> = (0..grid.len()).filter(|&i| !self.sea[i]).collect();
        sources.sort_by(|&a, &b| self.elevation[b].total_cmp(&self.elevation[a]));
        let mut rivers: Vec<Vec<Point>> = Vec::new();
        let mut heads: Vec<Point> = Vec::new();
        let mut wet = vec![false; grid.len()];
        for source in sources {
            if rivers.len() >= 5 {
                break;
            }
            let head = grid.center(source);
            if heads.iter().any(|h| h.distance(head) < apart) {
                continue;
            }
            let mut path = Vec::new();
            let mut at = Some(source);
            while let Some(i) = at {
                path.push(grid.center(i));
                if self.sea[i] || wet[i] {
                    break;
                }
                at = self.down[i];
            }
            if path.len() < 14 {
                continue;
            }
            heads.push(head);
            let last = path.len() - 1;
            let coarse: Vec<Point> = path
                .iter()
                .enumerate()
                .filter(|(k, _)| k % 3 == 0 || *k == last)
                .map(|(_, &p)| p)
                .collect();
            let line = chaikin(coarse, 3);
            for &p in &line {
                if !self.sea_at(p) {
                    wet[grid.at(p)] = true;
                }
            }
            rivers.push(line);
        }
        rivers
    }
}

/// Rounds off a line's corners, keeping its ends.
pub fn chaikin(mut line: Vec<Point>, times: usize) -> Vec<Point> {
    for _ in 0..times {
        if line.len() < 2 {
            break;
        }
        let mut out = vec![line[0]];
        for pair in line.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            out.push(point(a.x * 0.75 + b.x * 0.25, a.y * 0.75 + b.y * 0.25));
            out.push(point(a.x * 0.25 + b.x * 0.75, a.y * 0.25 + b.y * 0.75));
        }
        out.push(line[line.len() - 1]);
        line = out;
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chance_stays_in_range_and_repeats() {
        let (mut a, mut b) = (Rng(7), Rng(7));
        for _ in 0..10_000 {
            let v = a.next();
            assert!((0.0..1.0).contains(&v));
            assert_eq!(v, b.next());
        }
    }

    #[test]
    fn the_queue_gives_the_smallest_first() {
        let mut queue = Queue::default();
        for (key, value) in [(3.0, 1), (1.0, 2), (2.0, 3)] {
            queue.push(key, value);
        }
        let order: Vec<usize> = std::iter::from_fn(|| queue.pop().map(|p| p.1)).collect();
        assert_eq!(order, [2, 3, 1]);
    }

    #[test]
    fn rivers_start_on_land_and_stay_on_the_map() {
        let grid = Grid {
            cols: 160,
            rows: 90,
            cell: 10.0,
        };
        let land = Land::new(grid, 1600.0, 900.0, &mut Rng(11));
        for river in land.rivers(250.0) {
            assert!(!land.sea_at(river[0]));
            assert!(
                river
                    .iter()
                    .all(|p| p.x >= 0.0 && p.x <= 1600.0 && p.y >= 0.0 && p.y <= 900.0)
            );
        }
    }
}
