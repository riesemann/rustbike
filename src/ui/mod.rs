//! The GUI: map, tile store and the elevation-profile strip.
//!
//! Everything here is egui only; the ride logic lives in [`crate::ride`] and the
//! data in [`crate::route`]. Ported from the `rustbike_egui_map` prototype, which
//! proved the projection, the tile path and the tilted navigation view.

pub mod arcade;
pub mod connect;
pub mod dialog;
pub mod distance;
pub mod editor;
pub mod ghost;
pub mod glider;
pub mod graph;
pub mod history;
pub mod icons;
pub mod logo;
pub mod map;
pub mod minimap;
pub mod overlay;
pub mod profile;
pub mod settings;
pub mod start;
pub mod style;
pub mod table;
pub mod tiles;
pub mod workout;
