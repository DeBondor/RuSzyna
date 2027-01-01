// SPDX-License-Identifier: MPL-2.0
//! Vulkan for a headset, as `XR_KHR_vulkan_enable2` wants it: the runtime makes the entrance and the device, names the card, and gives the
//! pictures to draw into.

use std::ffi::CStr;
use std::sync::atomic::Ordering;

use ash::vk;
use ash::vk::Handle as _;
use openxr as xr;
use rsz_render::Gpu;
use wgpu::hal::api::Vulkan;
use wgpu::hal::vulkan as hal;

use super::formats::choose_vulkan_format;
use super::{EyeSwapchain, HeadsetSystem, OpenXrSession};
use crate::types::{Eye, GraphicsApi, UnavailableReason};

/// The queue `wgpu` takes, of the first family.
const QUEUE: [f32; 1] = [1.0];

/// Makes `VkInstance` from what Vulkan is asked for. In the game the runtime does it, in a test Vulkan itself.
type MakeInstance<'a> = &'a dyn Fn(&ash::Entry, &vk::InstanceCreateInfo<'_>) -> Result<vk::Instance, String>;
/// Makes `VkDevice` in the same way.
type MakeDevice<'a> = &'a dyn Fn(
    &ash::Entry,
    &ash::Instance,
    vk::PhysicalDevice,
    &vk::DeviceCreateInfo<'_>,
) -> Result<vk::Device, String>;

/// The address through which the runtime reaches the functions of Vulkan.
#[allow(
    unsafe_code,
    reason = "ash and openxr have a type of their own each for vkGetInstanceProcAddr"
)]
fn loader(entry: &ash::Entry) -> xr::sys::platform::VkGetInstanceProcAddr {
    // SAFETY: both are `PFN_vkGetInstanceProcAddr`; `VkInstance` is a pointer in either
    unsafe { std::mem::transmute(entry.static_fn().get_instance_proc_addr) }
}

/// Vulkan as the runtime of the headset gives it.
pub(super) fn instance(system: &HeadsetSystem) -> Result<wgpu::Instance, String> {
    #[allow(unsafe_code, reason = "xrCreateVulkanInstanceKHR takes raw Vulkan structures")]
    let make = |entry: &ash::Entry, wanted: &vk::InstanceCreateInfo<'_>| {
        // SAFETY: `wanted` lives through the call, and the requirements were asked for when the system was found
        let made = unsafe {
            system.instance.create_vulkan_instance(
                system.id,
                loader(entry),
                std::ptr::from_ref(wanted).cast(),
            )
        };
        match made {
            Ok(Ok(made)) => Ok(vk::Instance::from_raw(made as usize as u64)),
            Ok(Err(code)) => Err(vk::Result::from_raw(code).to_string()),
            Err(error) => Err(error.to_string()),
        }
    };
    instance_by(&make)
}

#[allow(
    unsafe_code,
    reason = "a Vulkan instance somebody else made is given to wgpu through wgpu::hal"
)]
fn instance_by(make: MakeInstance<'_>) -> Result<wgpu::Instance, String> {
    let told = |error: vk::Result| error.to_string();
    // SAFETY: the Vulkan library of the system
    let entry = unsafe { ash::Entry::load() }.map_err(|error| error.to_string())?;
    // SAFETY: nothing is asked of the caller
    let version = unsafe { entry.try_enumerate_instance_version() }
        .map_err(told)?
        .unwrap_or(vk::API_VERSION_1_0);
    if version < vk::API_VERSION_1_1 {
        return Err("Vulkan is older than 1.1".into());
    }
    let flags = wgpu::InstanceFlags::empty();
    let extensions =
        hal::Instance::desired_extensions(&entry, version, flags).map_err(|error| error.to_string())?;
    let names: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
    let about = vk::ApplicationInfo::default()
        .application_name(c"RuSzyna")
        .engine_name(c"wgpu-hal")
        .api_version(vk::API_VERSION_1_3);
    let wanted = vk::InstanceCreateInfo::default()
        .application_info(&about)
        .enabled_extension_names(&names);
    let raw = make(&entry, &wanted)?;
    // SAFETY: `raw` was made from `entry` with `extensions`; without a callback wgpu owns it and destroys it at the end
    let made = unsafe {
        let layers = entry.enumerate_instance_layer_properties().unwrap_or_default();
        let has = |name: &CStr| layers.iter().any(|layer| layer.layer_name_as_c_str() == Ok(name));
        let raw = ash::Instance::load(entry.static_fn(), raw);
        let optimus = has(c"VK_LAYER_NV_optimus");
        hal::Instance::from_raw(
            entry,
            raw,
            version,
            0,
            None,
            extensions,
            flags,
            wgpu::MemoryBudgetThresholds::default(),
            optimus,
            wgpu::VulkanSwapchainKind::default(),
            None,
            None,
        )
    };
    let made = made.map_err(|error| error.to_string())?;
    // SAFETY: made just now, and nobody else has it
    Ok(unsafe { wgpu::Instance::from_hal::<Vulkan>(made) })
}

/// The card the runtime wants Vulkan on.
#[allow(unsafe_code, reason = "asks for the handles of Vulkan below wgpu")]
pub(super) fn card(system: &HeadsetSystem, instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
    // SAFETY: only read
    let raw = unsafe { instance.as_hal::<Vulkan>() }?
        .shared_instance()
        .raw_instance()
        .handle();
    // SAFETY: the instance was made by this runtime, as it asks for
    let wanted = unsafe {
        system
            .instance
            .vulkan_graphics_device(system.id, raw.as_raw() as usize as _)
    };
    let wanted = wanted
        .inspect_err(|err| tracing::warn!(%err, "the headset names no card"))
        .ok()?;
    card_by(instance, vk::PhysicalDevice::from_raw(wanted as usize as u64))
}

#[allow(unsafe_code, reason = "asks for the handles of Vulkan below wgpu")]
fn card_by(instance: &wgpu::Instance, wanted: vk::PhysicalDevice) -> Option<wgpu::Adapter> {
    let cards = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    cards.into_iter().find(|card| {
        // SAFETY: only read
        unsafe { card.as_hal::<Vulkan>() }.is_some_and(|card| card.raw_physical_device() == wanted)
    })
}

/// The device as the runtime of the headset makes it.
pub(super) fn device(
    system: &HeadsetSystem,
    adapter: &wgpu::Adapter,
    wanted: &wgpu::DeviceDescriptor<'_>,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
    #[allow(unsafe_code, reason = "xrCreateVulkanDeviceKHR takes raw Vulkan structures")]
    let make = |entry: &ash::Entry,
                _: &ash::Instance,
                card: vk::PhysicalDevice,
                wanted: &vk::DeviceCreateInfo<'_>| {
        // SAFETY: `wanted` lives through the call, and `card` is the one this runtime named
        let made = unsafe {
            system.instance.create_vulkan_device(
                system.id,
                loader(entry),
                card.as_raw() as usize as _,
                std::ptr::from_ref(wanted).cast(),
            )
        };
        match made {
            Ok(Ok(made)) => Ok(vk::Device::from_raw(made as usize as u64)),
            Ok(Err(code)) => Err(vk::Result::from_raw(code).to_string()),
            Err(error) => Err(error.to_string()),
        }
    };
    device_by(adapter, wanted, &make)
}

#[allow(
    unsafe_code,
    reason = "a Vulkan device somebody else made is given to wgpu through wgpu::hal"
)]
fn device_by(
    adapter: &wgpu::Adapter,
    wanted: &wgpu::DeviceDescriptor<'_>,
    make: MakeDevice<'_>,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
    // SAFETY: only read while `adapter` lives
    let card = unsafe { adapter.as_hal::<Vulkan>() }.ok_or("the card isn't used through Vulkan")?;
    let shared = card.shared_instance();
    let extensions = card.required_device_extensions(wanted.required_features);
    let mut features = card.physical_device_features(&extensions, wanted.required_features);
    let names: Vec<_> = extensions.iter().map(|name| name.as_ptr()).collect();
    let queues = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(0)
        .queue_priorities(&QUEUE)];
    let info = vk::DeviceCreateInfo::default()
        .queue_create_infos(&queues)
        .enabled_extension_names(&names);
    let info = features.add_to_device_create(info);
    let raw = make(
        shared.entry(),
        shared.raw_instance(),
        card.raw_physical_device(),
        &info,
    )?;
    // SAFETY: `raw` was made on this card with just these extensions, features and the first queue; without a callback wgpu owns it
    let open = unsafe {
        let raw = ash::Device::load(shared.raw_instance().fp_v1_0(), raw);
        card.device_from_raw(
            raw,
            None,
            &extensions,
            wanted.required_features,
            &wanted.required_limits,
            &wanted.memory_hints,
            0,
            0,
        )
    };
    let open = open.map_err(|error| error.to_string())?;
    drop(card);
    // SAFETY: opened on this adapter with what `wanted` says
    unsafe { adapter.create_device_from_hal::<Vulkan>(open, wanted) }.map_err(|error| error.to_string())
}

/// Begins a session which draws with Vulkan.
#[allow(
    unsafe_code,
    reason = "Extracts Vulkan handles from wgpu::hal and wraps OpenXR VkImage swapchain handles"
)]
pub(super) fn open(
    system: &HeadsetSystem,
    gpu: &Gpu,
) -> Result<OpenXrSession<xr::Vulkan>, UnavailableReason> {
    if !system.made.load(Ordering::Relaxed) {
        return Err(UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "the graphics device was not made by the OpenXR runtime".into(),
        });
    }
    let mut info = system.info().clone();
    info.graphics = GraphicsApi::Vulkan;

    // SAFETY: `gpu.device` was verified to use the Vulkan backend.
    let hal_device =
        unsafe { gpu.device.as_hal::<Vulkan>() }.ok_or_else(|| UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "wgpu device did not expose a Vulkan HAL handle".into(),
        })?;

    let create_info = xr::vulkan::SessionCreateInfo {
        instance: hal_device.shared_instance().raw_instance().handle().as_raw() as usize
            as xr::sys::platform::VkInstance,
        physical_device: hal_device.raw_physical_device().as_raw() as usize
            as xr::sys::platform::VkPhysicalDevice,
        device: hal_device.raw_device().handle().as_raw() as usize as xr::sys::platform::VkDevice,
        queue_family_index: hal_device.queue_family_index(),
        queue_index: hal_device.queue_index(),
    };

    // SAFETY: Handles come directly from the live `wgpu` Vulkan device; `OpenXrSession::_device` keeps it until the session is gone.
    let (session, waiter, stream) = unsafe {
        system
            .instance
            .create_session::<xr::Vulkan>(system.id, &create_info)
    }
    .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;

    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let (vk_format, wgpu_format) =
        choose_vulkan_format(&formats).ok_or_else(|| UnavailableReason::UnsupportedGraphics {
            backend: "Vulkan".into(),
            detail: "runtime offered no RGBA8/BGRA8/RGBA16F swapchain format".into(),
        })?;

    let make_eye = |eye: Eye| -> Result<EyeSwapchain<xr::Vulkan>, UnavailableReason> {
        let size = info.eyes[eye.index()].size;
        let swapchain = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                    | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: vk_format,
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
            Eye::Left => "openxr_vk_left",
            Eye::Right => "openxr_vk_right",
        };
        let hal_desc = wgpu::hal::TextureDescriptor {
            label: Some(label),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::COPY_DST,
            memory_flags: wgpu::hal::MemoryFlags::empty(),
            view_formats: Vec::new(),
            texture_binding_view_dimension: None,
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
        for raw_image in raw_images {
            let vk_image = vk::Image::from_raw(raw_image);
            // SAFETY: OpenXR owns the VkImage and its memory; External + no-op drop callback ensure
            // wgpu never destroys the swapchain image.
            let hal_tex = unsafe {
                hal_device.texture_from_raw(
                    vk_image,
                    &hal_desc,
                    Some(Box::new(|| ())),
                    wgpu::hal::vulkan::TextureMemory::External,
                )
            };
            let tex = unsafe {
                gpu.device.create_texture_from_hal::<Vulkan>(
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

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_render::{DeviceMaker, GpuOptions};

    /// Makes Vulkan's things as a runtime would, but with Vulkan alone.
    #[derive(Debug)]
    struct StandIn;

    impl DeviceMaker for StandIn {
        fn instance(&self, _: &wgpu::InstanceDescriptor) -> Option<wgpu::Instance> {
            #[allow(unsafe_code, reason = "vkCreateInstance")]
            // SAFETY: `wanted` comes from `instance_by`
            let make = |entry: &ash::Entry, wanted: &vk::InstanceCreateInfo<'_>| {
                let made = unsafe { entry.create_instance(wanted, None) };
                made.map(|made| made.handle()).map_err(|error| error.to_string())
            };
            instance_by(&make)
                .inspect_err(|error| eprintln!("no Vulkan: {error}"))
                .ok()
        }

        #[allow(unsafe_code, reason = "asks Vulkan for its cards")]
        fn adapter(&self, instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
            // SAFETY: only read
            let cards = unsafe {
                let inner = instance.as_hal::<Vulkan>()?.shared_instance();
                inner.raw_instance().enumerate_physical_devices()
            };
            card_by(instance, *cards.ok()?.last()?)
        }

        fn device(
            &self,
            adapter: &wgpu::Adapter,
            wanted: &wgpu::DeviceDescriptor<'_>,
        ) -> Option<(wgpu::Device, wgpu::Queue)> {
            #[allow(unsafe_code, reason = "vkCreateDevice")]
            // SAFETY: `wanted` comes from `device_by`
            let make = |_: &ash::Entry,
                        instance: &ash::Instance,
                        card: vk::PhysicalDevice,
                        wanted: &vk::DeviceCreateInfo<'_>| {
                let made = unsafe { instance.create_device(card, wanted, None) };
                made.map(|made| made.handle()).map_err(|error| error.to_string())
            };
            Some(device_by(adapter, wanted, &make).expect("a device"))
        }
    }

    #[test]
    fn a_device_somebody_else_made_draws() {
        let options = GpuOptions {
            maker: Some(std::sync::Arc::new(StandIn)),
            ..GpuOptions::default()
        };
        let Ok(gpu) = Gpu::headless(&options) else { return };
        if gpu.adapter.get_info().backend != wgpu::Backend::Vulkan {
            return;
        }
        let side = wgpu::Extent3d {
            width: 8,
            height: 8,
            depth_or_array_layers: 1,
        };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: side,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::GREEN),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        gpu.queue.submit([encoder.finish()]);
        let read = rsz_render::capture::read_texture(&gpu, &texture, 4).expect("the picture");
        assert!(read.chunks(4).all(|texel| texel == [0, 255, 0, 255]));
    }
}
