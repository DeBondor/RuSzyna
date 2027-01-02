// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14metalfx.mm
//! The temporal scaler of Apple's MetalFX, from macOS 13 on and on cards which have it.
//!
//! It records its work itself into a list of commands which holds nothing else, for `wgpu` allows no other: [`Upscaler::apart`].
//!
//! Part of its work may be done by the Neural Engine of the Mac. A scaler is made for a pair of sizes, which takes some 70 ms and forgets the last
//! frames. Where the size follows the load one is made for all sizes up to that of the output instead. It is a little less sharp.
#![allow(
    unsafe_code,
    reason = "the library of the system speaks Objective-C, and takes the textures of wgpu as Metal knows them"
)]

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, sel};
use objc2_metal::{MTLPixelFormat, MTLTextureUsage};

use super::finish::Finish;
use super::fsr::{Fsr, phases};
use crate::gpu::Gpu;
use crate::metalfx::{class, list, output, texture, with_device};
use crate::targets::COLOUR;
use crate::upscale::{UpscaleInputs, Upscaler};

fn descriptor() -> Option<&'static AnyClass> {
    class(c"MTLFXTemporalScalerDescriptor")
}

/// Whether the system and the card have it.
pub(super) fn is_there(gpu: &Gpu) -> bool {
    let Some(class) = descriptor() else {
        return false;
    };
    // SAFETY: a question of the class, as its header has it
    with_device(gpu, |device| unsafe { msg_send![class, supportsDevice: device] }).unwrap_or(false)
}

/// How many times larger the picture may get, at least and at most.
fn limits(gpu: &Gpu) -> Option<(f32, f32)> {
    let class = descriptor()?;
    // SAFETY: as above. macOS 13 doesn't answer these
    let tells: bool =
        unsafe { msg_send![class, respondsToSelector: sel!(supportedInputContentMaxScaleForDevice:)] };
    if !tells {
        return Some((1.0, 2.0));
    }
    // SAFETY: as above
    with_device(gpu, |device| unsafe {
        (
            msg_send![class, supportedInputContentMinScaleForDevice: device],
            msg_send![class, supportedInputContentMaxScaleForDevice: device],
        )
    })
}

/// The scale nearest to `scale` which makes the picture no less than `least` and no more than `most` times larger.
fn nearest(scale: f32, (least, most): (f32, f32)) -> f32 {
    let least = least.max(1.0);
    scale.clamp(1.0 / most.max(least), 1.0 / least)
}

/// The scaler for a size of the output, and for one of the scene or for all.
struct Scaler {
    /// An `MTLFXTemporalScaler`.
    own: Retained<AnyObject>,
    /// `None`: any.
    drawn: Option<(u32, u32)>,
    shown: (u32, u32),
    /// It takes how little the movement says about a pixel, which it does from macOS 14.4 on.
    reacts: bool,
    /// What it writes: the picture of the renderer can't be written by programs.
    output: wgpu::TextureView,
}

// SAFETY: it is used by one thread at a time, and belongs to none
unsafe impl Send for Scaler {}

impl Scaler {
    /// `drawn`: `None` for one which takes every size `limits` allow.
    fn new(
        gpu: &Gpu,
        drawn: Option<(u32, u32)>,
        shown: (u32, u32),
        limits: (f32, f32),
    ) -> Result<Self, &'static str> {
        let largest = drawn.unwrap_or(shown);
        let class = descriptor().ok_or("the library is gone")?;
        // SAFETY: the properties and their types are those of `MTLFXTemporalScalerDescriptor`
        let (own, reacts) = with_device(gpu, |device| unsafe {
            let wish: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*wish, setColorTextureFormat: MTLPixelFormat::RGBA16Float];
            let _: () = msg_send![&*wish, setDepthTextureFormat: MTLPixelFormat::Depth32Float];
            let _: () = msg_send![&*wish, setMotionTextureFormat: MTLPixelFormat::RG16Float];
            let _: () = msg_send![&*wish, setOutputTextureFormat: MTLPixelFormat::RGBA16Float];
            let _: () = msg_send![&*wish, setInputWidth: largest.0 as usize];
            let _: () = msg_send![&*wish, setInputHeight: largest.1 as usize];
            if drawn.is_none() {
                let _: () = msg_send![&*wish, setInputContentPropertiesEnabled: true];
                let _: () = msg_send![&*wish, setInputContentMinScale: limits.0.max(1.0)];
                let _: () = msg_send![&*wish, setInputContentMaxScale: limits.1.max(1.0)];
            }
            let _: () = msg_send![&*wish, setOutputWidth: shown.0 as usize];
            let _: () = msg_send![&*wish, setOutputHeight: shown.1 as usize];
            // its programs are compiled at once, and not a slower one used meanwhile
            let _: () = msg_send![&*wish, setRequiresSynchronousInitialization: true];
            let reacts: bool = msg_send![&*wish, respondsToSelector: sel!(setReactiveMaskTextureEnabled:)];
            if reacts {
                let _: () = msg_send![&*wish, setReactiveMaskTextureEnabled: true];
                let _: () = msg_send![&*wish, setReactiveMaskTextureFormat: MTLPixelFormat::R8Unorm];
            }
            let own: Option<Retained<AnyObject>> = msg_send![&*wish, newTemporalScalerWithDevice: device];
            (own, reacts)
        })
        .ok_or("the card isn't drawn on through Metal")?;
        let own = own.ok_or("there is no scaler for these sizes")?;
        // nearer is more
        // SAFETY: a property of `MTLFXTemporalScaler`
        let () = unsafe { msg_send![&*own, setDepthReversed: true] };
        Ok(Self {
            own,
            drawn,
            shown,
            reacts,
            output: output(gpu, shown, COLOUR),
        })
    }

    /// Records the work into a list of its own.
    fn record(
        &self,
        gpu: &Gpu,
        inputs: &UpscaleInputs<'_>,
        reset: bool,
    ) -> Result<wgpu::CommandEncoder, &'static str> {
        let own = &*self.own;
        // SAFETY: the properties and their types are those of `MTLFXTemporalScaler`
        unsafe {
            let colour = texture(inputs.colour, msg_send![own, colorTextureUsage])?;
            let depth = texture(inputs.depth, msg_send![own, depthTextureUsage])?;
            let motion = texture(inputs.motion, msg_send![own, motionTextureUsage])?;
            let output = texture(&self.output, msg_send![own, outputTextureUsage])?;
            let exposure = texture(inputs.exposure, MTLTextureUsage::ShaderRead)?;
            let _: () = msg_send![own, setColorTexture: &*colour];
            let _: () = msg_send![own, setDepthTexture: &*depth];
            let _: () = msg_send![own, setMotionTexture: &*motion];
            let _: () = msg_send![own, setOutputTexture: &*output];
            let _: () = msg_send![own, setExposureTexture: &*exposure];
            if self.reacts {
                let reactive = texture(inputs.reactive, MTLTextureUsage::ShaderRead)?;
                let _: () = msg_send![own, setReactiveMaskTexture: &*reactive];
            }
            let _: () = msg_send![own, setInputContentWidth: inputs.drawn.0 as usize];
            let _: () = msg_send![own, setInputContentHeight: inputs.drawn.1 as usize];
            let _: () = msg_send![own, setJitterOffsetX: inputs.jitter.x];
            let _: () = msg_send![own, setJitterOffsetY: inputs.jitter.y];
            // ours are shares of the picture, and it takes pixels
            let _: () = msg_send![own, setMotionVectorScaleX: inputs.drawn.0 as f32];
            let _: () = msg_send![own, setMotionVectorScaleY: inputs.drawn.1 as f32];
            let _: () = msg_send![own, setReset: reset];
        }
        list(gpu, own)
    }
}

/// MetalFX as an [`Upscaler`].
pub(super) struct MetalFx {
    limits: (f32, f32),
    /// The size of the scene changes all the time.
    follows: bool,
    scaler: Option<Scaler>,
    finish: Finish,
    sharpness: f32,
    /// What takes its place once it has failed.
    other: Option<Fsr>,
}

impl std::fmt::Debug for MetalFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetalFx")
            .field(
                "sizes",
                &self.scaler.as_ref().map(|made| (made.drawn, made.shown)),
            )
            .field("failed", &self.other.is_some())
            .finish_non_exhaustive()
    }
}

impl MetalFx {
    /// `None` where it isn't there. `sharpness`: 0 is none, 1 the most. `follows`: the size of the scene will change all the time.
    pub fn new(gpu: &Gpu, sharpness: f32, follows: bool) -> Option<Self> {
        Some(Self {
            follows,
            limits: limits(gpu).filter(|_| is_there(gpu))?,
            scaler: None,
            finish: Finish::new(gpu, sharpness),
            sharpness,
            other: None,
        })
    }

    fn draw(&mut self, gpu: &Gpu, inputs: &UpscaleInputs<'_>) -> Result<wgpu::CommandEncoder, &'static str> {
        let drawn = (!self.follows).then_some(inputs.drawn);
        let fits = |scaler: &Scaler| (scaler.drawn, scaler.shown) == (drawn, inputs.shown);
        let mut reset = inputs.reset;
        let scaler = match self.scaler.take().filter(fits) {
            Some(scaler) => scaler,
            None => {
                reset = true;
                Scaler::new(gpu, drawn, inputs.shown, self.limits)?
            }
        };
        let list = scaler.record(gpu, inputs, reset)?;
        self.scaler = Some(scaler);
        Ok(list)
    }
}

impl Upscaler for MetalFx {
    fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32 {
        phases(drawn, shown, 128)
    }

    fn always(&self) -> bool {
        true
    }

    fn fitting(&self, scale: f32) -> f32 {
        match &self.other {
            Some(other) => other.fitting(scale),
            None => nearest(scale, self.limits),
        }
    }

    fn set_sharpness(&mut self, gpu: &Gpu, sharpness: f32) {
        self.sharpness = sharpness;
        self.finish.set(gpu, sharpness);
        if let Some(other) = &mut self.other {
            other.set_sharpness(gpu, sharpness);
        }
    }

    fn apart(&mut self, gpu: &Gpu, inputs: &UpscaleInputs<'_>) -> Option<wgpu::CommandEncoder> {
        if self.other.is_some() {
            return None;
        }
        autoreleasepool(|_| self.draw(gpu, inputs))
            .inspect_err(|error| {
                tracing::error!(error, "MetalFX is off from now on, FSR takes its place");
                self.other = Some(Fsr::new(gpu, self.sharpness));
            })
            .ok()
    }

    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    ) {
        if let Some(other) = &mut self.other {
            other.upscale(gpu, encoder, inputs, output);
        } else if let Some(scaler) = &self.scaler {
            self.finish
                .draw(gpu, encoder, &scaler.output, inputs.exposure, output);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scale_becomes_one_it_takes() {
        assert_eq!(nearest(0.67, (1.0, 3.0)), 0.67);
        assert_eq!(nearest(1.0, (1.0, 3.0)), 1.0);
        assert_eq!(nearest(0.25, (1.0, 3.0)), 1.0 / 3.0);
        assert_eq!(nearest(0.25, (1.0, 2.0)), 0.5);
        // a card which says nothing sound is asked for nothing but its own size
        assert_eq!(nearest(0.5, (0.0, 0.0)), 1.0);
    }
}
