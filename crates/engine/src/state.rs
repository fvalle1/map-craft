use library::ItemId;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tool {
    Pan,
    Zoom,
    #[default]
    Select,
    Waypoint,
    Route,
    Track,
    Measure,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub lat: f64,
    pub lon: f64,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        // A neutral overview of the Alps until the user has a view of their own.
        Self {
            lat: 45.8,
            lon: 8.5,
            zoom: 6.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Panels {
    pub sidebar: bool,
    pub inspector: bool,
    pub profile: bool,
}

impl Default for Panels {
    fn default() -> Self {
        Self {
            sidebar: true,
            inspector: true,
            profile: false,
        }
    }
}

/// State that belongs to the window, not the library. Camera and panels persist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    pub selection: Vec<ItemId>,
    pub tool: Tool,
    pub camera: Camera,
    pub panels: Panels,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Persisted {
    pub camera: Camera,
    pub panels: Panels,
}
