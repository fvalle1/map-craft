#![forbid(unsafe_code)]
use std::{fs, path::Path, process::Command};

#[test]
fn rejects_bad_coordinates_without_creating_a_window() {
    for pos in ["99,1", "1,181", "0,NaN", ""] {
        let output = Command::new(env!("CARGO_BIN_EXE_mapcraft"))
            .args(["--center", pos, "--tiles", "missing"])
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("panicked"));
    }
}

// Invented contours, paths and river. Only the tile addresses use real-world coordinates.
fn generate(root: &Path) {
    use eframe::egui::{Pos2, Rect, vec2};
    let center = geo::Coord::new(44.39, 7.55).unwrap();
    let camera = ui::Camera::new(center, 13.).unwrap();
    for (tile, rect) in camera.visible(Rect::from_center_size(Pos2::ZERO, vec2(1280., 800.))) {
        let dir = root.join(tile.z.to_string()).join(tile.x.to_string());
        fs::create_dir_all(&dir).unwrap();
        let image = image::RgbImage::from_fn(512, 512, |i, j| {
            let x = (rect.left() + i as f32 * 0.5) * 0.01;
            let y = (rect.top() + j as f32 * 0.5) * 0.01;
            let river =
                (y + 0.36 * x - 0.44 * (x * 1.6).sin() - 0.05 * (x * 5.).sin() - 0.18).abs();
            let ridge = (1.45 * x + 0.42 * y).sin() * 0.32
                + (1.6 * y - 0.31 * x).cos() * 0.26
                + 0.12 * (x * 3.1 + y * 2.7).sin();
            let z = river * 0.88 + ridge + 0.055 * (x * 6. - y * 2.).cos();
            let woods = z + 0.085 * (x * 10. + y * 4.).sin() + 0.04 * (y * 19. - x * 5.).sin();
            let mut rgb = if woods < 0.24 || woods > 2.65 {
                [243, 239, 216]
            } else if woods < 1.6 {
                [191, 218, 176]
            } else {
                [221, 229, 199]
            };
            if (z * 8.).rem_euclid(1.) < 0.105 && river > 0.1 {
                rgb = if (z * 8.).floor().rem_euclid(5.) < 1. {
                    [174, 150, 116]
                } else {
                    [198, 185, 152]
                }
            }
            if river < 0.032 {
                rgb = [99, 178, 205]
            }
            let trail = (x - 0.7 * y - 0.3 * (3. * y).sin() - 0.09 * (11. * y).cos() - 1.6).abs();
            if trail < 0.016 && (y * 13.).rem_euclid(1.) < 0.65 {
                rgb = [166, 88, 49]
            }
            let road = (y + 0.36 * x - 0.37 * (x * 1.6).sin() + 0.11).abs();
            if road < 0.043 {
                rgb = [183, 156, 111]
            }
            if road < 0.032 {
                rgb = [255, 251, 242]
            }
            image::Rgb(rgb)
        });
        image::imageops::resize(&image, 256, 256, image::imageops::FilterType::Triangle)
            .save(dir.join(format!("{}.png", tile.y)))
            .unwrap();
    }
}

#[test]
fn offline_snapshot() {
    let Some(dir) = std::env::var_os("MAPCRAFT_SNAPSHOT_DIR") else {
        eprintln!("Skipping GPU readback because MAPCRAFT_SNAPSHOT_DIR is unset");
        return;
    };
    let root = std::env::temp_dir().join(format!("mapcraft-xyz-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    generate(&root);
    let dir = Path::new(&dir);
    fs::create_dir_all(dir).unwrap();
    for mode in ["light", "dark"] {
        let path = dir.join(format!("map-{mode}.png"));
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_mapcraft"));
        cmd.arg("--tiles")
            .arg(&root)
            .args(["--center", "44.39,7.55", "--zoom", "13", "--snapshot"])
            .arg(&path)
            .env("MAPCRAFT_TILE_ATTRIBUTION", "MapCraft · Synthetic terrain");
        if mode == "dark" {
            cmd.arg("--dark");
        }
        let result = cmd.output().unwrap();
        assert!(
            result.status.success(),
            "{:?}",
            String::from_utf8_lossy(&result.stderr)
        );
        let tree = fs::read_to_string(path.with_extension("accesskit.txt")).unwrap();
        for label in [
            "Zoom in",
            "Zoom out",
            "Reset north up",
            "Synthetic terrain",
            "Centre",
            "Toggle inspector",
            "Toggle sidebar",
            "Toggle elevation profile",
        ] {
            assert!(tree.contains(label), "{tree}");
        }
        let img = image::open(path).unwrap().to_rgb8();
        assert!(img.pixels().any(|p| p.0 == [99, 178, 205]));
    }
    fs::remove_dir_all(root).unwrap();
}
