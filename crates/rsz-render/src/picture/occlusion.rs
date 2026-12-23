// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14ao.cpp
//! The light of all sides that corners keep out, from the depth of the opaque things, at half of their size.

use bytemuck::{Pod, Zeroable};

use super::{Filling, PictureSettings, numbers};
use crate::effects::slots::Slot;
use crate::effects::{Slots, Work};
use crate::gpu::Gpu;
use crate::layouts::EXACT;
use crate::shaders::{Base, Program, wgsl};
use crate::targets::picture;

pub(super) const PROGRAM: Program = Program::new("occlusion", Base::None, &[wgsl!("picture/occlusion")]);

/// Distance along the view.
const DISTANCE: wgpu::TextureFormat = wgpu::TextureFormat::R32Float;
/// Share of the light and the distance it was found at, which tells the surfaces apart.
const SHARE: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;

/// The same as `Kernel` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Kernel {
    lens: [f32; 4],
    size: [f32; 4],
    small: [f32; 4],
    search: [f32; 4],
}

#[derive(Debug)]
struct Pictures {
    drawn: (u32, u32),
    distance: wgpu::TextureView,
    rough: wgpu::TextureView,
    smooth: wgpu::TextureView,
}

#[derive(Debug)]
pub(super) struct Occlusion {
    distance: Filling,
    search: Filling,
    smooth: Filling,
    kernel: wgpu::Buffer,
    pictures: Option<Pictures>,
}

impl Occlusion {
    pub fn new(gpu: &Gpu) -> Self {
        let filling =
            |fragment, pictures: &[_], target| Filling::new(gpu, &PROGRAM, fragment, pictures, None, target);
        Self {
            distance: filling("fs_distance", &[(1, wgpu::TextureSampleType::Depth)], DISTANCE),
            search: filling("fs_search", &[(2, EXACT)], SHARE),
            smooth: filling("fs_smooth", &[(2, EXACT), (3, EXACT)], SHARE),
            kernel: numbers::<Kernel>(gpu, "occlusion"),
            pictures: None,
        }
    }

    /// From the early depth.
    pub fn make(&mut self, work: &mut Work<'_, '_>, settings: &PictureSettings) {
        let look = work.scene.look;
        let gpu = look.gpu;
        let Some(depth) = work.kept.depth() else { return };
        let (width, height) = look.drawn;
        let half = (width.div_ceil(2), height.div_ceil(2));
        if self.pictures.as_ref().is_none_or(|of| of.drawn != look.drawn) {
            // the old ones go first
            self.pictures = None;
            let make = |label, format| picture(&gpu.device, label, half, format, 1);
            self.pictures = Some(Pictures {
                drawn: look.drawn,
                distance: make("distance", DISTANCE),
                rough: make("occlusion, rough", SHARE),
                smooth: make("occlusion", SHARE),
            });
        }
        let Some(pictures) = &self.pictures else { return };
        let projection = look.view.projection;
        let (x, y) = (projection.x_axis.x, projection.y_axis.y);
        let (full, small) = ([width as f32, height as f32], [half.0 as f32, half.1 as f32]);
        let kernel = Kernel {
            lens: [1.0 / x, 1.0 / y, look.view.jitter.x, look.view.jitter.y],
            size: [full[0], full[1], 1.0 / full[0], 1.0 / full[1]],
            small: [small[0], small[1], look.camera.near, 0.0],
            search: [
                settings.occlusion_radius,
                x * 0.25 * full[0],
                settings.occlusion_directions as f32,
                settings.occlusion_steps as f32,
            ],
        };
        gpu.queue
            .write_buffer(&self.kernel, 0, bytemuck::bytes_of(&kernel));
        let mark = work.timers.start(work.encoder, "occlusion");
        self.distance
            .draw(work, &self.kernel, &[(1, depth)], &pictures.distance);
        self.search
            .draw(work, &self.kernel, &[(2, &pictures.distance)], &pictures.rough);
        let both = [(2, &pictures.distance), (3, &pictures.rough)];
        self.smooth.draw(work, &self.kernel, &both, &pictures.smooth);
        work.timers.stop(work.encoder, mark);
    }

    pub fn bind<'a>(&'a self, slots: &mut Slots<'a>) {
        if let Some(pictures) = &self.pictures {
            slots.picture(Slot::Occlusion, &pictures.smooth);
        }
    }
}
