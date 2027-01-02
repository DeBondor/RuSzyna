// SPDX-License-Identifier: MPL-2.0
//! The renderer of RuSzyna on wgpu. It draws a world handed over by the application and knows nothing of the simulation.
//!
//! A [`Renderer`] keeps the textures, materials and models ([`Resources`]), the parts of the world which stand still ([`Scenery`])
//! and what it remembers of the last frame. Every picture is described by a [`Frame`]. Nothing waits: textures and models are asked
//! for by name when they are first seen ([`Resources::take_requests`]), the application reads and prepares them on other threads,
//! and they go to the card in parts over the following frames.
//!
//! ```
//! use glam::{DMat4, DVec3, Vec3};
//! use rsz_render::capture::Offscreen;
//! use rsz_render::frame::Instance;
//! use rsz_render::material::{MaterialDesc, Role};
//! use rsz_render::mesh::{MeshVertex, PreparedModel};
//! use rsz_render::{Camera, Frame, Gpu, GpuOptions, PreparedTexture, Quality, Renderer, Settings};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! // for a window there is `Gpu::for_window`
//! let Ok(gpu) = Gpu::headless(&GpuOptions::default()) else { return Ok(()) };
//! let mut renderer = Renderer::new(&gpu, Settings::of(Quality::Medium));
//!
//! let texture = renderer.resources.texture("red", Role::Diffuse);
//! renderer.resources.supply_texture(texture, PreparedTexture::plain([200, 30, 30, 255]));
//! let material = renderer.resources.material(MaterialDesc::of_texture(texture));
//! let corner = |x, y| MeshVertex { position: Vec3::new(x, y, 0.0), normal: Vec3::NEG_Z, ..MeshVertex::default() };
//! let mut triangle = PreparedModel::default();
//! triangle.add_mesh(&[corner(1.0, 0.0), corner(-1.0, 0.0), corner(0.0, 2.0)], &[0, 1, 2], material);
//! let model = renderer.resources.model("triangle");
//! renderer.resources.supply_model(model, triangle);
//!
//! let place = DVec3::new(50_000.0, 0.0, 10.0);
//! let instances = [Instance::new(1, model, DMat4::from_translation(place))];
//! let camera = Camera::looking_at(place + DVec3::new(0.0, 1.0, -5.0), place + DVec3::Y);
//! let target = Offscreen::new(&gpu, 320, 180);
//! let stats = renderer.render(&Frame { camera, instances: &instances, cut: true, ..Frame::default() }, &target.target());
//! assert_eq!(stats.counts.seen, 1);
//! let picture = target.read(&gpu)?;
//! # assert_eq!((picture.width, picture.height), (320, 180));
//! # Ok(())
//! # }
//! ```
//!
//! The world: metres, `x` to the west, `y` up, `z` to the north, in `f64`; on the card everything is relative to the camera. The
//! depth is reversed, light before the tone mapping is linear.

// the tests in the crate share the scenes of those outside of it
#[cfg(test)]
extern crate self as rsz_render;

pub mod animals;
pub mod avatar;
mod batches;
mod bending;
mod between;
mod buffers;
pub mod camera;
pub mod capture;
mod collect;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
pub mod contact;
pub mod dust;
mod effects;
mod eyes;
pub mod fireworks;
mod font;
pub mod frame;
mod geometry;
mod globe;
pub mod gpu;
pub mod ground;
mod guard;
mod ids;
mod kept;
mod kinds;
pub mod lamps;
mod laps;
mod layouts;
mod lights;
pub mod material;
mod memory;
pub mod mesh;
#[cfg(target_os = "macos")]
mod metalfx;
pub mod nature;
pub mod overlay;
pub mod particles;
mod patch;
pub mod picture;
mod pipelines;
mod post;
pub mod rays;
mod renderer;
mod resolve;
mod resources;
mod scenery;
mod settings;
mod shaders;
mod shadows;
pub mod sky;
pub mod sky_volume;
mod skyview;
pub mod targets;
pub mod terrain;
mod textures;
mod timers;
mod tint;
mod trees;
mod uniforms;
pub mod upscale;
pub mod upscaling;
pub mod windscreen;

pub use between::{Page, Pair};
pub use camera::Camera;
pub use collect::Counts;
pub use eyes::{EyeInput, Panel};
pub use frame::Frame;
pub use gpu::{DeviceMaker, Gpu, GpuError, GpuOptions};
pub use guard::DriverGuard;
pub use ids::{MaterialId, ModelId, SectionId, TextureId};
pub use laps::Laps;
pub use memory::CardFaults;
pub use mesh::PreparedModel;
pub use overlay::Overlay;
pub use rays::{Ids, RayInput, RaySettings, RaySupport};
pub use renderer::{ExtraView, Pictures, Renderer, Stats, Target, ViewTarget};
pub use resources::{Holdings, Request, Resources, Wanted};
pub use scenery::Scenery;
pub use settings::{AntiAliasing, Quality, Settings};
pub use textures::{BadTexture, CanvasBrush, PreparedTexture};
pub use timers::{PassTime, Times};
