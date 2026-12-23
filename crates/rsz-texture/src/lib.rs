// SPDX-License-Identifier: MPL-2.0
//! Textures: dds, ktx2, tga, bmp, png, jpg (and the old ktx and tex) to GPU-ready data.
//!
//! [`load`] turns the bytes of a file into a [`Texture`]: its size, its [`PixelFormat`] and its mip levels, ready to be
//! uploaded. Blocks of BC1 to BC7 stay compressed; everything else becomes RGBA8 with generated mip levels.
//! [`describe`] tells the same without reading the texels, and [`thumbnail`] makes a small picture for the launcher.
//!
//! # Orientation
//!
//! The texture coordinates of MaSzyna models are those of OpenGL: `v = 0` is the *bottom* of the picture. OpenGL takes
//! the first row of the data as `v = 0`, and so do Vulkan, Direct3D and wgpu. The data of a [`Texture`] therefore begins
//! with the bottom row of the picture, and the coordinates of the models are used as they are with any of these APIs.
//! `.dds` files of the game are stored that way already (they look upside down in an ordinary viewer), `.ktx2` files
//! say which way they are, other files are turned over while they are read. An [`Image`] made by [`thumbnail`] is for people and begins with the top row.
//!
//! The faces of a cube map are left as the file has them.

mod alpha;
mod bc6h;
mod bc7;
mod bmp;
mod coded;
mod dds;
mod decode;
mod error;
mod etc2;
mod flip;
mod format;
mod khronos;
mod load;
mod mip;
mod name;
mod picture;
mod pixel;
#[cfg(test)]
mod testing;
mod texture;
mod tga;

pub use alpha::{ALPHA_TEST_KEPT, passes_alpha_test};
pub use error::{Error, FileError, Warning};
pub use format::{ColorSpace, Container, PixelFormat, Shape};
pub use load::{
    Loaded, Options, describe, describe_file, describe_from, load, load_file, load_from, thumbnail,
    thumbnail_file, thumbnail_from,
};
pub use mip::full_chain;
pub use name::{EXTENSIONS, TextureName, Traits};
pub use picture::Image;
pub use texture::{GpuCaps, LevelInfo, LevelView, Texture, TextureInfo};
