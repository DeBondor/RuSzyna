// SPDX-License-Identifier: MPL-2.0
//! Direct3D 12 for a headset (`XR_KHR_d3d12_enable`): the device has to be on the card the runtime names, and the runtime gives the
//! pictures to draw into.

use openxr as xr;
use rsz_render::Gpu;
use windows::Win32::Graphics::Direct3D12::ID3D12Resource;
use windows_core::Interface;

use super::formats::choose_dxgi_format;
use super::{EyeSwapchain, HeadsetSystem, OpenXrSession};
use crate::types::{Eye, GraphicsApi, UnavailableReason};

/// Begins a session which draws with Direct3D 12.
#[allow(
    unsafe_code,
    reason = "Extracts D3D12 COM handles from wgpu::hal and wraps OpenXR ID3D12Resource swapchain handles"
)]
pub(super) fn open(system: &HeadsetSystem, gpu: &Gpu) -> Result<OpenXrSession<xr::D3D12>, UnavailableReason> {
    let mut info = system.info().clone();
    info.graphics = GraphicsApi::D3D12;

    // SAFETY: `gpu.device` was verified to use the Direct3D 12 backend.
    let hal_device = unsafe { gpu.device.as_hal::<wgpu::hal::api::Dx12>() }.ok_or_else(|| {
        UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: "wgpu device did not expose a D3D12 HAL handle".into(),
        }
    })?;

    let create_info = xr::d3d::SessionCreateInfoD3D12 {
        device: hal_device.raw_device().as_raw().cast(),
        queue: hal_device.raw_queue().as_raw().cast(),
    };

    // SAFETY: Device and queue pointers come directly from the live `wgpu` D3D12 device; `OpenXrSession::_device` keeps it until the
    // session is gone.
    let (session, waiter, stream) = unsafe {
        system
            .instance
            .create_session::<xr::D3D12>(system.id, &create_info)
    }
    .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let (dxgi_format, wgpu_format) =
        choose_dxgi_format(&formats).ok_or_else(|| UnavailableReason::UnsupportedGraphics {
            backend: "D3D12".into(),
            detail: "runtime offered no RGBA8/BGRA8/RGBA16F swapchain format".into(),
        })?;

    let make_eye = |eye: Eye| -> Result<EyeSwapchain<xr::D3D12>, UnavailableReason> {
        let size = info.eyes[eye.index()].size;
        let swapchain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: dxgi_format,
                sample_count: 1,
                width: size.0,
                height: size.1,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
        let raw_images = swapchain
            .enumerate_images()
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

        let extent = wgpu::Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        };
        let label = match eye {
            Eye::Left => "openxr_d3d12_left",
            Eye::Right => "openxr_d3d12_right",
        };
        let wgpu_desc = wgpu::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        };
        let mut textures = Vec::with_capacity(raw_images.len());
        for raw_res in raw_images {
            let ptr = raw_res.cast::<std::ffi::c_void>();
            // SAFETY: Borrow OpenXR's COM pointer and AddRef via `.clone()` so wgpu's Drop only
            // releases its own reference and never destroys OpenXR's swapchain image.
            let resource = unsafe { ID3D12Resource::from_raw_borrowed(&ptr) }
                .ok_or_else(|| {
                    UnavailableReason::RuntimeNotFound("null ID3D12Resource from OpenXR swapchain".into())
                })?
                .clone();
            let hal_tex = unsafe {
                wgpu::hal::dx12::Device::texture_from_raw(
                    resource,
                    wgpu_format,
                    wgpu::TextureDimension::D2,
                    extent,
                    1,
                    1,
                    None,
                )
            };
            let tex = unsafe {
                gpu.device.create_texture_from_hal::<wgpu::hal::api::Dx12>(
                    hal_tex,
                    &wgpu_desc,
                    wgpu::TextureUses::COLOR_TARGET,
                    false,
                )
            };
            textures.push(tex);
        }
        Ok(EyeSwapchain {
            swapchain,
            textures,
            size,
            acquired: None,
        })
    };

    let swapchains = [make_eye(Eye::Left)?, make_eye(Eye::Right)?];
    drop(hal_device);
    OpenXrSession::finish_setup(
        system,
        session,
        waiter,
        stream,
        swapchains,
        wgpu_format,
        info,
        gpu,
    )
}
