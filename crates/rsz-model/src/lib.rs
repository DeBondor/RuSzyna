// SPDX-License-Identifier: MPL-2.0
//! The 3D models of MaSzyna as plain data: binary `.e3d` and text `.t3d` files give a [`Model`], a tree of [`Submodel`]s;
//! `.mat` files give a [`MaterialFile`]. The `.ng3d` files of the development version of the original give a model with what
//! moves it, see [`eu07m`] and [`rig`]. Nothing here draws, and nothing touches the disk but through [`rsz_text::Files`].
//!
//! ```
//! use rsz_model::{LoadOptions, Model};
//! use rsz_text::{Diagnostics, MemoryFiles};
//!
//! let mut files = MemoryFiles::default();
//! files.insert(
//!     "models/plate.t3d",
//!     "Parent: none Type: Mesh Name: plate Anim: false
//!      Ambient: 255 255 255 Diffuse: 255 255 255 Specular: 0 0 0 SelfIllum: false
//!      Wire: false WireSize: 1 Opacity: 100 Map: concrete MaxDistance: 500 MinDistance: 0
//!      Transform: 1 0 0 0  0 1 0 0  0 0 1 0  0 0 0 1
//!      NumVerts: 3  1  0 0 0  0 0   1 0 0  1 0   0 1 0  0 1",
//! );
//! let diagnostics = Diagnostics::default();
//! let model = Model::load(&files, "models/plate", &LoadOptions::scenery(), &diagnostics)?;
//! let plate = model.find("PLATE").expect("names are found in any case");
//! assert_eq!(model[plate].max_distance_squared, 500.0 * 500.0);
//! for part in model.parts(|submodel| submodel.visible) {
//!     assert_eq!((part.name(), part.triangles().count()), ("plate", 1));
//! }
//! # Ok::<(), rsz_model::LoadError>(())
//! ```
//!
//! A model is in the frame of what it is placed in: metres, `y` up. The axes of the text models are turned as they are read.

mod animation;
mod bounds;
pub mod e3d;
pub mod eu07m;
mod geometry;
mod load;
mod material;
mod model;
mod parts;
pub mod rig;
pub mod simplify;
pub mod t3d;
mod tree;

pub use animation::{
    Animation, ClockTime, Motion, Surroundings, billboard, counter_motion, digital_clock_motion,
};
pub use bounds::Aabb;
pub use geometry::{Geometry, Vertex};
pub use load::{LoadError, LoadOptions, Role};
pub use material::{
    Conditions, DefaultShader, Material, MaterialFile, MaterialName, Season, Skins, Slot, TEXTURE_EXTENSIONS,
    TextureBinding, Weather, material_name, search_paths,
};
pub use model::{Kind, Light, Model, Normals, Passes, Skin, Star, Submodel, SubmodelId, Surface};
pub use parts::Part;
pub use simplify::SimplifiedMesh;
