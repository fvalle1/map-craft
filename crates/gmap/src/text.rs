//! Label text, drawn as glyph outlines through the rasteriser.
//!
//! The font comes from the system (or a path the user gives). No font is bundled.

use crate::error::{Error, Result};
use ab_glyph::{Font as _, FontVec, OutlineCurve, PxScale, ScaleFont};
use std::path::{Path, PathBuf};
use tiny_skia::{Path as SkPath, PathBuilder};

/// A font for labels.
pub struct Font {
    font: FontVec,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Font")
    }
}

/// Standard places of a plain sans-serif font on each platform, in order of preference.
const CANDIDATES: &[&str] = &[
    "/System/Library/Fonts/Supplemental/Arial.ttf",
    "/System/Library/Fonts/Supplemental/Verdana.ttf",
    "/System/Library/Fonts/Geneva.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "C:\\Windows\\Fonts\\arial.ttf",
    "C:\\Windows\\Fonts\\segoeui.ttf",
];

/// A system font for labels, if one is found.
pub fn find_system_font() -> Option<PathBuf> {
    CANDIDATES.iter().map(PathBuf::from).find(|p| p.is_file())
}

impl Font {
    pub fn load(path: &Path) -> Result<Self> {
        let data = std::fs::read(path).map_err(|e| crate::error::io_err(path, e))?;
        Self::from_bytes(data)
    }

    pub fn from_bytes(data: Vec<u8>) -> Result<Self> {
        let font =
            FontVec::try_from_vec(data).map_err(|_| Error::Render("not a usable font".into()))?;
        Ok(Self { font })
    }

    /// Glyph outlines of `text` at `size` px: each with its x offset and advance. The
    /// baseline is y = 0.
    pub(crate) fn glyphs(&self, text: &str, size: f32) -> Vec<Glyph> {
        let scaled = self.font.as_scaled(PxScale::from(size));
        let (sx, sy) = (scaled.h_scale_factor(), scaled.v_scale_factor());
        let mut out = Vec::new();
        let mut x = 0.0;
        let mut prev = None;
        for c in text.chars() {
            let id = self.font.glyph_id(c);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            let advance = scaled.h_advance(id);
            let path = self.font.outline(id).and_then(|o| {
                let mut pb = PathBuilder::new();
                let mut last: Option<ab_glyph::Point> = None;
                let pt = |p: ab_glyph::Point| (p.x * sx, -p.y * sy);
                for curve in &o.curves {
                    let start = match curve {
                        OutlineCurve::Line(a, _)
                        | OutlineCurve::Quad(a, _, _)
                        | OutlineCurve::Cubic(a, _, _, _) => *a,
                    };
                    if last != Some(start) {
                        if last.is_some() {
                            pb.close();
                        }
                        let (px, py) = pt(start);
                        pb.move_to(px, py);
                    }
                    let end = match curve {
                        OutlineCurve::Line(_, b) => {
                            let (bx, by) = pt(*b);
                            pb.line_to(bx, by);
                            *b
                        }
                        OutlineCurve::Quad(_, c1, b) => {
                            let ((cx, cy), (bx, by)) = (pt(*c1), pt(*b));
                            pb.quad_to(cx, cy, bx, by);
                            *b
                        }
                        OutlineCurve::Cubic(_, c1, c2, b) => {
                            let ((ax, ay), (cx, cy), (bx, by)) = (pt(*c1), pt(*c2), pt(*b));
                            pb.cubic_to(ax, ay, cx, cy, bx, by);
                            *b
                        }
                    };
                    last = Some(end);
                }
                pb.close();
                pb.finish()
            });
            out.push(Glyph { x, advance, path });
            x += advance;
            prev = Some(id);
        }
        out
    }
}

pub(crate) struct Glyph {
    pub x: f32,
    pub advance: f32,
    pub path: Option<SkPath>,
}

pub(crate) fn width(glyphs: &[Glyph]) -> f32 {
    glyphs.last().map_or(0.0, |g| g.x + g.advance)
}
