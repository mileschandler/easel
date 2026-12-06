//! rexviz-core: scene model, validation and rasterizer. No terminal or socket I/O.
//!
//! An agent's scene (JSON) becomes a [`Scene`]; a [`Renderer`] turns it into RGBA pixels.

pub mod color;
pub mod geometry;
pub mod globe;
pub mod render;
pub mod scene;
pub mod text;

pub use color::{Paint, Rgba, Theme};
pub use render::{Assets, Frame, NoAssets, Renderer};
pub use resvg::tiny_skia::{self, Pixmap};
pub use scene::{Behavior, Edge, Error, Kind, Node, NodeSpec, Scene, Target};
