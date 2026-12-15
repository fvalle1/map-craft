#![forbid(unsafe_code)]
//! Bake the project's own artwork into the binary. The app needs neither
//! a source checkout nor a general-purpose SVG parser at runtime.
use resvg::{tiny_skia, usvg};
use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SIDE: u32 = 48; // 24 points at 2x

fn bake(path: &Path, out: &Path) -> Result<()> {
    println!("cargo:rerun-if-changed={}", path.display());
    // White masks pick up the theme's foreground colour when painted.
    let svg = fs::read_to_string(path)?.replace("currentColor", "#ffffff");
    let tree = usvg::Tree::from_str(&svg, &usvg::Options::default())?;
    let scale = SIDE as f32 / tree.size().width();
    let mut image = tiny_skia::Pixmap::new(SIDE, SIDE).ok_or("invalid icon size")?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    if image.pixels().iter().all(|p| p.alpha() == 0) {
        return Err(format!("empty icon {}", path.display()).into());
    }
    fs::write(out, image.data())?;
    Ok(())
}

fn main() -> Result<()> {
    let assets = Path::new("../../assets");
    let out = PathBuf::from(env::var_os("OUT_DIR").ok_or("missing build output directory")?);
    bake(&assets.join("brand/MapCraft.svg"), &out.join("mark"))?;
    for id in [
        "select",
        "pan",
        "zoom-box",
        "waypoint",
        "route",
        "track",
        "measure",
        "layers",
        "sidebar",
        "profile",
        "inspector",
    ] {
        bake(&assets.join(format!("icons/ui/{id}.svg")), &out.join(id))?;
    }

    let symbols = assets.join("icons/symbols");
    let catalogue = symbols.join("symbols.json");
    println!("cargo:rerun-if-changed={}", catalogue.display());
    let entries: Vec<serde_json::Value> = serde_json::from_slice(&fs::read(catalogue)?)?;
    let mut code =
        format!("const SIDE: usize = {SIDE};\npub(super) const SYMBOLS: &[Symbol] = &[\n");
    for entry in entries {
        let field = |key: &str| {
            entry
                .get(key)
                .and_then(|v| v.as_str())
                .ok_or("invalid symbol catalogue")
        };
        let (id, name, file) = (field("id")?, field("name")?, field("file")?);
        let keywords = entry
            .get("keywords")
            .and_then(|v| v.as_array())
            .ok_or("missing symbol keywords")?;
        let search = [id, name, field("category")?]
            .into_iter()
            .chain(keywords.iter().filter_map(|v| v.as_str()))
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        let key = format!("symbol-{id}");
        bake(&symbols.join(file), &out.join(&key))?;
        writeln!(
            code,
            "Symbol {{ id: {id:?}, name: {name:?}, search: {search:?}, icon: icon!({key:?}) }},"
        )?;
    }
    code.push_str("];\n");
    fs::write(out.join("symbols.rs"), code)?;
    Ok(())
}
