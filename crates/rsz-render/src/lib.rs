// SPDX-License-Identifier: MPL-2.0
//! The renderer of RuSzyna.
pub mod avatar;
pub mod camera;
mod collect;
pub mod font;
pub mod frame;
pub mod gpu;
pub mod ids;
mod lights;
pub mod material;
pub mod mesh;
pub mod overlay;
pub mod resources;
mod scenery;
pub mod settings;
mod shaders;
mod shadows;
pub mod sky;
pub mod targets;
pub mod textures;
pub use resources::*;
pub use scenery::Scenery;
pub struct Renderer;
