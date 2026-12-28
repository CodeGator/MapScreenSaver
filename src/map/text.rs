//! Lettering, drawn as outlines from the fonts that come with Windows.

use ab_glyph::{Font, FontVec, OutlineCurve};
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::{Path, PathBuilder, Transform};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    Roman,
    Italic,
}

struct Lettering {
    font: FontVec,
    /// Each glyph's outline, one unit to the em, with y down.
    glyphs: RefCell<HashMap<u16, Option<Path>>>,
}

impl Lettering {
    /// The first of these fonts that Windows has.
    fn open(names: &[&str]) -> Result<Self, String> {
        let windows = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
        let fonts = std::path::PathBuf::from(windows).join("Fonts");
        names
            .iter()
            .filter_map(|name| std::fs::read(fonts.join(name)).ok())
            .find_map(|data| FontVec::try_from_vec(data).ok())
            .map(|font| Self {
                font,
                glyphs: Default::default(),
            })
            .ok_or_else(|| format!("None of the fonts {names:?} could be read."))
    }

    fn em(&self) -> f32 {
        self.font.units_per_em().unwrap_or(1000.0)
    }

    fn outline(&self, id: ab_glyph::GlyphId) -> Option<Path> {
        self.glyphs
            .borrow_mut()
            .entry(id.0)
            .or_insert_with(|| {
                let outline = self.font.outline(id)?;
                let k = 1.0 / self.em();
                let mut path = PathBuilder::new();
                let mut last = None;
                for curve in outline.curves {
                    let (start, end) = match curve {
                        OutlineCurve::Line(a, b) => (a, b),
                        OutlineCurve::Quad(a, _, b) => (a, b),
                        OutlineCurve::Cubic(a, _, _, b) => (a, b),
                    };
                    // A curve that does not follow on from the last one starts a new loop.
                    if last != Some(start) {
                        if last.is_some() {
                            path.close();
                        }
                        path.move_to(start.x * k, -start.y * k);
                    }
                    match curve {
                        OutlineCurve::Line(_, b) => path.line_to(b.x * k, -b.y * k),
                        OutlineCurve::Quad(_, c, b) => {
                            path.quad_to(c.x * k, -c.y * k, b.x * k, -b.y * k)
                        }
                        OutlineCurve::Cubic(_, c, d, b) => {
                            path.cubic_to(c.x * k, -c.y * k, d.x * k, -d.y * k, b.x * k, -b.y * k)
                        }
                    }
                    last = Some(end);
                }
                path.close();
                path.finish()
            })
            .clone()
    }

    /// Each glyph with how far along the line it starts, in ems, and the width of the whole.
    fn set(&self, text: &str) -> (Vec<(ab_glyph::GlyphId, f32)>, f32) {
        let k = 1.0 / self.em();
        let mut x = 0.0;
        let mut previous = None;
        let glyphs = text
            .chars()
            .map(|c| {
                let id = self.font.glyph_id(c);
                if let Some(p) = previous {
                    x += self.font.kern_unscaled(p, id) * k;
                }
                previous = Some(id);
                let at = x;
                x += self.font.h_advance_unscaled(id) * k;
                (id, at)
            })
            .collect();
        (glyphs, x)
    }
}

pub struct Type {
    roman: Lettering,
    italic: Lettering,
}

impl Type {
    pub fn load() -> Result<Self, String> {
        Ok(Self {
            roman: Lettering::open(&["pala.ttf", "georgia.ttf", "times.ttf", "segoeui.ttf"])?,
            italic: Lettering::open(&["palai.ttf", "georgiai.ttf", "timesi.ttf", "segoeuii.ttf"])?,
        })
    }

    fn face(&self, face: Face) -> &Lettering {
        match face {
            Face::Roman => &self.roman,
            Face::Italic => &self.italic,
        }
    }

    pub fn width(&self, text: &str, size: f32, face: Face) -> f32 {
        self.face(face).set(text).1 * size
    }

    /// The outline of a line of text centred on `x`, sitting on `y`.
    pub fn line(&self, text: &str, size: f32, face: Face, x: f32, y: f32) -> Option<Path> {
        let lettering = self.face(face);
        let (glyphs, width) = lettering.set(text);
        let left = x - width * size / 2.0;
        let mut all = PathBuilder::new();
        for (id, at) in glyphs {
            let placed = Transform::from_row(size, 0.0, 0.0, size, left + at * size, y);
            if let Some(path) = lettering.outline(id).and_then(|p| p.transform(placed)) {
                all.push_path(&path);
            }
        }
        all.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_have_width_and_shape() {
        let type_ = Type::load().unwrap();
        let narrow = type_.width("i", 20.0, Face::Roman);
        let wide = type_.width("Widdershins", 20.0, Face::Roman);
        assert!(narrow > 0.0 && wide > narrow * 5.0);
        let path = type_.line("Map", 20.0, Face::Italic, 100.0, 50.0).unwrap();
        let bounds = path.bounds();
        assert!(bounds.left() > 60.0 && bounds.right() < 140.0 && bounds.bottom() < 58.0);
        assert!(type_.line(" ", 20.0, Face::Roman, 0.0, 0.0).is_none());
    }
}
