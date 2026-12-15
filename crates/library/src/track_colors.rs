//! High-contrast track colours shared by importers, the inspector and the map.
//! Values use the same 0xRRGGBB representation as `Item::color`.

pub const PINE: u32 = 0x00695B;
pub const BLUE: u32 = 0x225898;
pub const VIOLET: u32 = 0x733D96;
pub const OCHRE: u32 = 0x9D4214;
pub const RED: u32 = 0xAB2C42;
pub const SLATE: u32 = 0x374E5B;

pub const PALETTE: &[(&str, u32)] = &[
    ("Pine", PINE),
    ("Blue", BLUE),
    ("Violet", VIOLET),
    ("Ochre", OCHRE),
    ("Red", RED),
    ("Slate", SLATE),
];
