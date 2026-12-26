// SPDX-License-Identifier: MPL-2.0
//! The pictures which go with the sizes a frame is drawn at and shown at.

use crate::gpu::Gpu;
use crate::pipelines::Shape;
use crate::targets::{COLOUR, Layers, picture};

#[derive(Debug)]
pub(super) struct Canvases {
    drawn: (u32, u32),
    shown: (u32, u32),
    shape: Shape,
    /// With several samples a pixel, if there are.
    pub many: Option<Layers>,
    pub one: Layers,
    /// What the upscaler makes, if it is used.
    pub scaled: Option<wgpu::TextureView>,
    /// For effects which make a new picture out of the picture: of the size it is drawn at and of the output.
    pub spare: Option<wgpu::TextureView>,
    pub scaled_spare: Option<wgpu::TextureView>,
}

impl Canvases {
    /// Whether they are for frames like that.
    pub fn fit(&self, drawn: (u32, u32), shown: (u32, u32), shape: Shape, scaled: bool) -> bool {
        // what is compiled into the programs doesn't change the pictures
        let alike = Shape {
            switches: shape.switches,
            early_depth: shape.early_depth,
            split: shape.split,
            ..self.shape
        };
        self.drawn == drawn && self.shown == shown && alike == shape && self.scaled.is_some() == scaled
    }

    /// Side of the picture the scene is drawn in against that of the output.
    pub fn share(&self) -> f32 {
        self.drawn.1 as f32 / self.shown.1 as f32
    }

    pub fn new(gpu: &Gpu, drawn: (u32, u32), shown: (u32, u32), shape: Shape, scaled: bool) -> Self {
        let device = &gpu.device;
        Self {
            drawn,
            shown,
            shape,
            many: (shape.samples > 1)
                .then(|| Layers::new(device, drawn, shape.samples, shape.surfaces, shape.reacts())),
            one: Layers::new(device, drawn, 1, shape.surfaces, true),
            scaled: scaled.then(|| picture(device, "scaled", shown, COLOUR, 1)),
            spare: None,
            scaled_spare: None,
        }
    }
}
