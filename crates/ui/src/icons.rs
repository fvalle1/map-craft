//! Embedded, pre-rendered artwork. Each texture belongs to its egui context.
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Vec2};
use engine::Tool;

#[derive(Clone, Copy)]
pub(super) struct Icon {
    key: &'static str,
    pixels: &'static [u8; SIDE * SIDE * 4],
}

macro_rules! icon {
    ($key:literal) => {
        Icon {
            key: $key,
            pixels: include_bytes!(concat!(env!("OUT_DIR"), "/", $key)),
        }
    };
}

pub(super) struct Symbol {
    pub id: &'static str,
    pub search: &'static str,
    pub name: &'static str,
    pub icon: Icon,
}

include!(concat!(env!("OUT_DIR"), "/symbols.rs"));

pub(super) const MARK: Icon = icon!("mark");
pub(super) const LAYERS: Icon = icon!("layers");
pub(super) const SIDEBAR: Icon = icon!("sidebar");
pub(super) const PROFILE: Icon = icon!("profile");
pub(super) const INSPECTOR: Icon = icon!("inspector");

pub(super) fn tool(tool: Tool) -> Icon {
    match tool {
        Tool::Select => icon!("select"),
        Tool::Pan => icon!("pan"),
        Tool::Zoom => icon!("zoom-box"),
        Tool::Waypoint => icon!("waypoint"),
        Tool::Route => icon!("route"),
        Tool::Track => icon!("track"),
        Tool::Measure => icon!("measure"),
    }
}

pub(super) fn symbol(value: Option<&str>) -> &'static Symbol {
    let value = value.map_or("", str::trim);
    SYMBOLS
        .iter()
        .find(|symbol| {
            symbol.id.eq_ignore_ascii_case(value) || symbol.name.eq_ignore_ascii_case(value)
        })
        .unwrap_or(&Symbol {
            id: "pin-red",
            name: "Red pin",
            search: "red pin",
            icon: icon!("symbol-pin-red"),
        })
}

impl Icon {
    pub fn paint(self, painter: &Painter, centre: Pos2, side: f32, tint: Color32) {
        let ctx = painter.ctx();
        let key = egui::Id::new(("MapCraft icon", self.key));
        let cached = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key));
        let texture = cached.unwrap_or_else(|| {
            let rgba = egui::ColorImage::from_rgba_premultiplied([SIDE, SIDE], self.pixels);
            let texture = ctx.load_texture(self.key, rgba, egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(key, texture.clone()));
            texture
        });
        painter.image(
            texture.id(),
            Rect::from_center_size(centre, Vec2::splat(side)),
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            tint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names_select_the_same_artwork_and_unknown_symbols_share_a_pin() {
        let missing = symbol(None);
        assert_eq!(symbol(Some("unknown")).icon.key, missing.icon.key);
        assert_eq!(
            symbol(Some("  BuS StoP ")).icon.key,
            symbol(Some("bus-stop")).icon.key
        );
        assert_ne!(symbol(Some("bus-stop")).icon.pixels, missing.icon.pixels);
        for entry in SYMBOLS {
            assert_eq!(symbol(Some(entry.name)).icon.key, entry.icon.key);
            assert_eq!(symbol(Some(entry.id)).icon.key, entry.icon.key);
        }
    }
}
