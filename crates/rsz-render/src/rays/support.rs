// SPDX-License-Identifier: MPL-2.0
//! Whether the card can follow rays, and what a device has to be asked for so that it does.

use crate::gpu::GpuOptions;

/// The most textures things in reflections may have. Things with further ones show their own tint alone.
pub(crate) const TEXTURES: u32 = 4096;

/// What a card needs besides the textures of the effects: rays in the programs of surfaces, and a list of textures out of which each
/// pixel may take another one.
const FEATURES: wgpu::Features = wgpu::Features::EXPERIMENTAL_RAY_QUERY
    .union(wgpu::Features::TEXTURE_BINDING_ARRAY)
    .union(wgpu::Features::SAMPLED_TEXTURE_AND_STORAGE_BUFFER_ARRAY_NON_UNIFORM_INDEXING)
    .union(wgpu::Features::PARTIALLY_BOUND_BINDING_ARRAY);

/// Whether reflections can be followed by rays.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RaySupport {
    /// The card could, but nobody asked for it: [`GpuOptions::rays`] was off when the device was made.
    #[default]
    NotAsked,
    /// They can.
    There,
    /// The card or its driver has no ray queries on this interface.
    NoRays,
    /// It has them, but takes too few textures at a time.
    FewTextures,
    /// The driver promised them and gave no device with them.
    Refused,
}

impl RaySupport {
    /// Whether reflections can be followed by rays.
    pub fn is_there(self) -> bool {
        self == Self::There
    }

    /// Why they can't, in English, for the log; `None` when they can or could.
    pub fn reason(self) -> Option<&'static str> {
        match self {
            Self::NotAsked | Self::There => None,
            Self::NoRays => Some("the card or its driver has no ray queries on this graphics interface"),
            Self::FewTextures => Some("the card takes too few textures at a time"),
            Self::Refused => Some("the driver gives no device with ray queries"),
        }
    }
}

/// What a card says before a device is made of it. `modest`: [`GpuOptions::modest`].
pub(crate) fn of_adapter(adapter: &wgpu::Adapter, modest: bool) -> RaySupport {
    let limits = adapter.limits();
    if modest || !adapter.features().contains(FEATURES) {
        RaySupport::NoRays
    } else if limits.max_binding_array_elements_per_shader_stage < TEXTURES
        || limits.max_sampled_textures_per_shader_stage < crate::gpu::EFFECT_TEXTURES
        || limits.max_acceleration_structures_per_shader_stage == 0
    {
        RaySupport::FewTextures
    } else {
        RaySupport::There
    }
}

/// Adds what rays need to the wishes for a device.
#[allow(
    unsafe_code,
    reason = "wgpu gives ray queries only to those who say that they know how new they are"
)]
pub(crate) fn ask(adapter: &wgpu::Adapter, wishes: &mut wgpu::DeviceDescriptor<'_>) {
    let offered = adapter.limits();
    wishes.required_features |= FEATURES;
    wishes.required_limits = wgpu::Limits {
        max_binding_array_elements_per_shader_stage: TEXTURES,
        ..wishes
            .required_limits
            .clone()
            .using_acceleration_structure_values(offered)
    };
    // SAFETY: nothing is asked of the one who calls but to know that wgpu may still have mistakes there. The structures are only built
    // out of buffers this crate fills, of sizes it has checked, and it is off unless the player asks for it.
    wishes.experimental_features = unsafe { wgpu::ExperimentalFeatures::enabled() };
}

/// Whether the wishes have what rays need.
pub(crate) fn asked(wishes: &wgpu::DeviceDescriptor<'_>) -> bool {
    wishes.required_features.contains(FEATURES)
}

/// What came of it.
pub(crate) fn of_device(adapter: &wgpu::Adapter, device: &wgpu::Device, options: &GpuOptions) -> RaySupport {
    let offered = of_adapter(adapter, options.modest);
    if !options.rays {
        // a player who looks for the setting learns that the card can't without having to try
        return match offered {
            RaySupport::There => RaySupport::NotAsked,
            lacking => lacking,
        };
    }
    let support = match offered {
        RaySupport::There if !device.features().contains(FEATURES) => RaySupport::Refused,
        other => other,
    };
    match support.reason() {
        Some(reason) => tracing::warn!(reason, "no reflections by ray tracing"),
        None => tracing::info!("reflections can be followed by rays"),
    }
    support
}
