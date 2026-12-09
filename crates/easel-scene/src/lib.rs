//! # easel-scene
//!
//! The easel scene language: JSON scenes and ops, compiled to [`easel_gfx`] stages.
//!
//! A scene is nodes (shapes, text, images, shaders, groups) and edges between them. Any
//! property can be animated with keyframes or a formula of time; any node can be copied,
//! streamed, or sent along a path. There are no named effects: spins, pulses and packet
//! flows are a line of keyframes or a `spawn` with `follow`.
//!
//! An [`Animator`] holds the live scene and its clock, applies ops, and draws frames.
#![warn(missing_docs)]

pub mod animator;
pub mod compile;
pub mod scene;
mod sketch;
pub mod theme;
pub mod value;

pub use animator::{Animator, Reply, Script};
pub use compile::{compile, Assets, Compiled, NoAssets};
pub use easel_gfx as gfx;
pub use scene::{Edge, Error, Kind, SNode, Scene};
