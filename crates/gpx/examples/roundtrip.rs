//! Reads a GPX file and writes it back as GPX 1.1 on stdout.
//! `cargo run -p gpx --example roundtrip -- file.gpx`

use std::io::Write;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .ok_or("usage: roundtrip <file.gpx>")?;
    let gpx = gpx::parse(&std::fs::read(path)?)?;
    std::io::stdout().write_all(gpx::to_string(&gpx).as_bytes())?;
    Ok(())
}
