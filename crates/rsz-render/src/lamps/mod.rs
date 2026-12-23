// SPDX-License-Identifier: MPL-2.0
//! What the light of lamps does: glare, shadows of all lamps, dark tunnels and halls, light which goes from wall to wall in a cab.
//!
//! There are the points of light lamps are seen as. For the rest the surfaces ask `shaders/lamps/surface.wgsl` once
//! [`Switches`](crate::effects::Switches) `LAMP_SHADOWS`, `DARKNESS` or `CAB_LIGHT` is on.

use std::marker::PhantomData;

use crate::buffers::Growing;
use crate::effects::{Effect, Look, Scene, Setup, Work};
use crate::lights::GlowData;
use crate::pipelines::{Kind, Mix, make, module, per_instance};
use crate::settings::Quality;
use crate::shaders::{Base, Program, wgsl};

/// What the light of lamps does.
#[derive(Clone, Debug, PartialEq)]
pub struct LampEffectSettings {}

impl LampEffectSettings {
    /// Those of a level of quality.
    pub fn of(_quality: Quality) -> Self {
        Self {}
    }

    /// With each number in the range the effects take.
    pub(crate) fn checked(self) -> Self {
        self
    }
}

impl Default for LampEffectSettings {
    fn default() -> Self {
        Self::of(Quality::default())
    }
}

/// What the application says about it in a frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct LampEffectInput<'a> {
    #[doc(hidden)]
    pub nothing: PhantomData<&'a ()>,
}

const GLOW: Program = Program::new("glow", Base::Air, &[wgsl!("lamps/glow")]);

/// The effects.
#[derive(Debug, Default)]
pub(crate) struct Lamps {
    glow: Option<wgpu::RenderPipeline>,
    glows: Option<Growing>,
}

impl Effect for Lamps {
    fn name(&self) -> &'static str {
        "lamps"
    }

    fn set(&mut self, setup: &Setup<'_>) {
        let gpu = setup.gpu;
        self.glows
            .get_or_insert_with(|| Growing::new(gpu, "glows", wgpu::BufferUsages::VERTEX));
        if setup.anew || self.glow.is_none() {
            let layout = setup.layouts.scene(gpu, "glow", None, false);
            let module = module(gpu, &GLOW);
            let kind = Kind {
                vertex: "vs_glow",
                fragment: "fs_glow",
                buffers: &[per_instance(size_of::<GlowData>(), &GlowData::ATTRIBUTES)],
                reacts: false,
                ..Kind::sprite("glow", &layout, &module, Mix::Add)
            };
            self.glow = Some(make(&gpu.device, setup.shape, &kind));
        }
    }

    fn on(&self, _: &Look<'_>) -> bool {
        true
    }

    fn prepare(&mut self, work: &mut Work<'_, '_>) {
        if let Some(glows) = &mut self.glows {
            glows.write(work.scene.gpu(), work.scene.glows());
        }
    }

    fn transparent(&self, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>) {
        if let (Some(pipeline), Some(glows), false) = (&self.glow, &self.glows, scene.glows().is_empty()) {
            pass.set_pipeline(pipeline);
            pass.set_vertex_buffer(0, glows.buffer.slice(..));
            pass.draw(0..4, 0..scene.glows().len() as u32);
        }
    }
}

/// The programs of this effect, for the tests which check them all.
#[cfg(test)]
pub(crate) const PROGRAMS: &[Program] = &[GLOW];
