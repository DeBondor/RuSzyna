// SPDX-License-Identifier: MPL-2.0
//! What the parts of Apple's MetalFX share: the scaler (`upscaling/metalfx.rs`) and the pictures between (`between/metalfx.rs`).
//!
//! The library is a part of the system. It is looked up while the game runs, so the game starts where there is none.
#![allow(
    unsafe_code,
    reason = "the library of the system speaks Objective-C, and takes the textures of wgpu as Metal knows them"
)]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ProtocolObject};
use objc2_metal::{MTLCommandBuffer, MTLDevice, MTLTexture, MTLTextureUsage};
use wgpu::hal::api::Metal;

use crate::gpu::Gpu;
use crate::targets::{TEXTURE, colour_attachment};

/// The library, loaded with the first question for one of its classes.
pub(crate) fn class(name: &CStr) -> Option<&'static AnyClass> {
    const PATH: &CStr = c"/System/Library/Frameworks/MetalFX.framework/MetalFX";
    /// `RTLD_LAZY`
    const LAZY: c_int = 1;
    unsafe extern "C" {
        fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    }
    static THERE: OnceLock<bool> = OnceLock::new();
    // SAFETY: a library of the system at its own place. It is never unloaded
    let there = *THERE.get_or_init(|| unsafe { !dlopen(PATH.as_ptr(), LAZY).is_null() });
    there.then(|| AnyClass::get(name)).flatten()
}

/// Does something with the card as Metal knows it. `None`: it isn't drawn on through Metal.
pub(crate) fn with_device<T>(gpu: &Gpu, then: impl FnOnce(&ProtocolObject<dyn MTLDevice>) -> T) -> Option<T> {
    // SAFETY: the device of wgpu is only borrowed
    let device = unsafe { gpu.device.as_hal::<Metal>() }?;
    Some(then(device.raw_device()))
}

/// A texture of `wgpu` as Metal knows it, if it can be used as the library wants to.
pub(crate) fn texture(
    view: &wgpu::TextureView,
    wanted: MTLTextureUsage,
) -> Result<Retained<ProtocolObject<dyn MTLTexture>>, &'static str> {
    // SAFETY: the texture of wgpu is only borrowed, and kept by who uses it
    let texture = unsafe { view.texture().as_hal::<Metal>() }.ok_or("a texture isn't Metal's")?;
    let raw = texture.raw_handle();
    if raw.usage().contains(wanted) {
        Ok(objc2::Message::retain(raw))
    } else {
        Err("a texture can't be used as the library wants to")
    }
}

/// Lets one of the library's things, which has been given all it needs, record its work into a list of commands of its own.
pub(crate) fn list(gpu: &Gpu, own: &AnyObject) -> Result<wgpu::CommandEncoder, &'static str> {
    let mut list = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("metalfx"),
        });
    // SAFETY: nothing else is recorded into this list, and wgpu ends it. Metal keeps what the list uses until the card is done with it,
    // and finds by itself which work has to wait for which
    let recorded = unsafe {
        list.as_hal_mut::<Metal, _, _>(|list| {
            let buffer: &ProtocolObject<dyn MTLCommandBuffer> = list?.raw_command_buffer()?;
            let _: () = msg_send![own, encodeToCommandBuffer: buffer];
            Some(())
        })
    };
    recorded.ok_or("there is no list of commands for it")?;
    Ok(list)
}

/// A picture the library can write. `wgpu` doesn't see that, and would empty it before it is read for the first time: so it is emptied now.
pub(crate) fn output(
    gpu: &Gpu,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
) -> wgpu::TextureView {
    let view = gpu
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("metalfx"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::RENDER_ATTACHMENT,
            ..TEXTURE
        })
        .create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("metalfx"),
        color_attachments: &[colour_attachment(&view)],
        ..wgpu::RenderPassDescriptor::default()
    }));
    gpu.queue.submit([encoder.finish()]);
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_class_which_is_not_there_is_no_reason_to_end() {
        assert!(class(c"MTLFXNobodyKnowsThis").is_none());
    }
}
