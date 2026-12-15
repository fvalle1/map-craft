use eframe::egui::{self, Color32, FontData, FontDefinitions, FontFamily, FontId};
use std::io;

pub(crate) struct Theme {
    pub surface: Color32,
    pub raster: Color32,
    pub hairline: f32,
    pub bold: f32,
    pub icon: f32,
    pub glyph: f32,
    pub symbol: f32,
    pub panel: Color32,
    pub canvas: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub line: Color32,
    pub accent: Color32,
    pub tint: Color32,
    pub needle: Color32,
    pub route: Color32,
    pub track: Color32,
    pub pin: Color32,
    pub path_width: f32,
    pub contour: Color32,
    pub terrain_shadow: Color32,
    pub hit_radius: f32,
    pub title: FontId,
    pub body: FontId,
    pub small: FontId,
    pub bar: f32,
    pub status: f32,
    pub gap: f32,
    pub side: f32,
    pub dock: f32,
    pub control: f32,
    pub corner: f32,
}
impl Theme {
    pub fn track_color(&self, value: Option<u32>) -> Color32 {
        let Some(rgb) = value else { return self.track };
        // Imported colours may be invisible over the white path casing.
        // Resolve them to the closest high-contrast palette entry for display.
        let distance = |color: u32| {
            let [_, r, g, b] = rgb.to_be_bytes();
            let [_, x, y, z] = color.to_be_bytes();
            let square = |a: u8, b: u8| i32::from(a.abs_diff(b)).pow(2);
            square(r, x) + square(g, y) + square(b, z)
        };
        engine::TRACK_COLORS
            .iter()
            .min_by_key(|(_, c)| distance(*c))
            .map_or(self.track, |(_, c)| {
                let [_, r, g, b] = c.to_be_bytes();
                Color32::from_rgb(r, g, b)
            })
    }

    pub fn new(dark: bool) -> Self {
        let color = |light: [u8; 3], night: [u8; 3]| {
            let [r, g, b] = if dark { night } else { light };
            Color32::from_rgb(r, g, b)
        };
        Self {
            raster: Color32::WHITE,
            route: Color32::from_rgb(115, 61, 150),
            track: Color32::from_rgb(0, 105, 91),
            pin: Color32::from_rgb(171, 44, 66),
            path_width: 3.,
            contour: Color32::from_rgb(125, 80, 46),
            terrain_shadow: Color32::from_rgb(25, 30, 50),
            hit_radius: 9.,
            hairline: 1.,
            bold: 2.,
            icon: 1.5,
            glyph: 20.,
            symbol: 24.,
            surface: color([255, 255, 255], [35, 43, 50]),
            panel: color([246, 248, 249], [29, 36, 43]),
            canvas: color([222, 231, 228], [46, 57, 63]),
            text: color([25, 43, 52], [237, 244, 246]),
            muted: color([81, 99, 110], [177, 196, 205]),
            line: color([210, 220, 224], [65, 80, 89]),
            accent: color([0, 105, 91], [108, 221, 193]),
            tint: color([222, 242, 235], [29, 74, 68]),
            needle: color([182, 55, 43], [255, 139, 117]),
            title: FontId::proportional(17.),
            body: FontId::proportional(14.),
            small: FontId::proportional(12.),
            bar: 56.,
            status: 30.,
            gap: 12.,
            side: 224.,
            dock: 146.,
            control: 34.,
            corner: 6.,
        }
    }
}

/// Use installed system typefaces without embedding or redistributing fonts.
pub fn install_fonts(ctx: &egui::Context) -> io::Result<()> {
    let paths = [
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "/usr/share/fonts/truetype/lato/Lato-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    ];
    let mut fonts = FontDefinitions::empty();
    for path in paths {
        if let Ok(data) = std::fs::read(path) {
            let id = format!("system-{}", fonts.font_data.len());
            fonts
                .font_data
                .insert(id.clone(), FontData::from_owned(data).into());
            for family in [FontFamily::Proportional, FontFamily::Monospace] {
                fonts.families.entry(family).or_default().push(id.clone());
            }
            if fonts.font_data.len() >= 2 {
                break;
            }
        }
    }
    if fonts.font_data.is_empty() {
        return Err(io::Error::other("no supported system typeface found"));
    }
    ctx.set_fonts(fonts);
    Ok(())
}
