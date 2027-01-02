// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14metalfx.mm
//! The pictures between as Apple's MetalFX makes them, from macOS 26 on and on cards which have it.
//!
//! Like the scaler it records its work into a list of commands of its own. It takes the same as the way of this folder: both drawn pictures
//! without an interface, the depth and the movement of the new one. The depth of the last frame it keeps itself.
//!
//! It makes nothing of the first pictures after a cut or for another size. The way of this folder takes its place then, and for good once it
//! has failed.
#![allow(
    unsafe_code,
    reason = "the library of the system speaks Objective-C, and takes the textures of wgpu as Metal knows them"
)]

use objc2::msg_send;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_metal::MTLPixelFormat;

use super::{Moment, PLAIN};
use crate::gpu::Gpu;
use crate::metalfx::{class, list, output, texture, with_device};

/// The picture it makes the first one before, counted from the one it began with. Told to begin anew it gives back the drawn picture three times,
/// and twice where it has just been made.
const FIRST: u32 = 4;

/// What it is told of a frame which took longer, seconds.
const LONGEST: f32 = 0.25;

/// Where the world ends for it, metres. Ours has no end.
const FAR: f32 = 50_000.0;

fn descriptor() -> Option<&'static AnyClass> {
    class(c"MTLFXFrameInterpolatorDescriptor")
}

/// Whether the system and the card have it.
fn is_there(gpu: &Gpu) -> bool {
    let Some(class) = descriptor() else {
        return false;
    };
    // SAFETY: a question of the class, as its header has it
    with_device(gpu, |device| unsafe { msg_send![class, supportsDevice: device] }).unwrap_or(false)
}

/// What makes the pictures for one pair of sizes.
struct Maker {
    /// An `MTLFXFrameInterpolator`.
    own: Retained<AnyObject>,
    drawn: (u32, u32),
    shown: (u32, u32),
    /// What it writes.
    made: wgpu::TextureView,
}

// SAFETY: it is used by one thread at a time, and belongs to none
unsafe impl Send for Maker {}

impl Maker {
    fn new(gpu: &Gpu, drawn: (u32, u32), shown: (u32, u32)) -> Result<Self, &'static str> {
        let class = descriptor().ok_or("the library is gone")?;
        // SAFETY: the properties and their types are those of `MTLFXFrameInterpolatorDescriptor`
        let own: Option<Retained<AnyObject>> = with_device(gpu, |device| unsafe {
            let wish: Retained<AnyObject> = msg_send![class, new];
            let _: () = msg_send![&*wish, setColorTextureFormat: MTLPixelFormat::RGBA8Unorm];
            let _: () = msg_send![&*wish, setOutputTextureFormat: MTLPixelFormat::RGBA8Unorm];
            let _: () = msg_send![&*wish, setDepthTextureFormat: MTLPixelFormat::Depth32Float];
            let _: () = msg_send![&*wish, setMotionTextureFormat: MTLPixelFormat::RG16Float];
            let _: () = msg_send![&*wish, setInputWidth: drawn.0 as usize];
            let _: () = msg_send![&*wish, setInputHeight: drawn.1 as usize];
            let _: () = msg_send![&*wish, setOutputWidth: shown.0 as usize];
            let _: () = msg_send![&*wish, setOutputHeight: shown.1 as usize];
            msg_send![&*wish, newFrameInterpolatorWithDevice: device]
        })
        .ok_or("the card isn't drawn on through Metal")?;
        let own = own.ok_or("nothing makes pictures of these sizes")?;
        // nearer is more
        // SAFETY: a property of `MTLFXFrameInterpolator`
        let () = unsafe { msg_send![&*own, setDepthReversed: Bool::YES] };
        Ok(Self {
            own,
            drawn,
            shown,
            made: output(gpu, shown, PLAIN),
        })
    }

    /// Records the work into a list of its own.
    fn record(
        &self,
        gpu: &Gpu,
        moment: &Moment<'_>,
        [last, new]: [&wgpu::TextureView; 2],
        reset: bool,
    ) -> Result<wgpu::CommandEncoder, &'static str> {
        let own = &*self.own;
        // SAFETY: the properties and their types are those of `MTLFXFrameInterpolator`
        unsafe {
            let colour = texture(new, msg_send![own, colorTextureUsage])?;
            let before = texture(last, msg_send![own, colorTextureUsage])?;
            let depth = texture(moment.depth, msg_send![own, depthTextureUsage])?;
            let motion = texture(moment.motion, msg_send![own, motionTextureUsage])?;
            let output = texture(&self.made, msg_send![own, outputTextureUsage])?;
            let _: () = msg_send![own, setColorTexture: &*colour];
            let _: () = msg_send![own, setPrevColorTexture: &*before];
            let _: () = msg_send![own, setDepthTexture: &*depth];
            let _: () = msg_send![own, setMotionTexture: &*motion];
            let _: () = msg_send![own, setOutputTexture: &*output];
            // ours are shares of the picture, and it takes pixels
            let _: () = msg_send![own, setMotionVectorScaleX: moment.drawn.0 as f32];
            let _: () = msg_send![own, setMotionVectorScaleY: moment.drawn.1 as f32];
            let _: () = msg_send![own, setJitterOffsetX: moment.jitter.x];
            let _: () = msg_send![own, setJitterOffsetY: moment.jitter.y];
            let _: () = msg_send![own, setDeltaTime: moment.elapsed.clamp(1e-4, LONGEST)];
            let _: () = msg_send![own, setFieldOfView: (moment.half.y.atan() * 2.0).to_degrees()];
            let _: () = msg_send![own, setAspectRatio: moment.half.x / moment.half.y];
            let _: () = msg_send![own, setNearPlane: moment.near];
            let _: () = msg_send![own, setFarPlane: FAR];
            let _: () = msg_send![own, setShouldResetHistory: reset];
        }
        list(gpu, own)
    }
}

/// MetalFX as the maker of the pictures between.
pub(super) struct MetalFx {
    maker: Option<Maker>,
    /// How many pictures it has seen since it had to begin anew.
    seen: u32,
    /// It has failed, and the way of this folder takes its place.
    failed: bool,
}

impl std::fmt::Debug for MetalFx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetalFx")
            .field("sizes", &self.maker.as_ref().map(|made| (made.drawn, made.shown)))
            .field("failed", &self.failed)
            .finish()
    }
}

impl MetalFx {
    /// `None` where it isn't there.
    pub fn new(gpu: &Gpu) -> Option<Self> {
        is_there(gpu).then_some(Self {
            maker: None,
            seen: 0,
            failed: false,
        })
    }

    /// Nothing is made for a frame: the next one has to begin anew.
    pub fn leave_out(&mut self) {
        self.seen = 0;
    }

    /// Makes the picture between the last and the new one. `goes_on`: the picture before this one went through here, too.
    pub fn make(
        &mut self,
        gpu: &Gpu,
        moment: &Moment<'_>,
        pictures: [&wgpu::TextureView; 2],
        goes_on: bool,
    ) -> Option<wgpu::CommandEncoder> {
        if self.failed {
            return None;
        }
        let fits = |maker: &Maker| (maker.drawn, maker.shown) == (moment.drawn, moment.shown);
        autoreleasepool(|_| {
            let (maker, is_new) = match self.maker.take().filter(fits) {
                Some(maker) => (maker, false),
                None => (Maker::new(gpu, moment.drawn, moment.shown)?, true),
            };
            let reset = is_new || !goes_on || self.seen == 0;
            let list = maker.record(gpu, moment, pictures, reset)?;
            self.seen = if reset { 1 } else { self.seen.saturating_add(1) };
            self.maker = Some(maker);
            Ok(list)
        })
        .inspect_err(|error: &&str| {
            tracing::error!(
                error,
                "MetalFX makes no more pictures between, the other way takes its place"
            );
            self.failed = true;
        })
        .ok()
    }

    /// What was made, if there is something: of the first pictures it only gives back the drawn one.
    pub fn made(&self) -> Option<&wgpu::TextureView> {
        let maker = self.maker.as_ref().filter(|_| self.seen >= FIRST)?;
        Some(&maker.made)
    }
}
