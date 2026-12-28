//! The engraver: turns a `Map` into a picture.
//!
//! What never changes is drawn once into `base`. That, the borders and the woods make `ground`,
//! which is drawn again only when one of them changes. Each frame starts from `ground` and adds
//! everything else.

use super::land::{Noise, Point, Rng, point};
use super::text::{Face, Type};
use super::{Area, Event, EventKind, Map, Mark, MarkKind, Phase, Town};
use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tiny_skia::*;

/// How long a new feature takes to be drawn in, in seconds.
const INKING: f64 = 2.6;
/// How long the borders take to move.
const REDRAWING: f64 = 5.0;

type Rgb = (u8, u8, u8);
const INK: Rgb = (0x3b, 0x2f, 0x22);
const RED: Rgb = (0x8c, 0x35, 0x26);
const PAPER: Rgb = (0xe7, 0xda, 0xbb);
const SEA: Rgb = (112, 156, 172);
const SEA_HALO: Rgb = (153, 182, 183);
const RIVER: Rgb = (0x9f, 0xbc, 0xc0);
const SNOW: Rgb = (241, 244, 246);
const ICE: Rgb = (207, 226, 234);
/// The color the night multiplies everything by.
const DUSK: Rgb = (52, 66, 118);
/// Lettering, red ink and the halo behind them, once it is too dark to read the usual ones.
const PALE: Rgb = (232, 228, 214);
const EMBER: Rgb = (246, 160, 128);
const SHADE: Rgb = (22, 30, 54);
const TINTS: [Rgb; 5] = [
    (176, 74, 58),
    (62, 110, 128),
    (112, 126, 52),
    (134, 82, 128),
    (190, 128, 36),
];

fn paint(color: Rgb, alpha: f32) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        color.0,
        color.1,
        color.2,
        (alpha.clamp(0.0, 1.0) * 255.0) as u8,
    );
    paint.anti_alias = true;
    paint
}

fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        ..Stroke::default()
    }
}

fn round(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

fn dashed(width: f32, on: f32, off: f32) -> Stroke {
    Stroke {
        width,
        dash: StrokeDash::new(vec![on, off], 0.0),
        ..Stroke::default()
    }
}

/// A pixmap with the transform from map units to its pixels.
struct Pen<'a> {
    on: &'a mut Pixmap,
    to: Transform,
}

impl Pen<'_> {
    fn fill_path(&mut self, path: &Path, color: Rgb, alpha: f32) {
        self.on
            .fill_path(path, &paint(color, alpha), FillRule::Winding, self.to, None);
    }

    fn stroke_path(&mut self, path: &Path, color: Rgb, alpha: f32, how: &Stroke) {
        self.on
            .stroke_path(path, &paint(color, alpha), how, self.to, None);
    }

    /// Draws a path built by `shape`, if it comes to anything.
    fn fill(&mut self, color: Rgb, alpha: f32, shape: impl FnOnce(&mut PathBuilder)) {
        let mut builder = PathBuilder::new();
        shape(&mut builder);
        if let Some(path) = builder.finish() {
            self.fill_path(&path, color, alpha);
        }
    }

    fn draw(&mut self, color: Rgb, alpha: f32, how: &Stroke, shape: impl FnOnce(&mut PathBuilder)) {
        let mut builder = PathBuilder::new();
        shape(&mut builder);
        if let Some(path) = builder.finish() {
            self.stroke_path(&path, color, alpha, how);
        }
    }

    fn line(&mut self, points: &[Point], color: Rgb, alpha: f32, how: &Stroke) {
        if points.len() > 1 {
            self.draw(color, alpha, how, |b| polyline(b, points));
        }
    }

    fn circle(&mut self, at: Point, radius: f32, color: Rgb, alpha: f32) {
        self.fill(color, alpha, |b| b.push_circle(at.x, at.y, radius));
    }

    fn rect(&mut self, area: Area, color: Rgb, alpha: f32) {
        if let Some(rect) = Rect::from_xywh(area.x, area.y, area.w, area.h) {
            self.on.fill_rect(rect, &paint(color, alpha), self.to, None);
        }
    }

    fn frame(&mut self, area: Area, color: Rgb, width: f32) {
        if let Some(rect) = Rect::from_xywh(area.x, area.y, area.w, area.h) {
            let path = PathBuilder::from_rect(rect);
            self.stroke_path(&path, color, 1.0, &stroke(width));
        }
    }
}

fn polyline(b: &mut PathBuilder, points: &[Point]) {
    b.move_to(points[0].x, points[0].y);
    for p in &points[1..] {
        b.line_to(p.x, p.y);
    }
}

/// A closed shape with corners at these offsets from `at`, each `s` long.
fn shape(b: &mut PathBuilder, at: Point, s: f32, corners: &[(f32, f32)]) {
    for (k, &(x, y)) in corners.iter().enumerate() {
        if k == 0 {
            b.move_to(at.x + x * s, at.y + y * s);
        } else {
            b.line_to(at.x + x * s, at.y + y * s);
        }
    }
    b.close();
}

/// Marching squares: calls `f` with each cell of four values, for x from -1 so that the map's
/// edges are covered too.
fn squares(map: &Map, field: &[f32], mut f: impl FnMut([(f32, f32); 4], [f32; 4])) {
    let grid = map.land.grid;
    let value = |x: isize, y: isize| {
        let x = x.clamp(0, grid.cols as isize - 1) as usize;
        let y = y.clamp(0, grid.rows as isize - 1) as usize;
        field[grid.index(x, y)]
    };
    for y in -1..grid.rows as isize {
        for x in -1..grid.cols as isize {
            let at = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)];
            let values = at.map(|(x, y)| value(x, y));
            let place =
                at.map(|(x, y)| ((x as f32 + 0.5) * grid.cell, (y as f32 + 0.5) * grid.cell));
            f(place, values);
        }
    }
}

fn crossing(a: (f32, f32), b: (f32, f32), va: f32, vb: f32, level: f32) -> (f32, f32) {
    let t = (level - va) / (vb - va);
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The line where a gridded value crosses `level`.
fn contour(map: &Map, field: &[f32], level: f32) -> Option<Path> {
    let mut b = PathBuilder::new();
    squares(map, field, |place, v| {
        let mut hits = [(0.0, 0.0); 4];
        let mut n = 0;
        for e in 0..4 {
            let next = (e + 1) % 4;
            if (v[e] < level) != (v[next] < level) {
                hits[n] = crossing(place[e], place[next], v[e], v[next], level);
                n += 1;
            }
        }
        for pair in hits[..n].as_chunks::<2>().0 {
            b.move_to(pair[0].0, pair[0].1);
            b.line_to(pair[1].0, pair[1].1);
        }
    });
    b.finish()
}

/// The water as one shape, cut along the same line that is drawn for the coast.
fn water(map: &Map) -> Option<Path> {
    let mut b = PathBuilder::new();
    squares(map, &map.land.elevation, |place, v| {
        if v.iter().all(|&e| e >= 0.0) {
            return;
        }
        let mut first = true;
        let mut add = |p: (f32, f32)| {
            if first {
                b.move_to(p.0, p.1);
                first = false;
            } else {
                b.line_to(p.0, p.1);
            }
        };
        for e in 0..4 {
            let next = (e + 1) % 4;
            if v[e] < 0.0 {
                add(place[e]);
            }
            if (v[e] < 0.0) != (v[next] < 0.0) {
                add(crossing(place[e], place[next], v[e], v[next], 0.0));
            }
        }
        b.close();
    });
    b.finish()
}

fn progress(map: &Map, inked: f64) -> f32 {
    ((map.clock - inked) / INKING).clamp(0.0, 1.0) as f32
}

/// As much of `text` as has been written so far.
fn written(text: &str, part: f32) -> String {
    let count = (text.chars().count() as f32 * part).ceil() as usize;
    text.chars().take(count).collect()
}

/// The room a town's houses take: to each side, above and below.
fn extent(u: f32, town: &Town) -> (f32, f32, f32) {
    let side = [1.1, 1.8, 1.9, 2.8][usize::from(town.size - 1).min(3)];
    let up = if town.size == 1 { 1.6 } else { 3.8 };
    (u * side, u * up, u * 1.2)
}

/// A name already lettered, and where its corner lies from the point it is written at, in pixels.
struct Sticker {
    picture: Pixmap,
    left: f32,
    top: f32,
}

/// What tells one sticker from another: the words, their size, face, turn, ink and halo.
type Lettered = (String, u32, Face, i32, Rgb, Rgb);

pub struct Painter {
    type_: Type,
    /// How cold it must be for each cell to freeze, from 0 to 1 or beyond.
    freezes: Vec<f32>,
    /// The snow and ice, a pixel to a cell, and the part of the sheet they may lie on.
    frost: Pixmap,
    /// `ground` with the frost on it, and the step of cold it was made for. 0 means not made.
    frozen: Pixmap,
    frozen_at: u32,
    inside: Mask,
    glow: Pixmap,
    /// How dark it is, for the frame being drawn.
    dark: f32,
    /// Lettering is slow to draw and seldom changes, so each name is drawn once and kept.
    stickers: HashMap<Lettered, Option<Sticker>>,
    /// The pixels in a map unit.
    scale: f32,
    base: Pixmap,
    borders: Pixmap,
    older: Pixmap,
    ground: Pixmap,
    pub frame: Pixmap,
    borders_seen: u64,
    woods_seen: u64,
    /// Whether `ground` was caught between two sets of borders.
    between: bool,
    /// Where lettering and symbols already are, for the frame being drawn.
    taken: Vec<Area>,
}

/// Multiplies the whole of an opaque picture toward the color of night.
fn darken(picture: &mut Pixmap, amount: f32) {
    let table = [DUSK.0, DUSK.1, DUSK.2].map(|dusk| {
        let keep = 1.0 - amount * (1.0 - f32::from(dusk) / 255.0);
        std::array::from_fn::<u8, 256, _>(|v| (v as f32 * keep) as u8)
    });
    for pixel in picture.data_mut().as_chunks_mut::<4>().0 {
        for (channel, table) in pixel.iter_mut().zip(&table) {
            *channel = table[usize::from(*channel)];
        }
    }
}

/// The warm light around a town at night.
fn lamp_light() -> Result<Pixmap, String> {
    let mut light = pixmap(128, 128)?;
    let center = tiny_skia::Point::from_xy(64.0, 64.0);
    let stops = vec![
        GradientStop::new(0.0, Color::from_rgba8(255, 190, 90, 215)),
        GradientStop::new(0.45, Color::from_rgba8(240, 140, 50, 90)),
        GradientStop::new(1.0, Color::from_rgba8(220, 110, 40, 0)),
    ];
    if let Some(shader) = RadialGradient::new(
        center,
        center,
        64.0,
        stops,
        SpreadMode::Pad,
        Transform::identity(),
    ) && let Some(all) = Rect::from_xywh(0.0, 0.0, 128.0, 128.0)
    {
        let paint = Paint {
            shader,
            ..Paint::default()
        };
        light.fill_rect(all, &paint, Transform::identity(), None);
    }
    Ok(light)
}

fn pixmap(width: u32, height: u32) -> Result<Pixmap, String> {
    Pixmap::new(width.max(1), height.max(1)).ok_or_else(|| "The picture is too large.".to_string())
}

impl Painter {
    /// A painter of `map` on a picture `height` pixels high.
    pub fn new(map: &Map, height: u32) -> Result<Self, String> {
        let scale = height as f32 / map.height;
        let width = (map.width * scale).round() as u32;
        let mut painter = Self {
            type_: Type::load()?,
            freezes: Vec::new(),
            frost: pixmap(map.land.grid.cols as u32, map.land.grid.rows as u32)?,
            inside: Mask::new(width.max(1), height.max(1))
                .ok_or_else(|| "The picture is too large.".to_string())?,
            glow: lamp_light()?,
            frozen: pixmap(width, height)?,
            frozen_at: 0,
            dark: 0.0,
            stickers: HashMap::new(),
            scale,
            base: pixmap(width, height)?,
            borders: pixmap(width, height)?,
            older: pixmap(width, height)?,
            ground: pixmap(width, height)?,
            frame: pixmap(width, height)?,
            borders_seen: 0,
            woods_seen: u64::MAX,
            between: false,
            taken: Vec::new(),
        };
        painter.engrave(map);
        Ok(painter)
    }

    /// Gives up the fonts to a painter for another map.
    pub fn renew(&mut self, map: &Map) {
        self.borders.fill(Color::TRANSPARENT);
        self.older.fill(Color::TRANSPARENT);
        self.borders_seen = 0;
        self.woods_seen = u64::MAX;
        self.stickers.clear();
        self.frozen_at = 0;
        // Maps for one screen all have the same grid, so the frost still fits.
        self.engrave(map);
    }

    /// The width of a hairline: constants in the drawing are for a map 720 units high.
    fn hair(map: &Map) -> f32 {
        map.unit / 8.0
    }

    /// Draws what never changes: paper, sea, coast, hills, compass and border.
    fn engrave(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let (w, h) = (map.width, map.height);
        let grid = map.land.grid;
        let mut rng = Rng((map.land.elevation[grid.len() / 2].to_bits()) | 1);
        self.base
            .fill(Color::from_rgba8(PAPER.0, PAPER.1, PAPER.2, 255));
        let to = Transform::from_scale(self.scale, self.scale);
        let mut pen = Pen {
            on: &mut self.base,
            to,
        };

        for _ in 0..(w * h / (60.0 * k * k)) as usize {
            let (color, alpha) = if rng.next() < 0.5 {
                ((100, 70, 35), 0.08)
            } else {
                ((255, 250, 230), 0.14)
            };
            let area = Area {
                x: rng.next() * w,
                y: rng.next() * h,
                w: rng.between(0.5, 2.0) * k,
                h: rng.between(0.5, 2.0) * k,
            };
            pen.rect(area, color, alpha);
        }
        // Foxing.
        for _ in 0..26 {
            let (x, y) = (rng.next() * w, rng.next() * h);
            let r = rng.between(20.0, 140.0) * k;
            let stops = vec![
                GradientStop::new(0.0, Color::from_rgba8(140, 95, 45, 23)),
                GradientStop::new(1.0, Color::from_rgba8(140, 95, 45, 0)),
            ];
            let center = tiny_skia::Point::from_xy(x, y);
            if let Some(shader) = RadialGradient::new(
                center,
                center,
                r,
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) && let Some(rect) = Rect::from_xywh(x - r, y - r, r * 2.0, r * 2.0)
            {
                let stain = Paint {
                    shader,
                    ..Paint::default()
                };
                pen.on.fill_rect(rect, &stain, pen.to, None);
            }
        }

        let sea = water(map);
        if let Some(sea) = &sea {
            pen.fill_path(sea, SEA, 0.74);
        }

        // Lines of bearing from the compass, over open water only.
        if let Some(mut open) = Mask::new(pen.on.width(), pen.on.height()) {
            let mut b = PathBuilder::new();
            for i in 0..grid.len() {
                if map.land.sea[i] && map.land.offshore[i] > 2.0 {
                    let c = grid.center(i);
                    if let Some(r) = Rect::from_xywh(
                        c.x - grid.cell / 2.0,
                        c.y - grid.cell / 2.0,
                        grid.cell + 0.5,
                        grid.cell + 0.5,
                    ) {
                        b.push_rect(r);
                    }
                }
            }
            if let Some(path) = b.finish() {
                open.fill_path(&path, FillRule::Winding, false, pen.to);
                let mut rays = PathBuilder::new();
                for n in 0..32 {
                    let a = n as f32 * PI / 16.0;
                    rays.move_to(map.rose.x, map.rose.y);
                    rays.line_to(
                        map.rose.x + a.cos() * w * 2.0,
                        map.rose.y + a.sin() * w * 2.0,
                    );
                }
                if let Some(rays) = rays.finish() {
                    pen.on.stroke_path(
                        &rays,
                        &paint(INK, 0.2),
                        &stroke(0.6 * k),
                        pen.to,
                        Some(&open),
                    );
                }
            }
        }

        // The coast, and the engraver's lines in the water around it.
        if let Some(coast) = contour(map, &map.land.elevation, 0.0) {
            pen.stroke_path(&coast, INK, 1.0, &round(1.5 * k));
        }
        let offshore: Vec<f32> = map.land.offshore.iter().map(|&d| d as f32).collect();
        for (d, alpha) in [
            (0.9, 0.55),
            (1.9, 0.42),
            (3.1, 0.3),
            (4.6, 0.2),
            (6.6, 0.12),
        ] {
            if let Some(line) = contour(map, &offshore, d) {
                pen.stroke_path(&line, INK, alpha, &round(0.7 * k));
            }
        }
        for i in 0..grid.len() {
            if !map.land.sea[i] && map.land.by_the_sea(i) && rng.next() < 0.7 {
                let c = grid.center(i);
                let area = Area {
                    x: c.x + rng.between(-grid.cell, grid.cell) / 2.0,
                    y: c.y + rng.between(-grid.cell, grid.cell) / 2.0,
                    w: k,
                    h: k,
                };
                pen.rect(area, INK, 0.45);
            }
        }

        // Hills, from north to south so that nearer ones overlap.
        let mut y = 0.0;
        while y < h {
            let mut x = 0.0;
            while x < w {
                let at = point(x + rng.between(-u, u) * 0.7, y + rng.between(-u, u) * 0.5);
                let i = grid.at(at);
                let e = map.land.elevation[i];
                if !map.land.sea[i] && e > 0.4 && !map.wet[i] && map.free(at) {
                    let s = u * (0.8 + ((e - 0.4) * 4.0).min(1.3));
                    let top = s * rng.between(0.8, 1.15);
                    let lean = rng.between(-0.2, 0.2) * s;
                    let mut b = PathBuilder::new();
                    b.move_to(at.x - s, at.y);
                    b.quad_to(at.x - s * 0.35, at.y - top * 0.5, at.x + lean, at.y - top);
                    b.quad_to(at.x + s * 0.45, at.y - top * 0.45, at.x + s, at.y);
                    if let Some(path) = b.finish() {
                        pen.fill_path(&path, PAPER, 1.0);
                        pen.stroke_path(&path, INK, 1.0, &stroke(k));
                    }
                    pen.draw(INK, 1.0, &stroke(0.6 * k), |b| {
                        for n in 1..6 {
                            let t = n as f32 / 6.0;
                            let px = at.x + lean + (s - lean) * t * 0.9;
                            b.move_to(px, at.y - top * (1.0 - t) * 0.85);
                            b.line_to(px - s * 0.14, at.y - top * 0.05);
                        }
                    });
                }
                x += u * 3.8;
            }
            y += u * 2.6;
        }

        self.engrave_frame(map);
        self.chart_the_cold(map);
    }

    /// Where the frost comes first: the north and the heights, and the sea from its shores.
    fn chart_the_cold(&mut self, map: &Map) {
        let grid = map.land.grid;
        let mut rng = Rng(grid.len() as u32);
        let patchy = Noise::new(&mut rng);
        self.freezes = (0..grid.len())
            .map(|i| {
                let c = grid.center(i);
                let south = c.y / map.height;
                let patch = (patchy.at(c.x / 60.0, c.y / 60.0) - 0.5) * 0.5;
                if map.land.sea[i] {
                    0.3 + map.land.offshore[i] as f32 * 0.055 + south * 0.3 + patch
                } else {
                    (0.2 + south * 0.55 - map.land.elevation[i] * 0.5 + patch).clamp(0.03, 0.85)
                }
            })
            .collect();
        let margin = map.unit * 1.2;
        self.inside.clear();
        if let Some(rect) = Rect::from_xywh(
            margin,
            margin,
            map.width - margin * 2.0,
            map.height - margin * 2.0,
        ) {
            self.inside.fill_path(
                &PathBuilder::from_rect(rect),
                FillRule::Winding,
                true,
                Transform::from_scale(self.scale, self.scale),
            );
        }
    }

    /// Lays snow on the land and ice on the water, as far as the cold has come.
    fn freeze(&mut self, map: &Map) {
        let step = (map.cold() * 64.0).ceil() as u32;
        if step == 0 || step == self.frozen_at {
            return;
        }
        self.frozen_at = step;
        let cold = step as f32 / 64.0;
        self.frozen.data_mut().copy_from_slice(self.ground.data());
        for (i, pixel) in self.frost.pixels_mut().iter_mut().enumerate() {
            let come = ((cold * 1.12 - self.freezes[i]) / 0.14).clamp(0.0, 1.0);
            let (color, most) = if map.land.sea[i] {
                (ICE, 0.82)
            } else {
                (SNOW, 0.8)
            };
            let alpha = (come * most * 255.0) as u8;
            *pixel = ColorU8::from_rgba(color.0, color.1, color.2, alpha).premultiply();
        }
        let cell = map.land.grid.cell * self.scale;
        self.frozen.draw_pixmap(
            0,
            0,
            self.frost.as_ref(),
            &PixmapPaint {
                quality: FilterQuality::Bilinear,
                ..PixmapPaint::default()
            },
            Transform::from_scale(cell, cell),
            Some(&self.inside),
        );
        if let Some(coast) = contour(map, &map.land.elevation, 0.0) {
            self.frozen.stroke_path(
                &coast,
                &paint(INK, cold * 0.75),
                &round(1.5 * Self::hair(map)),
                Transform::from_scale(self.scale, self.scale),
                Some(&self.inside),
            );
        }
    }

    /// Darkness over the whole country, lamps in the towns that still live, and falling snow.
    fn nightfall(&mut self, map: &Map) {
        let cold = map.cold();
        if cold <= 0.0 {
            return;
        }
        darken(&mut self.frame, cold * 0.8);

        let u = map.unit;
        let clock = map.clock as f32;
        let glow_size = self.glow.width() as f32;
        for town in map.towns.iter().filter(|t| t.dead.is_none()) {
            let flicker = 1.0 + 0.07 * (clock * 5.0 + town.id as f32 * 1.7).sin();
            let reach = u * (3.0 + f32::from(town.size) * 1.5) * flicker;
            let k = reach * 2.0 * self.scale / glow_size;
            self.frame.draw_pixmap(
                0,
                0,
                self.glow.as_ref(),
                &PixmapPaint {
                    opacity: cold,
                    blend_mode: BlendMode::Screen,
                    quality: FilterQuality::Bilinear,
                },
                Transform::from_row(
                    k,
                    0.0,
                    0.0,
                    k,
                    (town.at.x - reach) * self.scale,
                    (town.at.y - u * 0.5 - reach) * self.scale,
                ),
                None,
            );
            let mut pen = self.pen();
            let windows = [
                (0.0, -0.3),
                (-1.1, 0.0),
                (1.1, -0.1),
                (-0.5, 0.7),
                (0.7, 0.8),
            ];
            for &(x, y) in &windows[..usize::from(town.size + 1).min(windows.len())] {
                let at = point(town.at.x + x * u, town.at.y + y * u);
                pen.circle(at, u * 0.22, (255, 214, 120), cold);
            }
        }

        // Snow, blown a little from the west.
        let (w, h) = (map.width, map.height);
        let mut rng = Rng(77);
        let mut pen = self.pen();
        pen.fill(SNOW, 0.75 * cold, |b| {
            for n in 0..(700.0 * cold) as usize {
                let (x, y) = (rng.next(), rng.next());
                let speed = rng.between(0.6, 1.4);
                let sway = (clock * speed + n as f32).sin() * u * 0.8;
                let x = (x * w + clock * u * 0.9 * speed + sway).rem_euclid(w);
                let y = (y * h + clock * u * 2.2 * speed).rem_euclid(h);
                b.push_circle(x, y, u * 0.11 * speed);
            }
        });
    }

    fn engrave_frame(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let (w, h) = (map.width, map.height);
        let to = Transform::from_scale(self.scale, self.scale);
        let mut pen = Pen {
            on: &mut self.base,
            to,
        };

        // The compass rose.
        let at = map.rose;
        let r = u * 6.0;
        for ring in [r * 0.72, r * 0.62] {
            pen.draw(INK, 1.0, &stroke(0.8 * k), |b| {
                b.push_circle(at.x, at.y, ring)
            });
        }
        for (n, length, turn) in [
            (8, r * 0.55, PI / 8.0),
            (4, r * 0.75, PI / 4.0),
            (4, r, 0.0),
        ] {
            for point_of in 0..n {
                let angle = turn + point_of as f32 * TAU / n as f32;
                let (sin, cos) = angle.sin_cos();
                let turned = |x: f32, y: f32| (at.x + x * cos - y * sin, at.y + x * sin + y * cos);
                for half in [-1.0, 1.0] {
                    let mut b = PathBuilder::new();
                    b.move_to(at.x, at.y);
                    let side = turned(half * length * 0.13, -length * 0.2);
                    b.line_to(side.0, side.1);
                    let tip = turned(0.0, -length);
                    b.line_to(tip.0, tip.1);
                    b.close();
                    if let Some(path) = b.finish() {
                        pen.fill_path(&path, if half < 0.0 { INK } else { PAPER }, 1.0);
                        pen.stroke_path(&path, INK, 1.0, &stroke(0.8 * k));
                    }
                }
            }
        }
        if let Some(n) = self
            .type_
            .line("N", u * 1.9, Face::Roman, at.x, at.y - r - u * 0.5)
        {
            pen.fill_path(&n, INK, 1.0);
        }

        // The neat line and graduated border.
        let m = u * 1.2;
        for (inset, width) in [(m * 0.4, 1.4 * k), (m, 0.7 * k)] {
            let area = Area {
                x: inset,
                y: inset,
                w: w - inset * 2.0,
                h: h - inset * 2.0,
            };
            pen.frame(area, INK, width);
        }
        let mut x = m;
        let mut n = 0;
        while x < w - m {
            if n % 2 == 1 {
                for y in [m * 0.4, h - m] {
                    let long = (u * 3.0).min(w - m - x);
                    pen.rect(
                        Area {
                            x,
                            y,
                            w: long,
                            h: m * 0.6,
                        },
                        INK,
                        1.0,
                    );
                }
            }
            x += u * 3.0;
            n += 1;
        }
        let mut y = m;
        let mut n = 0;
        while y < h - m {
            if n % 2 == 1 {
                for x in [m * 0.4, w - m] {
                    let long = (u * 3.0).min(h - m - y);
                    pen.rect(
                        Area {
                            x,
                            y,
                            w: m * 0.6,
                            h: long,
                        },
                        INK,
                        1.0,
                    );
                }
            }
            y += u * 3.0;
            n += 1;
        }
    }

    /// Tints the borders, keeping the previous ones so that the change can fade across.
    fn tint(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let grid = map.land.grid;
        std::mem::swap(&mut self.borders, &mut self.older);
        self.borders.fill(Color::TRANSPARENT);
        let to = Transform::from_scale(self.scale, self.scale);
        let mut pen = Pen {
            on: &mut self.borders,
            to,
        };
        for (n, realm) in map.realms.iter().enumerate() {
            let color = TINTS[realm.tint];
            let field = map.hold(n);
            let mut wash = PathBuilder::new();
            for i in 0..grid.len() {
                if map.owner[i] == Some(n as u8) && !map.land.sea[i] {
                    let c = grid.center(i);
                    if let Some(r) = Rect::from_xywh(
                        c.x - grid.cell / 2.0,
                        c.y - grid.cell / 2.0,
                        grid.cell,
                        grid.cell,
                    ) {
                        wash.push_rect(r);
                    }
                }
            }
            if let Some(path) = wash.finish() {
                let mut flat = paint(color, 0.09);
                // Smoothed edges would leave seams between neighbouring cells.
                flat.anti_alias = false;
                pen.on
                    .fill_path(&path, &flat, FillRule::Winding, pen.to, None);
            }
            for (level, alpha) in [(0.68, 0.5), (0.86, 0.22)] {
                if let Some(band) = contour(map, &field, level) {
                    pen.stroke_path(&band, color, alpha, &round(u * 1.1));
                }
            }
            if let Some(edge) = contour(map, &field, 0.5) {
                pen.stroke_path(&edge, INK, 0.55, &round(1.1 * k));
            }
        }
        // Trim away whatever strayed over the sea.
        if let Some(sea) = water(map) {
            let mut clear = paint((0, 0, 0), 1.0);
            clear.blend_mode = BlendMode::DestinationOut;
            pen.on
                .fill_path(&sea, &clear, FillRule::Winding, pen.to, None);
        }
    }

    fn tree(sprite: &mut Pen, at: Point, s: f32, k: f32) {
        let crown = point(at.x, at.y - s);
        sprite.draw(INK, 0.75, &stroke(0.7 * k), |b| {
            b.move_to(at.x, at.y);
            b.line_to(at.x, at.y - s * 0.5);
        });
        sprite.circle(crown, s * 0.62, (0xcf, 0xc6, 0x99), 1.0);
        sprite.draw(INK, 0.75, &stroke(0.7 * k), |b| {
            b.push_circle(crown.x, crown.y, s * 0.62);
            // A shaded side, and a shadow on the ground.
            b.move_to(crown.x + s * 0.3, crown.y - s * 0.21);
            b.quad_to(
                crown.x + s * 0.5,
                crown.y + s * 0.3,
                crown.x - s * 0.05,
                crown.y + s * 0.38,
            );
            b.move_to(at.x, at.y);
            b.line_to(at.x + s * 0.9, at.y);
        });
    }

    /// The borders and woods over the unchanging sheet.
    fn lay_ground(&mut self, map: &Map) {
        if self.borders_seen != map.borders_drawn {
            self.tint(map);
            self.borders_seen = map.borders_drawn;
            self.woods_seen = u64::MAX;
        }
        let swap = ((map.clock - map.repainted) / REDRAWING).clamp(0.0, 1.0) as f32;
        let moving = swap < 1.0;
        if self.woods_seen == map.woods_drawn && !moving && !self.between {
            return;
        }
        self.woods_seen = map.woods_drawn;
        self.between = moving;
        self.frozen_at = 0;
        self.ground.data_mut().copy_from_slice(self.base.data());
        let whole = |opacity| PixmapPaint {
            opacity,
            ..PixmapPaint::default()
        };
        if moving {
            self.ground.draw_pixmap(
                0,
                0,
                self.older.as_ref(),
                &whole(1.0 - swap),
                Transform::identity(),
                None,
            );
        }
        self.ground.draw_pixmap(
            0,
            0,
            self.borders.as_ref(),
            &whole(swap),
            Transform::identity(),
            None,
        );

        // Trees of three sizes, drawn once and then stamped.
        let (u, k) = (map.unit, Self::hair(map));
        let side = (u * 3.0 * self.scale).ceil().max(4.0) as u32;
        let foot = (side as f32 * 0.35, side as f32 * 0.8);
        let sprites: Vec<Pixmap> = (0..3)
            .filter_map(|v| {
                let mut sprite = Pixmap::new(side, side)?;
                let to = Transform::from_row(self.scale, 0.0, 0.0, self.scale, foot.0, foot.1);
                let mut pen = Pen {
                    on: &mut sprite,
                    to,
                };
                Self::tree(&mut pen, point(0.0, 0.0), u * (0.5 + v as f32 * 0.08), k);
                Some(sprite)
            })
            .collect();
        let grid = map.land.grid;
        for y in (1..grid.rows).step_by(2) {
            for x in ((y >> 1) % 2..grid.cols).step_by(2) {
                let i = grid.index(x, y);
                if !map.forest[i] {
                    continue;
                }
                let v = (x * 7 + y * 13) % 11;
                let c = grid.center(i);
                let at = point(
                    c.x + (v as f32 - 5.0) * 0.35 * k,
                    c.y + (((v * 3) % 7) as f32 - 3.0) * 0.5 * k,
                );
                if let Some(sprite) = sprites.get(v % 3)
                    && map.free(at)
                {
                    self.ground.draw_pixmap(
                        (at.x * self.scale - foot.0).round() as i32,
                        (at.y * self.scale - foot.1).round() as i32,
                        sprite.as_ref(),
                        &PixmapPaint::default(),
                        Transform::identity(),
                        None,
                    );
                }
            }
        }
    }

    /// Draws the map as it is now into `frame`.
    pub fn paint(&mut self, map: &Map) {
        self.lay_ground(map);
        self.freeze(map);
        let sheet = if map.cold() > 0.0 {
            &self.frozen
        } else {
            &self.ground
        };
        self.frame.data_mut().copy_from_slice(sheet.data());
        self.courses(map);
        self.events(map);
        self.marks(map);
        self.towns(map);
        self.nightfall(map);
        self.dark = map.cold();
        self.lettering(map);
        self.title(map);
        self.banner(map);
    }

    fn pen(&mut self) -> Pen<'_> {
        Pen {
            to: Transform::from_scale(self.scale, self.scale),
            on: &mut self.frame,
        }
    }

    /// Old river beds, rivers and roads.
    fn courses(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let cold = map.cold();
        let thaw = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * cold) as u8;
        let water = (
            thaw(RIVER.0, SNOW.0),
            thaw(RIVER.1, SNOW.1),
            thaw(RIVER.2, SNOW.2),
        );
        let mut pen = self.pen();
        for ghost in &map.ghosts {
            let fade = 0.7 * (1.0 - (map.clock - ghost.born) / 120.0) as f32;
            pen.line(&ghost.path, INK, fade, &dashed(k, 2.0 * k, 4.0 * k));
        }
        for river in &map.rivers {
            let n = river.path.len();
            for (color, extra) in [(INK, 1.6 * k), (water, 0.0)] {
                // Wider toward the mouth.
                for part in 0..6 {
                    let width = u * (0.12 + part as f32 * 0.09) + extra;
                    let (a, b) = (n * part / 6, n.min(n * (part + 1) / 6 + 1));
                    pen.line(&river.path[a..b], color, 1.0, &round(width));
                }
            }
        }
        for road in &map.roads {
            let n = (road.path.len() as f32 * progress(map, road.inked)).ceil() as usize;
            let path = &road.path[..n.min(road.path.len())];
            match road.gone {
                Some(gone) => {
                    let fade = 0.28 * (1.0 - (map.clock - gone) / 90.0) as f32;
                    pen.line(path, INK, fade, &dashed(0.8 * k, k, 5.0 * k));
                }
                None => pen.line(path, RED, 0.85, &dashed(1.3 * k, 6.0 * k, 3.0 * k)),
            }
        }
    }

    /// The march, the flight or the voyage in hand, and the tracks of those just ended.
    fn events(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let clock = map.clock as f32;
        let mut pen = self.pen();
        for event in map.past.iter().chain(&map.focus) {
            let fade = event
                .done
                .filter(|_| map.focus.as_ref().is_none_or(|f| !std::ptr::eq(f, event)))
                .map_or(1.0, |d| (1.0 - (map.clock - d) / 25.0).max(0.0) as f32);
            let alpha = 0.85 * fade;
            let n = ((event.path.len() as f32 * event.along()).ceil() as usize)
                .clamp(2.min(event.path.len()), event.path.len());
            if n < 2 {
                continue;
            }
            let travelled = &event.path[..n];
            let head = travelled[n - 1];
            let tail = travelled[n.saturating_sub(5)];
            let angle = (head.y - tail.y).atan2(head.x - tail.x);
            let color = match event.kind {
                EventKind::Orcs { .. } => (0x4f, 0x1c, 0x14),
                EventKind::Dragon { .. } => RED,
                EventKind::Voyage { .. } => INK,
            };
            match event.kind {
                EventKind::Orcs { .. } => {
                    let mut how = round(u * 0.6);
                    how.dash = StrokeDash::new(vec![u * 1.6, u * 0.8], 0.0);
                    pen.line(travelled, color, alpha, &how);
                    // The war camp they set out from.
                    let camp = event.path[0];
                    pen.fill(color, alpha, |b| {
                        for (dx, dy) in [(-1.6, 0.2), (0.0, -0.6), (1.6, 0.4)] {
                            let at = point(camp.x + dx * u, camp.y + dy * u);
                            shape(b, at, u, &[(-1.0, 0.6), (0.0, -1.0), (1.0, 0.6)]);
                        }
                    });
                }
                _ => pen.line(travelled, color, alpha, &dashed(1.4 * k, 2.0 * k, 5.0 * k)),
            }
            if event.done.is_some() {
                continue;
            }
            match event.kind {
                EventKind::Orcs { .. } => {
                    let (sin, cos) = angle.sin_cos();
                    let turned = |x: f32, y: f32| {
                        (
                            head.x + (x * cos - y * sin) * u,
                            head.y + (x * sin + y * cos) * u,
                        )
                    };
                    pen.fill(color, alpha, |b| {
                        let (a, c, d) = (turned(1.5, 0.0), turned(-0.5, -1.0), turned(-0.5, 1.0));
                        b.move_to(a.0, a.1);
                        b.line_to(c.0, c.1);
                        b.line_to(d.0, d.1);
                        b.close();
                    });
                    pen.draw(INK, 1.0, &stroke(1.4 * k), |b| {
                        b.move_to(head.x, head.y);
                        b.line_to(head.x, head.y - u * 3.4);
                    });
                    let wave = (clock * 3.8).sin() * 0.25;
                    pen.fill((0x1d, 0x17, 0x12), 1.0, |b| {
                        shape(b, head, u, &[(0.0, -3.4), (2.2, -2.9 + wave), (0.0, -2.0)]);
                    });
                }
                EventKind::Voyage { .. } => {
                    let s = u * 1.25;
                    let bob = (clock * 2.4).sin() * u * 0.18;
                    let way = if angle.cos() < 0.0 { -1.0 } else { 1.0 };
                    let at = |x: f32, y: f32| (head.x + x * s * way, head.y + bob + y * s);
                    pen.fill(INK, 1.0, |b| {
                        for (n, (x, y)) in [(-1.5, -0.2), (1.6, -0.3), (0.9, 0.55), (-1.0, 0.55)]
                            .into_iter()
                            .enumerate()
                        {
                            let p = at(x, y);
                            if n == 0 {
                                b.move_to(p.0, p.1);
                            } else {
                                b.line_to(p.0, p.1);
                            }
                        }
                        b.close();
                    });
                    for (x, top) in [(-0.65, -1.7), (0.45, -2.2)] {
                        pen.draw(INK, 1.0, &stroke(1.1 * k), |b| {
                            let (a, c) = (at(x, -0.2), at(x, top - 0.2));
                            b.move_to(a.0, a.1);
                            b.line_to(c.0, c.1);
                        });
                        let mut b = PathBuilder::new();
                        let (a, c, d) = (at(x, top), at(x + 1.1, (top - 0.45) / 2.0), at(x, -0.5));
                        b.move_to(a.0, a.1);
                        b.quad_to(c.0, c.1, d.0, d.1);
                        b.close();
                        if let Some(sail) = b.finish() {
                            pen.fill_path(&sail, PAPER, 1.0);
                            pen.stroke_path(&sail, INK, 1.0, &stroke(1.1 * k));
                        }
                    }
                }
                EventKind::Dragon { .. } => {
                    let flap = (clock * 4.5).sin();
                    let s = u * 1.3;
                    let way = if angle.cos() < 0.0 { -1.0 } else { 1.0 };
                    let at = |x: f32, y: f32| (head.x + x * s * way, head.y + y * s);
                    pen.fill(color, alpha, |b| {
                        let start = at(2.0, -0.3);
                        b.move_to(start.0, start.1);
                        for (c, e) in [
                            ((0.6, -0.2), (0.2, -0.1)),
                            ((-0.2, -1.6 - flap), (-1.6, -1.3 - flap)),
                            ((-0.8, -0.5), (-0.6, 0.2)),
                            ((-1.6, 0.3), (-2.4, -0.2)),
                            ((-1.2, 0.9), (0.4, 0.45)),
                            ((1.1, -0.05), (2.0, -0.3)),
                        ] {
                            let (c, e) = (at(c.0, c.1), at(e.0, e.1));
                            b.quad_to(c.0, c.1, e.0, e.1);
                        }
                        b.close();
                    });
                }
            }
        }
    }

    fn marks(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let clock = map.clock as f32;
        let mut pen = self.pen();
        for mark in &map.marks {
            let part = progress(map, mark.inked);
            if part > 0.0 {
                Self::symbol(&mut pen, mark, u, k, clock, (part * 1.5).min(1.0));
            }
        }
    }

    fn symbol(pen: &mut Pen, mark: &Mark, u: f32, k: f32, clock: f32, alpha: f32) {
        let s = u * 1.15;
        let at = mark.at;
        let thin = stroke(1.1 * k);
        let lines = |pen: &mut Pen, color: Rgb, how: &Stroke, runs: &[&[(f32, f32)]]| {
            pen.draw(color, alpha, how, |b| {
                for run in runs {
                    for (n, &(x, y)) in run.iter().enumerate() {
                        if n == 0 {
                            b.move_to(at.x + x * s, at.y + y * s);
                        } else {
                            b.line_to(at.x + x * s, at.y + y * s);
                        }
                    }
                }
            });
        };
        let p = |x: f32, y: f32| point(at.x + x * s, at.y + y * s);
        match mark.kind {
            MarkKind::Wreck => lines(
                pen,
                INK,
                &thin,
                &[
                    &[
                        (-1.4, -0.1),
                        (-0.8, 0.6),
                        (0.8, 0.6),
                        (1.5, -0.5),
                        (-1.4, -0.1),
                    ],
                    &[(-0.2, 0.1), (0.5, -1.8)],
                    &[(-0.3, -1.2), (0.9, -0.8)],
                    &[
                        (-2.0, 0.7),
                        (-1.3, 0.5),
                        (-0.6, 0.8),
                        (0.2, 0.6),
                        (1.0, 0.8),
                        (1.9, 0.6),
                    ],
                ],
            ),
            MarkKind::Battle => lines(
                pen,
                INK,
                &thin,
                &[
                    &[(1.0, 0.8), (-1.0, -1.0)],
                    &[(0.9, 0.1), (0.2, 0.8)],
                    &[(-1.0, 0.8), (1.0, -1.0)],
                    &[(-0.9, 0.1), (-0.2, 0.8)],
                ],
            ),
            MarkKind::Light => {
                lines(
                    pen,
                    INK,
                    &thin,
                    &[&[
                        (-0.5, 0.6),
                        (-0.3, -1.2),
                        (0.3, -1.2),
                        (0.5, 0.6),
                        (-0.5, 0.6),
                    ]],
                );
                pen.circle(p(0.0, -1.5), s * 0.3, RED, alpha);
                let glow = alpha * (0.5 + 0.5 * (clock * 1.4).sin());
                pen.draw(INK, glow, &thin, |b| {
                    for n in [-3.0, -1.0, 1.0, 3.0_f32] {
                        let (sin, cos) = (n * 0.4).sin_cos();
                        let (a, c) = (
                            p(sin * 0.7, -1.5 - cos * 0.7),
                            p(sin * 1.5, -1.5 - cos * 1.5),
                        );
                        b.move_to(a.x, a.y);
                        b.line_to(c.x, c.y);
                    }
                });
            }
            MarkKind::Mill => {
                lines(
                    pen,
                    INK,
                    &thin,
                    &[&[
                        (-0.5, 0.6),
                        (-0.35, -0.6),
                        (0.35, -0.6),
                        (0.5, 0.6),
                        (-0.5, 0.6),
                    ]],
                );
                let turn = clock * 0.4;
                pen.draw(INK, alpha, &thin, |b| {
                    for n in 0..4 {
                        let (sin, cos) = (turn + n as f32 * FRAC_PI_2).sin_cos();
                        let (a, c) = (p(0.0, -0.7), p(cos * 1.2, -0.7 + sin * 1.2));
                        b.move_to(a.x, a.y);
                        b.line_to(c.x, c.y);
                    }
                });
            }
            MarkKind::Stones => pen.draw(INK, alpha, &thin, |b| {
                for (x, y) in [(-1.0, 0.0), (-0.35, -0.45), (0.4, -0.35), (1.0, 0.1)] {
                    let c = p(x - 0.15, y - 0.3);
                    if let Some(r) = Rect::from_xywh(c.x, c.y, s * 0.3, s * 0.7) {
                        b.push_rect(r);
                    }
                }
            }),
            MarkKind::Serpent => {
                pen.draw(INK, alpha, &stroke(2.0 * k), |b| {
                    for n in [-1.3, 0.0, 1.3] {
                        let (a, c) = (p(n - 0.55, 0.0), p(n + 0.55, 0.0));
                        let top = at.y - s * 0.75;
                        b.move_to(a.x, a.y);
                        b.cubic_to(a.x, top, c.x, top, c.x, c.y);
                    }
                    let (a, c, d) = (p(1.9, 0.0), p(2.6, -1.8), p(3.0, -1.0));
                    b.move_to(a.x, a.y);
                    b.quad_to(c.x, c.y, d.x, d.y);
                });
                pen.circle(p(3.05, -0.95), s * 0.22, INK, alpha);
                lines(
                    pen,
                    INK,
                    &stroke(2.0 * k),
                    &[&[(-1.85, 0.0), (-2.5, -0.5), (-2.3, 0.1)]],
                );
            }
            MarkKind::Lair => {
                let mut b = PathBuilder::new();
                let (a, c, d) = (p(-1.5, 0.7), p(0.0, -2.0), p(1.5, 0.7));
                b.move_to(a.x, a.y);
                b.quad_to(c.x, c.y, d.x, d.y);
                b.close();
                if let Some(path) = b.finish() {
                    pen.fill_path(&path, INK, alpha);
                }
                for side in [-0.3, 0.3] {
                    pen.circle(p(side, 0.0), s * 0.14, RED, alpha);
                }
            }
            MarkKind::Fire => {
                for (dx, big) in [(-0.9, 0.7), (0.0, 1.2), (0.9, 0.8)] {
                    let lick = 1.0 + 0.15 * (clock * 6.0 + dx * 4.0).sin();
                    let mut b = PathBuilder::new();
                    let start = p(dx, 0.6);
                    b.move_to(start.x, start.y);
                    let (c1, c2, tip) = (
                        p(dx - 0.8 * big, 0.2),
                        p(dx - 0.1, -0.4),
                        p(dx, -1.5 * big * lick),
                    );
                    b.cubic_to(c1.x, c1.y, c2.x, c2.y, tip.x, tip.y);
                    let (c1, c2) = (p(dx + 0.2, -0.5), p(dx + 0.8 * big, 0.0));
                    b.cubic_to(c1.x, c1.y, c2.x, c2.y, start.x, start.y);
                    b.close();
                    if let Some(path) = b.finish() {
                        pen.fill_path(&path, RED, alpha);
                    }
                }
            }
            MarkKind::Plague => lines(
                pen,
                RED,
                &stroke(2.4 * k),
                &[&[(0.0, -1.3), (0.0, 0.9)], &[(-0.8, -0.6), (0.8, -0.6)]],
            ),
            MarkKind::Fort => lines(
                pen,
                INK,
                &thin,
                &[
                    &[
                        (-1.2, 0.7),
                        (-1.2, -0.9),
                        (-0.7, -0.9),
                        (-0.7, -0.4),
                        (-0.25, -0.4),
                        (-0.25, -0.9),
                        (0.25, -0.9),
                        (0.25, -0.4),
                        (0.7, -0.4),
                        (0.7, -0.9),
                        (1.2, -0.9),
                        (1.2, 0.7),
                        (-1.2, 0.7),
                    ],
                    &[(-0.25, 0.7), (-0.25, 0.2), (0.25, 0.2), (0.25, 0.7)],
                ],
            ),
        }
    }

    fn towns(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let mut pen = self.pen();
        let s = u * 0.85;
        for town in &map.towns {
            let part = progress(map, town.inked);
            if part <= 0.0 {
                continue;
            }
            let at = town.at;
            let dead = town.dead.is_some();
            let alpha = if dead { 0.45 } else { (part * 2.0).min(1.0) };
            let house = |pen: &mut Pen, dx: f32, dy: f32, tall: f32| {
                let (x, y) = (at.x + dx, at.y + dy);
                let wall = Area {
                    x: x - s / 2.0,
                    y: y - s * tall,
                    w: s,
                    h: s * tall,
                };
                pen.rect(wall, PAPER, alpha);
                pen.draw(INK, alpha, &stroke(k), |b| {
                    if let Some(r) = Rect::from_xywh(wall.x, wall.y, wall.w, wall.h) {
                        b.push_rect(r);
                    }
                });
                let mut b = PathBuilder::new();
                b.move_to(x - s * 0.65, y - s * tall);
                b.line_to(x, y - s * (tall + 0.7));
                b.line_to(x + s * 0.65, y - s * tall);
                b.close();
                if let Some(roof) = b.finish() {
                    pen.fill_path(&roof, if dead { PAPER } else { RED }, alpha);
                    pen.stroke_path(&roof, INK, alpha, &stroke(k));
                }
            };
            if town.size == 4
                && let Some(wall) =
                    Rect::from_xywh(at.x - s * 3.0, at.y - s * 2.4, s * 6.0, s * 4.0)
                && let Some(path) = PathBuilder::from_oval(wall)
            {
                pen.stroke_path(&path, INK, alpha, &stroke(k));
            }
            let houses = [
                (0.0, 0.0, 1.0),
                (-1.3, 0.3, 0.9),
                (1.3, 0.2, 0.8),
                (-0.6, 1.2, 0.8),
                (0.8, 1.2, 0.9),
                (0.2, -1.3, 0.8),
                (-1.7, -0.8, 0.7),
            ];
            let count = [1, 3, 5, 7][usize::from(town.size - 1).min(3)];
            for &(dx, dy, tall) in &houses[..count] {
                house(&mut pen, dx * s, dy * s, tall);
            }
            if town.size >= 2 {
                // The church.
                house(&mut pen, 0.0, -s * 0.2, 2.1);
                pen.draw(INK, alpha, &stroke(k), |b| {
                    b.move_to(at.x, at.y - s * 3.2);
                    b.line_to(at.x, at.y - s * 4.2);
                    b.move_to(at.x - s * 0.35, at.y - s * 3.8);
                    b.line_to(at.x + s * 0.35, at.y - s * 3.8);
                });
            }
        }
        // A small crown over each capital.
        for realm in &map.realms {
            let Some(town) = map.town(realm.seat).filter(|t| t.dead.is_none()) else {
                continue;
            };
            let at = point(town.at.x, town.at.y - extent(u, town).1 - u * 0.3);
            let mut b = PathBuilder::new();
            shape(
                &mut b,
                at,
                u * 0.8,
                &[
                    (-1.0, 0.0),
                    (-1.15, -1.1),
                    (-0.5, -0.55),
                    (0.0, -1.35),
                    (0.5, -0.55),
                    (1.15, -1.1),
                    (1.0, 0.0),
                ],
            );
            if let Some(crown) = b.finish() {
                pen.fill_path(&crown, TINTS[realm.tint], 1.0);
                pen.stroke_path(&crown, INK, 1.0, &stroke(0.9 * k));
            }
        }
    }

    /// Text with a halo of paper, or of water, behind it.
    #[allow(clippy::too_many_arguments)]
    fn label(
        &mut self,
        map: &Map,
        text: &str,
        at: Point,
        size: f32,
        face: Face,
        alpha: f32,
        color: Rgb,
    ) {
        let halo = if map.land.sea_at(at) { SEA_HALO } else { PAPER };
        self.stick(map, (text, size, face, color, halo), at, 0.0, alpha);
    }

    /// Letters a line centred on `at`, turned by `angle` about it, keeping the drawing for
    /// the next frame.
    fn stick(
        &mut self,
        map: &Map,
        (text, size, face, color, halo): (&str, f32, Face, Rgb, Rgb),
        at: Point,
        angle: f32,
        alpha: f32,
    ) {
        let (color, halo) = if self.dark > 0.45 {
            let red = color.0 > color.1.saturating_add(40);
            (if red { EMBER } else { PALE }, SHADE)
        } else {
            (color, halo)
        };
        // To the nearest half degree, so that a turned name is not drawn afresh for nothing.
        let turn = (angle * 115.0).round() as i32;
        let key = (text.to_string(), size.to_bits(), face, turn, color, halo);
        // Names being written, and news now past, are not wanted again.
        if self.stickers.len() > 400 {
            self.stickers.clear();
        }
        let sticker = self.stickers.entry(key).or_insert_with(|| {
            let (sin, cos) = (turn as f32 / 115.0).sin_cos();
            let edge = 3.5 * Self::hair(map);
            // A turned line is lettered about its middle, and a level one from its foot.
            let drop = if turn == 0 { 0.0 } else { size * 0.3 };
            let placed = Transform::from_row(cos, sin, -sin, cos, 0.0, 0.0)
                .post_scale(self.scale, self.scale);
            let path = self
                .type_
                .line(text, size, face, 0.0, drop)?
                .transform(placed)?;
            let room = edge * self.scale / 2.0 + 2.0;
            let bounds = path.bounds();
            let (left, top) = (
                (bounds.left() - room).floor(),
                (bounds.top() - room).floor(),
            );
            let mut picture = Pixmap::new(
                (bounds.right() + room - left).ceil() as u32,
                (bounds.bottom() + room - top).ceil() as u32,
            )?;
            let to = Transform::from_translate(-left, -top);
            picture.stroke_path(
                &path,
                &paint(halo, 0.9),
                &round(edge * self.scale),
                to,
                None,
            );
            picture.fill_path(&path, &paint(color, 1.0), FillRule::Winding, to, None);
            Some(Sticker { picture, left, top })
        });
        if let Some(sticker) = sticker {
            self.frame.draw_pixmap(
                (at.x * self.scale + sticker.left).round() as i32,
                (at.y * self.scale + sticker.top).round() as i32,
                sticker.picture.as_ref(),
                &PixmapPaint {
                    opacity: alpha.clamp(0.0, 1.0),
                    ..PixmapPaint::default()
                },
                Transform::identity(),
                None,
            );
        }
    }

    /// Tries below, above, right and left of a symbol that reaches `(rx, up, down)` from `at`.
    /// Returns the middle of the line's foot, and takes the room.
    fn place(
        &mut self,
        map: &Map,
        at: Point,
        (rx, up, down): (f32, f32, f32),
        (w, h): (f32, f32),
    ) -> Option<Point> {
        let u = map.unit;
        for gap in [0.0, u * 1.4] {
            for (dx, dy) in [
                (0.0, down + h / 2.0 + gap),
                (0.0, -up - h / 2.0 - gap),
                (rx + w / 2.0 + gap, 0.0),
                (-rx - w / 2.0 - gap, 0.0),
                (rx + w / 2.0, down + gap),
                (-rx - w / 2.0, down + gap),
                (rx + w / 2.0, -up - gap),
                (-rx - w / 2.0, -up - gap),
            ] {
                let area = Area::around(point(at.x + dx, at.y + dy), w, h);
                if area.x < u * 1.5
                    || area.x + w > map.width - u * 1.5
                    || area.y < u * 1.5
                    || area.y + h > map.height - u * 1.5
                    || self.taken.iter().any(|t| t.overlaps(&area))
                {
                    continue;
                }
                self.taken.push(area);
                return Some(point(at.x + dx, at.y + dy + h * 0.3));
            }
        }
        None
    }

    /// Every name on the map, each where it covers nothing else.
    fn lettering(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let title = map.title;
        self.taken.clear();
        self.taken.push(Area {
            h: title.h + u * 3.0,
            ..title
        });
        self.taken.push(Area {
            x: map.rose.x - u * 7.0,
            y: map.rose.y - u * 8.5,
            w: u * 14.0,
            h: u * 15.5,
        });
        for town in &map.towns {
            let (side, up, down) = extent(u, town);
            self.taken.push(Area {
                x: town.at.x - side,
                y: town.at.y - up,
                w: side * 2.0,
                h: up + down,
            });
        }
        for mark in &map.marks {
            let wide = if mark.kind == MarkKind::Serpent {
                7.0
            } else {
                3.6
            };
            let middle = point(mark.at.x, mark.at.y - u * 0.3);
            self.taken.push(Area::around(middle, u * wide, u * 3.0));
        }
        for realm in &map.realms {
            if let Some(town) = map.town(realm.seat) {
                let middle = point(town.at.x, town.at.y - extent(u, town).1 - u * 0.9);
                self.taken.push(Area::around(middle, u * 2.0, u * 1.3));
            }
        }

        // Realm names go down first, as the largest lettering on the sheet.
        for realm in &map.realms {
            let text = realm.name.to_uppercase();
            let size = u * 2.1;
            let w = self.type_.width(&text, size, Face::Roman) + 4.0 * k;
            let room = realm.spots.iter().find(|p| {
                let area = Area::around(**p, w, size);
                area.x >= u * 2.0
                    && area.x + w <= map.width - u * 2.0
                    && area.y >= u * 2.0
                    && area.y + size <= map.height - u * 6.0
                    && !self.taken.iter().any(|t| t.overlaps(&area))
            });
            if let Some(&p) = room {
                self.taken.push(Area::around(p, w, size));
                let c = TINTS[realm.tint];
                let dark = |v: u8| (f32::from(v) * 0.6) as u8;
                let color = (dark(c.0), dark(c.1), dark(c.2));
                let at = point(p.x, p.y + size * 0.35);
                self.label(map, &text, at, size, Face::Roman, 0.85, color);
            }
        }

        // Older places keep their positions, and newcomers fit in around them.
        for town in &map.towns {
            let part = progress(map, town.inked);
            if part <= 0.0 {
                continue;
            }
            let size = u * (1.8 + f32::from(town.size) * 0.25);
            let (face, full) = if town.size < 3 {
                (Face::Italic, town.name.clone())
            } else {
                (Face::Roman, town.name.to_uppercase())
            };
            let dead = town.dead.is_some();
            let before = town
                .former
                .as_ref()
                .filter(|_| !dead)
                .map(|f| format!("once {f}"));
            let w = self.type_.width(&full, size, face) + 4.0 * k;
            let wide = before
                .as_ref()
                .map_or(w, |b| w.max(self.type_.width(b, size * 0.65, Face::Italic)));
            let second = dead || before.is_some();
            let high = size * if second { 1.8 } else { 1.05 };
            let Some(mut at) = self.place(map, town.at, extent(u, town), (wide, high)) else {
                continue;
            };
            if second {
                at.y -= size * 0.4;
            }
            let alpha = if dead { 0.6 } else { 1.0 };
            self.label(map, &written(&full, part), at, size, face, alpha, INK);
            let under = point(at.x, at.y + size * 0.78);
            if let Some(before) = before {
                self.label(map, &before, under, size * 0.65, Face::Italic, 0.75, INK);
            }
            if dead {
                let mut pen = self.pen();
                pen.draw(RED, 1.0, &stroke(1.2 * k), |b| {
                    b.move_to(at.x - w / 2.0, at.y - size * 0.3);
                    b.line_to(at.x + w / 2.0, at.y - size * 0.35);
                });
                self.label(map, "deserted", under, size * 0.7, Face::Italic, 0.8, RED);
            }
        }

        for mark in &map.marks {
            let part = progress(map, mark.inked);
            if part <= 0.0 {
                continue;
            }
            let size = u * 1.5;
            let side = if mark.kind == MarkKind::Serpent {
                3.5
            } else {
                1.8
            };
            let w = self.type_.width(&mark.label, size, Face::Italic) + 4.0 * k;
            let reach = (u * side, u * 2.0, u * 1.2);
            if let Some(at) = self.place(map, mark.at, reach, (w, size)) {
                let text = written(&mark.label, part);
                self.label(map, &text, at, size, Face::Italic, 0.95, INK);
            }
        }

        if let Some(event) = map.focus.as_ref().filter(|e| e.done.is_none()) {
            self.name_event(map, event);
        }

        // A river's name slides along its course until it finds clear ground.
        for river in &map.rivers {
            let n = river.path.len();
            let size = u * 1.25;
            let w = self.type_.width(&river.name, size, Face::Italic) + 4.0 * k;
            for part in [0.55, 0.4, 0.7, 0.25, 0.85] {
                let m = (n as f32 * part) as usize;
                let (Some(&p), Some(&q)) = (river.path.get(m), river.path.get((m + 12).min(n - 1)))
                else {
                    continue;
                };
                let mut angle = (q.y - p.y).atan2(q.x - p.x);
                if angle.abs() > FRAC_PI_2 {
                    angle -= angle.signum() * PI;
                }
                let (sin, cos) = angle.sin_cos();
                let middle = point(p.x + sin * u * 1.3, p.y - cos * u * 1.3);
                let area = Area::around(
                    middle,
                    cos.abs() * w + sin.abs() * size,
                    sin.abs() * w + cos.abs() * size,
                );
                if !map.free(p) || self.taken.iter().any(|t| t.overlaps(&area)) {
                    continue;
                }
                self.taken.push(area);
                let lettered = (river.name.as_str(), size, Face::Italic, INK, PAPER);
                self.stick(map, lettered, middle, angle, 1.0);
                break;
            }
        }
    }

    /// The name of the host, the dragon or the ship, travelling with it.
    fn name_event(&mut self, map: &Map, event: &Event) {
        let u = map.unit;
        let n = (event.path.len() as f32 * event.along()).ceil() as usize;
        let Some(&head) = event.path.get(n.clamp(1, event.path.len().max(1)) - 1) else {
            return;
        };
        let text = match &event.kind {
            EventKind::Orcs { chief } => format!("Host of {chief}"),
            EventKind::Dragon { name } => name.clone(),
            EventKind::Voyage { ship, .. } => format!("The {ship}"),
        };
        let size = u * 1.7;
        let w = self.type_.width(&text, size, Face::Italic) + u;
        if let Some(at) = self.place(map, head, (u * 2.6, u * 3.6, u * 1.4), (w, size)) {
            self.label(map, &text, at, size, Face::Italic, 1.0, RED);
        }
    }

    /// Fills one line of lettering centred on `x`, without a halo.
    fn words(&mut self, text: &str, x: f32, y: f32, size: f32, face: Face, color: Rgb) {
        if let Some(path) = self.type_.line(text, size, face, x, y) {
            self.pen().fill_path(&path, color, 1.0);
        }
    }

    /// The title block and the calendar in it.
    fn title(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        let b = map.title;
        let mid = b.x + b.w / 2.0;
        let top = b.y + u * 9.0;
        let base = top + u * 5.9;
        {
            let mut pen = self.pen();
            pen.rect(b, PAPER, 1.0);
            pen.frame(b, INK, 1.6 * k);
            let inner = Area {
                x: b.x + 4.0 * k,
                y: b.y + 4.0 * k,
                w: b.w - 8.0 * k,
                h: b.h - 8.0 * k,
            };
            pen.frame(inner, INK, 0.7 * k);
            pen.draw(INK, 1.0, &stroke(0.7 * k), |p| {
                p.move_to(b.x + u * 5.0, top);
                p.line_to(b.x + b.w - u * 5.0, top);
            });
        }
        self.words(
            "A New and Accurate Map of",
            mid,
            b.y + u * 2.7,
            u * 1.5,
            Face::Italic,
            INK,
        );
        self.words(&map.county, mid, b.y + u * 5.6, u * 2.4, Face::Roman, INK);
        self.words(
            "amended from time to time",
            mid,
            b.y + u * 7.6,
            u * 1.3,
            Face::Italic,
            INK,
        );
        let (heading, color) = match &map.focus {
            Some(event) => (format!("{}, {}", event.month(), map.calendar.age), RED),
            None if map.night().is_some() => ("The Long Night".to_string(), RED),
            None => (format!("In the year {}", map.calendar.age), INK),
        };
        self.words(&heading, mid, top + u * 1.7, u * 1.4, Face::Italic, color);
        self.odometer(map, mid, base);
    }

    /// The year rolls over like an odometer: only the digits that change move.
    fn odometer(&mut self, map: &Map, mid: f32, base: f32) {
        let size = map.unit * 5.0;
        let now = map.year.to_string();
        let before = (map.year - 1).to_string();
        let turn = if map.focus.is_some() {
            1.0
        } else {
            (map.owed / 0.35).min(1.0) as f32
        };
        let ease = turn * turn * (3.0 - 2.0 * turn);
        let step = size * 0.62;
        let left = mid - step * (now.len() as f32 - 1.0) / 2.0;

        // Digits are seen only through a window the height of one.
        let window = Area {
            x: map.title.x,
            y: base - size * 0.82,
            w: map.title.w,
            h: size * 1.02,
        };
        let Some(mut mask) = Mask::new(self.frame.width(), self.frame.height()) else {
            return;
        };
        let to = Transform::from_scale(self.scale, self.scale);
        if let Some(rect) = Rect::from_xywh(window.x, window.y, window.w, window.h) {
            mask.fill_path(&PathBuilder::from_rect(rect), FillRule::Winding, true, to);
        }
        for (n, (digit, old)) in now.chars().zip(before.chars()).enumerate() {
            let x = left + n as f32 * step;
            let rolling = digit != old && ease < 1.0;
            let shown: &[(char, f32)] = if rolling {
                &[(old, -ease * size), (digit, (1.0 - ease) * size)]
            } else {
                &[(digit, 0.0)]
            };
            for &(c, drop) in shown {
                if let Some(path) =
                    self.type_
                        .line(&c.to_string(), size, Face::Roman, x, base + drop)
                {
                    self.frame.fill_path(
                        &path,
                        &paint(INK, 1.0),
                        FillRule::Winding,
                        to,
                        Some(&mask),
                    );
                }
            }
        }
    }

    /// The double-bordered banner at the foot of the map.
    fn proclaim(&mut self, map: &Map, text: &str, under: &str) {
        let (u, k) = (map.unit, Self::hair(map));
        let size = u * 2.0;
        let wide = (self.type_.width(text, size, Face::Roman) + size * 3.0).max(u * 40.0);
        let high = size * 3.3;
        let area = Area {
            x: map.width / 2.0 - wide / 2.0,
            y: map.height - high - u * 2.4,
            w: wide,
            h: high,
        };
        let mut pen = self.pen();
        pen.rect(area, PAPER, 1.0);
        pen.frame(area, INK, 1.6 * k);
        let inner = Area {
            x: area.x + 4.0 * k,
            y: area.y + 4.0 * k,
            w: area.w - 8.0 * k,
            h: area.h - 8.0 * k,
        };
        pen.frame(inner, INK, 0.7 * k);
        let mid = map.width / 2.0;
        self.words(text, mid, area.y + size * 1.55, size, Face::Roman, INK);
        self.words(
            under,
            mid,
            area.y + size * 2.6,
            size * 0.7,
            Face::Italic,
            RED,
        );
    }

    /// While time runs slowly a banner says why; otherwise the latest news.
    fn banner(&mut self, map: &Map) {
        let (u, k) = (map.unit, Self::hair(map));
        if let Some(phase) = map.night() {
            let said = match phase {
                Phase::Falling => "The Long Night falls.",
                Phase::Deep => "The Long Night lies upon the land.",
                Phase::Thawing => "The Long Night is ending.",
            };
            let under = map.notes.last().map_or("The world grows cold", |n| &n.text);
            let text = format!("{}{said}", map.stamp());
            self.proclaim(map, &text, under);
        } else if let Some(event) = &map.focus {
            let said = if event.done.is_some() {
                event.result.clone()
            } else {
                format!("{}.", event.title)
            };
            let text = format!("{} {}{said}", event.month(), map.stamp());
            let under = if event.done.is_some() {
                "The years resume their course"
            } else {
                "Time slows as events unfold"
            };
            self.proclaim(map, &text, under);
        } else if let Some(note) = map.notes.last() {
            let t = map.clock - note.born;
            let alpha = (t / 0.7).min((8.0 - t) / 1.5).clamp(0.0, 1.0) as f32;
            let size = u * 1.6;
            let wide = self.type_.width(&note.text, size, Face::Italic) + size * 2.0;
            let area = Area {
                x: map.width / 2.0 - wide / 2.0,
                y: map.height - size * 3.6,
                w: wide,
                h: size * 2.0,
            };
            let text = self.type_.line(
                &note.text,
                size,
                Face::Italic,
                map.width / 2.0,
                map.height - size * 2.25,
            );
            let mut pen = self.pen();
            pen.rect(area, PAPER, alpha);
            pen.draw(INK, alpha, &stroke(0.8 * k), |b| {
                if let Some(r) = Rect::from_xywh(area.x, area.y, area.w, area.h) {
                    b.push_rect(r);
                }
            });
            if let Some(text) = text {
                pen.fill_path(&text, INK, alpha);
            }
        }
    }
}
