use eframe::egui::{Pos2, Rect, Vec2, pos2};
use geo::Coord;
use tiles::Tile;

const HALF_WORLD: f64 = std::f64::consts::PI * 6378137.;
const TILE: f64 = 256.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    center: Coord,
    zoom: f64,
    turn: f32,
}
impl Camera {
    pub fn new(center: Coord, zoom: f64) -> Option<Self> {
        if !zoom.is_finite() || !(0.0..=22.0).contains(&zoom) {
            return None;
        }
        let (x, y) = center.mercator();
        Some(Self {
            center: Coord::from_mercator(x, y)?,
            zoom,
            turn: 0.,
        })
    }
    pub fn center(self) -> Coord {
        self.center
    }
    pub fn zoom(self) -> f64 {
        self.zoom
    }
    pub fn offset(self, point: Coord) -> Vec2 {
        let (_, cy) = self.center.mercator();
        let (_, y) = point.mercator();
        let x = self.center.delta_lon(point) * self.world() / 360.;
        self.rotation()
            * eframe::egui::vec2(
                x as f32,
                ((cy - y) * self.world() / (2. * HALF_WORLD)) as f32,
            )
    }

    pub(super) fn world(self) -> f64 {
        TILE * self.zoom.exp2()
    }
    pub fn turn(&mut self, delta: f32) {
        if delta.is_finite() {
            self.turn = (self.turn + delta).rem_euclid(std::f32::consts::TAU)
        }
    }
    pub fn north_up(&mut self) {
        self.turn = 0.
    }
    pub fn rotation(self) -> eframe::emath::Rot2 {
        eframe::emath::Rot2::from_angle(self.turn)
    }
    pub fn at(self, offset: Vec2) -> Coord {
        let offset = self.rotation().inverse() * offset;
        let (x, y) = self.center.mercator();
        let k = 2. * HALF_WORLD / self.world();
        let east =
            (x + f64::from(offset.x) * k + HALF_WORLD).rem_euclid(2. * HALF_WORLD) - HALF_WORLD;
        let north = (y - f64::from(offset.y) * k).clamp(-HALF_WORLD, HALF_WORLD);
        match Coord::from_mercator(east, north) {
            Some(point) => point,
            None => self.center,
        }
    }
    pub fn pan(&mut self, delta: Vec2) {
        self.center = self.at(-delta)
    }
    pub fn zoom_at(&mut self, delta: f64, anchor: Vec2, max: u8) {
        if !delta.is_finite() {
            return;
        }
        let target = (self.zoom + delta).clamp(0., max.min(22) as f64);
        if target == self.zoom {
            return;
        }
        self.center = self.at(anchor);
        self.zoom = target;
        self.pan(anchor);
    }
    pub fn visible(self, area: Rect) -> Vec<(Tile, Rect)> {
        let z = self.zoom.floor() as u8;
        let count = 1i32 << z;
        let (x, y) = self.center.mercator();
        let col = (x + HALF_WORLD) / (2. * HALF_WORLD) * f64::from(count);
        let row = (HALF_WORLD - y) / (2. * HALF_WORLD) * f64::from(count);
        let size = self.world() / f64::from(count);
        let (sin, cos) = self.turn.sin_cos();
        let half_x = f64::from(area.width() * cos.abs() + area.height() * sin.abs()) / (2. * size);
        let half_y = f64::from(area.height() * cos.abs() + area.width() * sin.abs()) / (2. * size);
        let screen = |i: i32, j: i32| -> Pos2 {
            let x = area.center().x + ((f64::from(i) - col) * size) as f32;
            let y = area.center().y + ((f64::from(j) - row) * size) as f32;
            pos2(x.round(), y.round())
        };
        let mut tiles = Vec::new();
        for j in ((row - half_y).floor() as i32).max(0)..((row + half_y).ceil() as i32).min(count) {
            for i in (col - half_x).floor() as i32..(col + half_x).ceil() as i32 {
                let tile = Tile {
                    z,
                    x: i.rem_euclid(count) as u32,
                    y: j as u32,
                };
                let rect = Rect::from_min_max(screen(i, j), screen(i + 1, j + 1));
                let middle = area.center() + self.rotation() * (rect.center() - area.center());
                let rotated = Rect::from_center_size(middle, rect.size() * (cos.abs() + sin.abs()));
                if area.intersects(rotated) {
                    tiles.push((tile, rect))
                }
            }
        }
        tiles
    }
    pub fn scale(self) -> (f32, String) {
        let metres = 2. * HALF_WORLD * self.center.lat().to_radians().cos() / self.world();
        let target = metres * 110.;
        let power = 10f64.powf(target.log10().floor());
        let n = if target >= 5. * power {
            5.
        } else if target >= 2. * power {
            2.
        } else {
            1.
        } * power;
        let label = if n >= 1000. {
            format!("{} km", n / 1000.)
        } else {
            format!("{n} m")
        };
        ((n / metres) as f32, label)
    }
}
