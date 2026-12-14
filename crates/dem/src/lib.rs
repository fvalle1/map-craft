#![forbid(unsafe_code)]
//! Local HGT terrain and distance-based elevation profiles.
//!
//! Open the directory once. The index is a snapshot, so reopen it after adding
//! tiles. Use [Dem::try_elevation_m] when an I/O or format error should be
//! distinguished from missing coverage. [ElevationSource] treats both as gaps.
//!
//! Input tiles are uncompressed one-degree HGT files with a square grid of
//! 1201 or 3601 signed big-endian samples per side. The name gives the
//! southwest corner. The first sample is at the northwest corner.
//!
//! ```no_run
//! use dem::{Dem, Segment, ascent_descent, sample_profile};
//! use geo::Coord;
//!
//! fn climb(path: &[Coord], flags: &[Segment]) -> std::io::Result<f64> {
//!     let terrain = Dem::open("terrain")?;
//!     let samples = sample_profile(&terrain, path, 25.0, flags)?;
//!     Ok(ascent_descent(&samples, 3.0)?.ascent_m)
//! }
//! ```

mod hgt;
mod profile;

pub use geo::ElevationSource;
pub use hgt::Dem;
pub use profile::{Sample, Segment, Totals, ascent_descent, sample_profile};
