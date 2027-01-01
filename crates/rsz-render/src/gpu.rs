// SPDX-License-Identifier: MPL-2.0
//! The one place where the graphics device is made. An upscaler of a vendor needs a device with extra extensions: it is
//! asked for here, and when the machine can't give it, the device is made without it.

use thiserror::Error;

use crate::rays::RaySupport;

/// Makes the device its own way, as a headset needs it. Whatever it can't do is done as without it.
pub trait DeviceMaker: std::fmt::Debug + Send + Sync {
    /// The entrance to the interface of the system. `None`: the usual one.
    fn instance(&self, wanted: &wgpu::InstanceDescriptor) -> Option<wgpu::Instance>;
    /// The card it has to be. `None`: it isn't there.
    fn adapter(&self, instance: &wgpu::Instance) -> Option<wgpu::Adapter>;
    /// The device on that card. `None`: any device on it will do.
    fn device(
        &self,
        adapter: &wgpu::Adapter,
        wanted: &wgpu::DeviceDescriptor<'_>,
    ) -> Option<(wgpu::Device, wgpu::Queue)>;
}

/// What is asked of the graphics card.
#[derive(Clone, Debug)]
pub struct GpuOptions {
    /// The interfaces which may be used. By default Vulkan, DirectX 12 and Metal, or what `WGPU_BACKEND` says.
    pub backends: wgpu::Backends,
    /// A laptop has two cards: take the slow one which saves the battery.
    pub low_power: bool,
    /// Take a renderer in software, for machines without a card.
    pub software: bool,
    /// Features which are good to have. Those the card lacks are left out, see [`Gpu::has`].
    pub wanted: wgpu::Features,
    /// Messages of the driver's own checks, slow.
    pub validation: bool,
    /// Ask for no more than every card gives, to see on a strong card how the renderer does on a weak one.
    pub modest: bool,
    /// As if the card had room for no more than so many bytes of textures, to see on a large card how a game does on a full one.
    pub room: Option<u64>,
    /// Make the device so that reflections can be followed by rays ([`RaySettings`](crate::RaySettings)), if the card can do that.
    /// [`Gpu::rays`] tells what came of it.
    pub rays: bool,
    /// Writes down what the driver compiles, so that what it crashes on is left out the next time.
    pub guard: Option<std::sync::Arc<dyn crate::DriverGuard>>,
    /// Makes the device its own way. It goes before DLSS: a device is made for one of them.
    pub maker: Option<std::sync::Arc<dyn DeviceMaker>>,
    /// Make the device so that DLSS can work on it, if the card has it. That leaves Vulkan as the only interface, unless there is no
    /// DLSS. [`Method::available`](crate::upscaling::Method::available) tells what came of it.
    #[cfg(feature = "dlss")]
    pub dlss: bool,
}

impl Default for GpuOptions {
    fn default() -> Self {
        Self {
            backends: wgpu::Backends::PRIMARY,
            low_power: false,
            software: false,
            wanted: wgpu::Features::empty(),
            validation: false,
            modest: false,
            room: None,
            rays: false,
            guard: None,
            maker: None,
            #[cfg(feature = "dlss")]
            dlss: false,
        }
    }
}

/// Why there is no graphics device.
#[derive(Debug, Error)]
pub enum GpuError {
    /// No card fits, or no driver.
    #[error("no graphics card can be used: {0}")]
    NoAdapter(#[from] wgpu::RequestAdapterError),
    /// The driver refused.
    #[error("the graphics card gives no device: {0}")]
    NoDevice(#[from] wgpu::RequestDeviceError),
    /// The window can't be drawn into.
    #[error("the window can't be drawn into: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    /// The card is too weak even for the lowest level of quality.
    #[error("the graphics card can't do what the renderer needs: {0}")]
    TooWeak(&'static str),
}

/// Textures a program may read when the pictures of the effects are among them: the frame has 5, a material 6, the effects 15, and
/// a few are left for programs with a group of their own.
pub(crate) const EFFECT_TEXTURES: u32 = 32;
/// Asked for where there are more.
const TEXTURES: u32 = 48;

/// The graphics device with its queue.
#[derive(Debug, Clone)]
pub struct Gpu {
    /// The entrance to the interface of the system, for making surfaces.
    pub instance: wgpu::Instance,
    /// The card.
    pub adapter: wgpu::Adapter,
    /// Makes the resources.
    pub device: wgpu::Device,
    /// Takes the work.
    pub queue: wgpu::Queue,
    pub(crate) guard: Option<std::sync::Arc<dyn crate::DriverGuard>>,
    /// [`GpuOptions::room`]
    pub(crate) room: Option<u64>,
    pub(crate) rays: RaySupport,
    /// The device was made for DLSS.
    #[cfg(feature = "dlss")]
    pub(crate) dlss: Option<crate::upscaling::dlss::Access>,
}

impl Gpu {
    /// A device which draws into textures only.
    pub fn headless(options: &GpuOptions) -> Result<Self, GpuError> {
        if let Some(maker) = &options.maker
            && let Some(instance) = maker.instance(&Self::entrance(options))
        {
            return Self::make_by(maker.as_ref(), instance, None, options);
        }
        #[cfg(feature = "dlss")]
        if let Some(gpu) = Self::for_dlss(options) {
            return Ok(gpu);
        }
        Self::make(Self::instance(options), None, options)
    }

    /// A device for a window, and the surface to draw into it.
    pub fn for_window(
        window: impl Into<wgpu::SurfaceTarget<'static>>,
        options: &GpuOptions,
    ) -> Result<(Self, wgpu::Surface<'static>), GpuError> {
        let window = window.into();
        if let Some(maker) = &options.maker
            && let Some(instance) = maker.instance(&Self::entrance(options))
        {
            let surface = instance.create_surface(window)?;
            let gpu = Self::make_by(maker.as_ref(), instance, Some(&surface), options)?;
            return Ok((gpu, surface));
        }
        #[cfg(feature = "dlss")]
        if options.dlss
            && let Some((instance, making)) = crate::upscaling::dlss::instance(&Self::entrance(options))
        {
            // a window has one surface at a time, and the surface belongs to its instance: from here on there is no other one
            let surface = instance.create_surface(window)?;
            let gpu = Self::make_with(instance, Some(&surface), options, Some(making))?;
            return Ok((gpu, surface));
        }
        let instance = Self::instance(options);
        let surface = instance.create_surface(window)?;
        Ok((Self::make(instance, Some(&surface), options)?, surface))
    }

    /// The device on the card `maker` wants. If that isn't there, or can't draw into the window, it is the usual one.
    fn make_by(
        maker: &dyn DeviceMaker,
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: &GpuOptions,
    ) -> Result<Self, GpuError> {
        let fits = |card: &wgpu::Adapter| surface.is_none_or(|surface| card.is_surface_supported(surface));
        let Some(adapter) = maker.adapter(&instance).filter(fits) else {
            tracing::warn!(
                "the graphics card which was asked for isn't there, or can't draw into the window"
            );
            return Self::make(instance, surface, options);
        };
        let descriptor = Self::wishes(&adapter, options)?;
        let mut made = maker.device(&adapter, &descriptor);
        if made.is_none() && crate::rays::support::asked(&descriptor) {
            tracing::warn!("the graphics device is made without ray queries");
            let plain = GpuOptions {
                rays: false,
                ..options.clone()
            };
            made = maker.device(&adapter, &Self::wishes(&adapter, &plain)?);
        }
        let (device, queue) = match made {
            Some(made) => made,
            None => Self::device(&adapter, descriptor, options)?,
        };
        let rays = crate::rays::support::of_device(&adapter, &device, options);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            guard: options.guard.clone(),
            room: options.room,
            rays,
            #[cfg(feature = "dlss")]
            dlss: None,
        })
    }

    /// The device made for DLSS, if there is DLSS.
    #[cfg(feature = "dlss")]
    fn for_dlss(options: &GpuOptions) -> Option<Self> {
        if !options.dlss {
            return None;
        }
        let (instance, making) = crate::upscaling::dlss::instance(&Self::entrance(options))?;
        let made = Self::make_with(instance, None, options, Some(making));
        made.ok().filter(|gpu| gpu.dlss.is_some())
    }

    fn instance(options: &GpuOptions) -> wgpu::Instance {
        wgpu::Instance::new(Self::entrance(options))
    }

    fn entrance(options: &GpuOptions) -> wgpu::InstanceDescriptor {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = options.backends;
        descriptor.flags = if options.validation {
            wgpu::InstanceFlags::debugging()
        } else {
            wgpu::InstanceFlags::empty()
        };
        descriptor.with_env()
    }

    #[cfg(feature = "dlss")]
    fn make(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: &GpuOptions,
    ) -> Result<Self, GpuError> {
        Self::make_with(instance, surface, options, None)
    }

    #[cfg(feature = "dlss")]
    fn make_with(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: &GpuOptions,
        making: Option<crate::upscaling::dlss::Making>,
    ) -> Result<Self, GpuError> {
        let adapter = Self::adapter(&instance, surface, options)?;
        let descriptor = Self::wishes(&adapter, options)?;
        let special = making.and_then(|making| crate::upscaling::dlss::device(&adapter, &descriptor, making));
        let (device, queue, dlss) = match special {
            Some((device, queue, access)) => (device, queue, Some(access)),
            None => {
                let (device, queue) = Self::device(&adapter, descriptor, options)?;
                (device, queue, None)
            }
        };
        let rays = crate::rays::support::of_device(&adapter, &device, options);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            guard: options.guard.clone(),
            room: options.room,
            rays,
            dlss,
        })
    }

    #[cfg(not(feature = "dlss"))]
    fn make(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: &GpuOptions,
    ) -> Result<Self, GpuError> {
        let adapter = Self::adapter(&instance, surface, options)?;
        let descriptor = Self::wishes(&adapter, options)?;
        let (device, queue) = Self::device(&adapter, descriptor, options)?;
        let rays = crate::rays::support::of_device(&adapter, &device, options);
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            guard: options.guard.clone(),
            room: options.room,
            rays,
        })
    }

    fn adapter(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface<'_>>,
        options: &GpuOptions,
    ) -> Result<wgpu::Adapter, GpuError> {
        let request = instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: if options.low_power {
                wgpu::PowerPreference::LowPower
            } else {
                wgpu::PowerPreference::HighPerformance
            },
            force_fallback_adapter: options.software,
            compatible_surface: surface,
            ..Default::default()
        });
        Ok(pollster::block_on(request)?)
    }

    /// What is asked of the card, within what it offers.
    fn wishes(
        adapter: &wgpu::Adapter,
        options: &GpuOptions,
    ) -> Result<wgpu::DeviceDescriptor<'static>, GpuError> {
        let offered = adapter.limits();
        if offered.max_storage_buffers_in_vertex_stage < 6 || offered.max_storage_buffers_per_shader_stage < 6
        {
            return Err(GpuError::TooWeak("storage buffers in shaders"));
        }
        let wanted = options.wanted
            | wgpu::Features::TEXTURE_COMPRESSION_BC
            | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES
            | CLOCK;
        let least = wgpu::Limits::defaults().or_worse_values_from(&offered);
        // a whole scenery needs more than the least a browser promises
        let limits = wgpu::Limits {
            max_texture_dimension_2d: offered.max_texture_dimension_2d.min(16384),
            max_buffer_size: offered.max_buffer_size.min(1 << 30),
            max_storage_buffer_binding_size: offered.max_storage_buffer_binding_size.min(1 << 30),
            max_sampled_textures_per_shader_stage: if options.modest {
                least.max_sampled_textures_per_shader_stage
            } else {
                offered.max_sampled_textures_per_shader_stage.min(TEXTURES)
            },
            ..least
        };
        let features = if options.modest {
            wanted & (adapter.features() - CLOCK)
        } else {
            wanted & adapter.features()
        };
        let mut descriptor = wgpu::DeviceDescriptor {
            label: Some("rsz-render"),
            required_features: features,
            required_limits: limits,
            ..Default::default()
        };
        if options.rays && crate::rays::support::of_adapter(adapter, options.modest) == RaySupport::There {
            crate::rays::support::ask(adapter, &mut descriptor);
        }
        Ok(descriptor)
    }

    fn device(
        adapter: &wgpu::Adapter,
        mut descriptor: wgpu::DeviceDescriptor<'static>,
        options: &GpuOptions,
    ) -> Result<(wgpu::Device, wgpu::Queue), GpuError> {
        let mut made = pollster::block_on(adapter.request_device(&descriptor));
        if let Err(error) = &made
            && crate::rays::support::asked(&descriptor)
        {
            tracing::warn!(%error, "the graphics device is made without ray queries");
            let plain = Self::wishes(
                adapter,
                &GpuOptions {
                    rays: false,
                    ..options.clone()
                },
            );
            // what is good for the device with them is good for the one without them
            if let Ok(plain) = plain {
                descriptor = plain;
            }
            made = pollster::block_on(adapter.request_device(&descriptor));
        }
        match made {
            Ok(made) => Ok(made),
            Err(error) if !options.wanted.is_empty() => {
                tracing::warn!(%error, "the graphics device is made without the extra features");
                descriptor.required_features = descriptor.required_features - options.wanted;
                Ok(pollster::block_on(adapter.request_device(&descriptor))?)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Makes something the driver has to compile programs for. `None`: it crashed on that before, so it is not made.
    pub(crate) fn guarded<T>(&self, key: impl Fn() -> String, make: impl FnOnce() -> T) -> Option<T> {
        let Some(guard) = &self.guard else {
            let key = key();
            tracing::info!(effect = %key, "preparing graphics effect");
            return Some(make());
        };
        let (mut make, mut made) = (Some(make), None);
        let key = key();
        let run = guard.run(&key, &mut || made = make.take().map(|make| make()));
        if !run {
            tracing::warn!(key, "the driver crashed on this before: it is left out");
        }
        made
    }

    /// The name of the card and the interface, for the log.
    pub fn name(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({}, {:?})", info.name, info.backend, info.device_type)
    }

    /// Whether the device was made with all of `features`.
    pub fn has(&self, features: wgpu::Features) -> bool {
        self.device.features().contains(features)
    }

    /// Whether reflections can be followed by rays on this device, and if not, why.
    pub fn rays(&self) -> RaySupport {
        self.rays
    }

    /// Whether programs may read enough textures for the pictures of the effects. If not, the surfaces of the scene are drawn without
    /// what the effects add to them; the effects which work on the whole picture are there all the same.
    pub fn takes_effects(&self) -> bool {
        self.device.limits().max_sampled_textures_per_shader_stage >= EFFECT_TEXTURES
    }

    /// The most samples per pixel, up to `wanted`, which all targets of the renderer take.
    pub fn samples(&self, wanted: u32) -> u32 {
        use crate::targets::{ALBEDO, COLOUR, DEPTH, MOTION, NORMAL, REACTIVE};
        let can = |count: u32| {
            let formats = [COLOUR, DEPTH, MOTION, REACTIVE, NORMAL, ALBEDO];
            formats.iter().all(|&format| {
                self.adapter
                    .get_texture_format_features(format)
                    .flags
                    .sample_count_supported(count)
            })
        };
        // 4 samples are promised by every card
        let mut count = 1;
        for candidate in [2, 4, 8] {
            if candidate <= wanted && (candidate == 4 || (self.has(ADAPTER_FORMATS) && can(candidate))) {
                count = candidate;
            }
        }
        count
    }
}

const ADAPTER_FORMATS: wgpu::Features = wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES;
/// For the times of the passes.
const CLOCK: wgpu::Features = wgpu::Features::TIMESTAMP_QUERY
    .union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_ENCODERS)
    .union(wgpu::Features::TIMESTAMP_QUERY_INSIDE_PASSES);

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;

    /// Wants the card with a number in the list, and counts what it is asked for.
    #[derive(Debug)]
    struct Wants(usize, AtomicU32);

    impl DeviceMaker for Wants {
        fn instance(&self, wanted: &wgpu::InstanceDescriptor) -> Option<wgpu::Instance> {
            self.1.fetch_add(1, Ordering::Relaxed);
            let mut own = wgpu::InstanceDescriptor::new_without_display_handle();
            own.backends = wanted.backends;
            Some(wgpu::Instance::new(own))
        }

        fn adapter(&self, instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
            self.1.fetch_add(10, Ordering::Relaxed);
            let cards = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::all()));
            cards.into_iter().nth(self.0)
        }

        fn device(
            &self,
            _: &wgpu::Adapter,
            _: &wgpu::DeviceDescriptor<'_>,
        ) -> Option<(wgpu::Device, wgpu::Queue)> {
            self.1.fetch_add(100, Ordering::Relaxed);
            None
        }
    }

    fn made(number: usize) -> (Option<Gpu>, u32) {
        let maker = Arc::new(Wants(number, AtomicU32::new(0)));
        let options = GpuOptions {
            maker: Some(Arc::clone(&maker) as Arc<dyn DeviceMaker>),
            ..GpuOptions::default()
        };
        (Gpu::headless(&options).ok(), maker.1.load(Ordering::Relaxed))
    }

    #[test]
    fn a_card_which_is_not_there_leaves_the_usual_one() {
        let Ok(usual) = Gpu::headless(&GpuOptions::default()) else {
            return;
        };
        let (gpu, asked) = made(usize::MAX);
        assert_eq!(gpu.expect("the usual card").name(), usual.name());
        assert_eq!(asked, 11, "no device is asked of a card which isn't there");
    }

    #[test]
    fn the_card_which_is_asked_for_is_taken() {
        let instance = Gpu::instance(&GpuOptions::default());
        let cards = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::PRIMARY));
        for (number, card) in cards.iter().enumerate() {
            // one in software may be too weak, that is no fault of the choice
            let (Some(gpu), asked) = made(number) else {
                continue;
            };
            assert_eq!(gpu.adapter.get_info().device, card.get_info().device);
            assert_eq!(gpu.adapter.get_info().backend, card.get_info().backend);
            assert_eq!(asked, 111);
        }
    }
}
