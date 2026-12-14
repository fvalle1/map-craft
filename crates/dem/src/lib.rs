#![forbid(unsafe_code)]
//! Local HGT terrain and distance-based elevation profiles.
//!
//! Open the directory once. The index is a snapshot, so reopen it after adding
//! tiles. Use [Dem::try_elevation_m] when an I/O or format error should be
//! distinguished from missing coverage. [ElevationSource] treats both as gaps.

mod hgt;
pub use geo::ElevationSource;
pub use hgt::Dem;
