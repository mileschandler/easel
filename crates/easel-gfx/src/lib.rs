//! # easel-gfx
//!
//! A small 2D drawing and animation runtime. Everything renders to an RGBA [`Canvas`];
//! what you do with the pixels (a terminal, a PNG, a window) is up to you.
//!
//! Two ways to draw:
//!
//! * **Immediate:** call [`Canvas`] methods with [`Path`]s, [`Paint`]s and [`Transform`]s,
//!   once per frame, from your own clock.
//! * **Retained:** build a [`Stage`] of nodes whose properties are [`Anim`] values
//!   (constants, keyframes, or any function of time) and render it at any moment `t`.
//!   Stages are pure functions of time, so any frame can be rendered in any order.
//!
//! There are no built-in "effects": spinning, pulsing, particles, progress rings and
//! glowing globes are all a few lines of keyframes, formulas, instances or shaders.
#![warn(missing_docs)]

pub mod anim;
pub mod canvas;
pub mod color;
pub mod font;
pub mod expr;
pub mod geom;
pub mod look;
pub mod math;
pub mod paint;
pub mod path;
pub mod pixfont;
pub mod stage;
pub mod svg;

pub use anim::{Anim, Ctx, Ease, Key, Keyframes, Lerp, Repeat};
pub use canvas::{Canvas, DrawOpts, Image, Pass};
pub use color::Color;
pub use font::{Align, Baseline, Font, TextStyle};
pub use expr::Expr;
pub use geom::{pt, Point, Rect, Transform};
pub use look::Look;
pub use paint::{stop, Blend, Cap, Join, Paint, PatternKind, Stop, Stroke};
pub use path::{Path, PathBuilder, Segment};
pub use stage::{Instances, Motion, Node, Shape, Stage};
pub use svg::Svg;

/// The rasteriser underneath, for interop (e.g. [`Canvas::pixmap`]).
pub use tiny_skia;
