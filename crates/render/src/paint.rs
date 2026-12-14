use super::{Feature, Kind, View};
use ab_glyph::{Font, FontArc, PxScale, ScaleFont, point};
use image::RgbaImage;
use std::{io, sync::LazyLock};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke, Transform,
};

type Rgb = [u8; 3];
const PAPER: Rgb = [249, 246, 234];
const INK: Rgb = [41, 54, 53];
fn style(kind: Kind) -> (Rgb, f32) {
    match kind {
        Kind::Land => ([238, 234, 217], 0.),
        Kind::Forest => ([196, 220, 179], 0.),
        Kind::Lake => ([153, 211, 233], 0.),
        Kind::Contour => ([190, 163, 130], 0.7),
        Kind::Stream => ([55, 151, 192], 1.3),
        Kind::Trail => ([160, 68, 31], 1.6),
        Kind::Road => ([182, 152, 105], 2.7),
        Kind::Point => ([40, 66, 79], 2.4),
    }
}
static FONT: LazyLock<Option<FontArc>> = LazyLock::new(|| {
    [
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/lato/Lato-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ]
    .into_iter()
    .find_map(|p| FontArc::try_from_vec(std::fs::read(p).ok()?).ok())
});
fn draw_label(image: &mut RgbaImage, x: f32, y: f32, text: &str) {
    let Some(font) = FONT.as_ref() else { return };
    let scaled = font.as_scaled(PxScale::from(14.));
    let mut pos = x;
    let mut dots = Vec::new();
    for c in text.chars().take(17) {
        let id = font.glyph_id(c);
        if let Some(g) =
            font.outline_glyph(id.with_scale_and_position(scaled.scale(), point(pos, y)))
        {
            let min = g.px_bounds().min;
            g.draw(|i, j, v| dots.push((i as i32 + min.x as i32, j as i32 + min.y as i32, v)));
        }
        pos += scaled.h_advance(id);
    }
    for (dx, dy, color) in [
        (-1, 0, PAPER),
        (1, 0, PAPER),
        (0, -1, PAPER),
        (0, 1, PAPER),
        (0, 0, INK),
    ] {
        for &(x, y, a) in &dots {
            if let Some(pixel) = image.get_pixel_mut_checked((x + dx) as u32, (y + dy) as u32) {
                for (v, c) in pixel.0.iter_mut().zip(color) {
                    *v = (f32::from(*v) * (1. - a) + f32::from(c) * a) as u8;
                }
            }
        }
    }
}

pub(super) fn draw(view: View, mut features: Vec<Feature>) -> io::Result<RgbaImage> {
    let fail = || io::Error::other("Could not allocate map tile");
    let mut pixmap = Pixmap::new(256, 256).ok_or_else(fail)?;
    let [r, g, b] = PAPER;
    pixmap.fill(Color::from_rgba8(r, g, b, 255));
    features.sort_by_key(|f| f.kind);
    let mut labels = Vec::new();
    let mut marked = std::collections::HashSet::new();
    for f in features {
        let ([r, g, b], width) = style(f.kind);
        let mut paint = Paint::default();
        paint.set_color_rgba8(r, g, b, 255);
        let mut points = f.points.iter().map(|p| view.pixel(*p));
        let Some((x, y)) = points.next() else {
            continue;
        };
        if f.kind == Kind::Point {
            let spacing = if view.z < 15 { 32. } else { 12. };
            if (f.label.is_empty() && view.z < 16)
                || !marked.insert(((x / spacing).floor() as i32, (y / spacing).floor() as i32))
            {
                continue;
            }
            if let Some(path) = PathBuilder::from_circle(x, y, width) {
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    Transform::identity(),
                    None,
                );
            }
        } else {
            let mut path = PathBuilder::new();
            path.move_to(x, y);
            for (x, y) in points {
                path.line_to(x, y)
            }
            if width == 0. {
                path.close()
            }
            let Some(path) = path.finish() else { continue };
            if width == 0. {
                pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::EvenOdd,
                    Transform::identity(),
                    None,
                );
            } else {
                let mut stroke = Stroke {
                    width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Default::default()
                };
                if f.kind == Kind::Trail {
                    stroke.dash = tiny_skia::StrokeDash::new(vec![4., 3.], 0.)
                }
                pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                if f.kind == Kind::Road {
                    paint.set_color_rgba8(255, 253, 239, 255);
                    stroke.width = 1.5;
                    pixmap.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
                }
            }
        }
        if !f.label.is_empty()
            && f.kind != Kind::Contour
            && let Some(p) = f.points.get(f.points.len() / 2)
        {
            let (x, y) = view.pixel(*p);
            if (-120. ..260.).contains(&x) && (-10. ..270.).contains(&y) {
                labels.push((x, y, f.label))
            }
        }
    }
    let mut image = RgbaImage::from_raw(256, 256, pixmap.take()).ok_or_else(fail)?;
    let mut placed: Vec<(f32, f32)> = Vec::new();
    let mut names = std::collections::HashSet::new();
    for (x, y, text) in labels.into_iter().rev() {
        if names.contains(&text) {
            continue;
        }
        if placed
            .iter()
            .all(|&(a, b)| (a - x).abs() > 118. || (b - y).abs() > 17.)
        {
            draw_label(&mut image, x.round() + 5., y.round() + 4., &text);
            names.insert(text);
            placed.push((x, y));
        }
    }
    Ok(image)
}
