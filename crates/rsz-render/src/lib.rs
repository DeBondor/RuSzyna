// SPDX-License-Identifier: MPL-2.0
//! The renderer of RuSzyna.
pub mod avatar;
pub mod camera;
pub mod font;
pub mod frame;
pub mod gpu;
pub mod ids;
pub mod material;
pub mod mesh;
pub mod overlay;
pub mod resources;
pub mod settings;
mod shaders;
pub mod sky;
pub mod targets;
pub mod textures;
pub use resources::*;
pub struct Scenery;
pub struct Renderer;
