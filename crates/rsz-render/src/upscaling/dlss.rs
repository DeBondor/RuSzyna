// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/vulkan14/vulkan14dlss.h, rendering/vulkan14/vulkan14dlss.cpp
//! NVIDIA's DLSS, and at the full size DLAA, through the crate `dlss_wgpu`. Only with the feature `dlss` of this crate, on Vulkan and on
//! GeForce RTX cards.
//!
//! The device has to be made for it: [`GpuOptions::dlss`](crate::GpuOptions::dlss). NVIDIA's SDK is needed to build this; whoever takes it
//! accepts its licence, and it is not a part of RuSzyna.

use std::sync::{Arc, Mutex};

use dlss_wgpu::super_resolution::{
    DlssSuperResolution, DlssSuperResolutionExposure, DlssSuperResolutionRenderParameters,
};
use dlss_wgpu::{DlssError, DlssFeatureFlags, DlssPerfQualityMode, DlssSdk, FeatureSupport};
use uuid::Uuid;

use super::finish::Finish;
use super::fsr::phases;
use crate::gpu::Gpu;
use crate::targets::{COLOUR, TEXTURE};
use crate::upscale::{UpscaleInputs, Upscaler};

/// Tells RuSzyna from other programs, as NVIDIA's library wants it. It says nothing about the player.
const PROJECT: Uuid = Uuid::from_u128(0xdf83_1e77_a00a_4d3f_b0fd_9689_fd66_e9cf);
/// The number of NVIDIA among the makers of cards.
const NVIDIA: u32 = 0x10de;

/// What a device made for DLSS brings along.
#[derive(Clone)]
pub(crate) struct Access(Arc<Mutex<DlssSdk>>);

impl std::fmt::Debug for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Access")
    }
}

/// What is known about DLSS while the device is made.
pub(crate) struct Making(FeatureSupport);

/// An entrance to Vulkan with the extensions DLSS asks for. `None`: it can't be had, and any other entrance will do.
pub(crate) fn instance(descriptor: &wgpu::InstanceDescriptor) -> Option<(wgpu::Instance, Making)> {
    if !descriptor.backends.contains(wgpu::Backends::VULKAN) {
        tracing::info!("DLSS needs Vulkan, which is not among the interfaces allowed");
        return None;
    }
    let mut support = FeatureSupport::default();
    match dlss_wgpu::create_instance(PROJECT, descriptor, &mut support) {
        Ok(instance) if support.super_resolution_supported => Some((instance, Making(support))),
        Ok(_) => {
            tracing::info!("Vulkan has no extensions for DLSS on this computer");
            None
        }
        Err(error) => {
            tracing::warn!(%error, "DLSS can't be prepared");
            None
        }
    }
}

/// The device with the extensions DLSS asks for. `None`: this card or its driver has no DLSS.
pub(crate) fn device(
    adapter: &wgpu::Adapter,
    descriptor: &wgpu::DeviceDescriptor<'_>,
    Making(mut support): Making,
) -> Option<(wgpu::Device, wgpu::Queue, Access)> {
    let info = adapter.get_info();
    if info.vendor != NVIDIA || info.backend != wgpu::Backend::Vulkan {
        tracing::info!(card = info.name, "DLSS runs on GeForce RTX cards only");
        return None;
    }
    let limits = Some(descriptor.required_limits.clone());
    let made = dlss_wgpu::request_device(PROJECT, adapter, descriptor, &mut support, limits);
    let (device, queue) = made
        .inspect_err(|error| tracing::warn!(%error, "the graphics device can't be made for DLSS"))
        .ok()?;
    if !support.super_resolution_supported {
        tracing::info!(card = info.name, "the card has no DLSS");
        return None;
    }
    let sdk = DlssSdk::new(PROJECT, device.clone())
        .inspect_err(|error| tracing::warn!(%error, "DLSS doesn't start"))
        .ok()?;
    Some((device, queue, Access(sdk)))
}

/// The mode of DLSS for sides of the scene against those of the output, and the scale nearest to it that DLSS takes. Between a half and
/// the whole its modes take any size; below there is only a third.
fn mode(scale: f32) -> (DlssPerfQualityMode, f32) {
    match scale {
        _ if scale >= 0.999 => (DlssPerfQualityMode::Dlaa, 1.0),
        _ if scale >= 0.62 => (DlssPerfQualityMode::Quality, scale),
        _ if scale >= 0.54 => (DlssPerfQualityMode::Balanced, scale),
        _ if scale >= 0.42 => (DlssPerfQualityMode::Performance, scale.max(0.5)),
        _ => (DlssPerfQualityMode::UltraPerformance, 1.0 / 3.0),
    }
}

/// DLSS for a size of the output and a mode.
struct Context {
    upscaler: DlssSuperResolution,
    mode: DlssPerfQualityMode,
    shown: (u32, u32),
    /// What it writes: the picture of the renderer can't be written by programs.
    output: wgpu::TextureView,
}

/// DLSS as an [`Upscaler`].
pub struct Dlss {
    access: Access,
    context: Option<Context>,
    /// It can't be made or drawn with: from then on the picture is only stretched.
    failed: bool,
    finish: Finish,
}

impl std::fmt::Debug for Dlss {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Dlss")
            .field("shown", &self.context.as_ref().map(|context| context.shown))
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl Dlss {
    /// `None` when the device was not made for it. `sharpness`: 0 is none, 1 the most.
    pub fn new(gpu: &Gpu, sharpness: f32) -> Option<Self> {
        Some(Self {
            access: gpu.dlss.clone()?,
            context: None,
            failed: false,
            finish: Finish::new(gpu, sharpness),
        })
    }

    fn make(&self, gpu: &Gpu, mode: DlssPerfQualityMode, shown: (u32, u32)) -> Result<Context, DlssError> {
        // light without an upper end, movement of the size of the scene, a reversed depth, the exposure from outside
        let flags = DlssFeatureFlags::HighDynamicRange
            | DlssFeatureFlags::LowResolutionMotionVectors
            | DlssFeatureFlags::InvertedDepth;
        let sdk = Arc::clone(&self.access.0);
        let size = [shown.0, shown.1];
        let upscaler = DlssSuperResolution::new(size, mode, flags, sdk, &gpu.device, &gpu.queue)?;
        let output = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("dlss"),
            size: wgpu::Extent3d {
                width: shown.0,
                height: shown.1,
                depth_or_array_layers: 1,
            },
            format: COLOUR,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            ..TEXTURE
        });
        Ok(Context {
            upscaler,
            mode,
            shown,
            output: output.create_view(&wgpu::TextureViewDescriptor::default()),
        })
    }

    /// Records everything up to the picture of DLSS.
    fn draw(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
    ) -> Result<(), DlssError> {
        let (mode, _) = mode(inputs.drawn.0 as f32 / inputs.shown.0.max(1) as f32);
        let fits = |context: &Context| context.mode == mode && context.shown == inputs.shown;
        let mut anew = false;
        if !self.context.as_ref().is_some_and(fits) {
            // the old one goes first, with its pictures
            self.context = None;
            self.context = Some(self.make(gpu, mode, inputs.shown)?);
            anew = true;
        }
        let Some(context) = &mut self.context else {
            return Err(DlssError::NotInitialized);
        };
        let drawn = [inputs.drawn.0, inputs.drawn.1];
        let sizes = context.upscaler.render_resolution_range();
        if (0..2).any(|side| drawn[side] < sizes.start()[side] || drawn[side] > sizes.end()[side]) {
            return Err(DlssError::InvalidParameters);
        }
        let parameters = DlssSuperResolutionRenderParameters {
            color: inputs.colour,
            depth: inputs.depth,
            motion_vectors: inputs.motion,
            exposure: DlssSuperResolutionExposure::Manual {
                exposure: inputs.exposure,
                exposure_scale: None,
                pre_exposure: Some(1.0),
            },
            bias: Some(inputs.reactive),
            dlss_output: &context.output,
            reset: inputs.reset || anew,
            jitter_offset: inputs.jitter.to_array(),
            partial_texture_size: Some(drawn),
            // ours are shares of the picture, DLSS takes pixels
            motion_vector_scale: Some([drawn[0] as f32, drawn[1] as f32]),
        };
        let own = context.upscaler.render(parameters, encoder, &gpu.adapter)?;
        // the commands of DLSS come in a buffer of their own, which has to follow at once on what has been recorded so far: both go to
        // the card, and the rest of the frame is recorded into a new one
        let rest = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("frame after dlss"),
            });
        let before = std::mem::replace(encoder, rest);
        gpu.queue.submit([before.finish(), own]);
        Ok(())
    }
}

impl Upscaler for Dlss {
    fn jitter_length(&self, drawn: (u32, u32), shown: (u32, u32)) -> u32 {
        phases(drawn, shown, 128)
    }

    fn always(&self) -> bool {
        true
    }

    fn fitting(&self, scale: f32) -> f32 {
        mode(scale).1
    }

    fn set_sharpness(&mut self, gpu: &Gpu, sharpness: f32) {
        self.finish.set(gpu, sharpness);
    }

    fn upscale(
        &mut self,
        gpu: &Gpu,
        encoder: &mut wgpu::CommandEncoder,
        inputs: &UpscaleInputs<'_>,
        output: &wgpu::TextureView,
    ) {
        if !self.failed
            && let Err(error) = self.draw(gpu, encoder, inputs)
        {
            tracing::error!(%error, "DLSS is off from now on, the picture is only stretched");
            self.failed = true;
            self.context = None;
        }
        let source = self
            .context
            .as_ref()
            .map_or(inputs.colour, |context| &context.output);
        self.finish.draw(gpu, encoder, source, inputs.exposure, output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_without_it_gives_a_device_all_the_same() {
        let options = crate::GpuOptions {
            dlss: true,
            ..crate::GpuOptions::default()
        };
        // a machine without any card can't tell
        let Ok(gpu) = Gpu::headless(&options) else {
            return;
        };
        let there = super::super::Method::Dlss.available(&gpu);
        assert!(gpu.adapter.get_info().vendor == NVIDIA || !there);
        assert_eq!(Dlss::new(&gpu, 0.0).is_some(), there);
    }

    #[test]
    fn each_scale_has_a_mode_and_a_size_the_mode_takes() {
        assert_eq!(mode(1.0), (DlssPerfQualityMode::Dlaa, 1.0));
        assert_eq!(mode(0.67), (DlssPerfQualityMode::Quality, 0.67));
        assert_eq!(mode(0.58), (DlssPerfQualityMode::Balanced, 0.58));
        assert_eq!(mode(0.5), (DlssPerfQualityMode::Performance, 0.5));
        assert_eq!(mode(0.45), (DlssPerfQualityMode::Performance, 0.5));
        assert_eq!(mode(0.3), (DlssPerfQualityMode::UltraPerformance, 1.0 / 3.0));
        // what comes out goes in again
        for step in 25..=100 {
            let (first, scale) = mode(step as f32 / 100.0);
            assert_eq!(mode(scale), (first, scale));
        }
    }
}
