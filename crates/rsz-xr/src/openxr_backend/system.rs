// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp
//! The runtime and the headset on it, before there is a graphics device: the runtime says which card the pictures have to be made on, and
//! with Vulkan it wants to make the device itself. So it is asked first, and `rsz-render` makes its device through it.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use openxr as xr;
use rsz_render::DeviceMaker;

use super::{load_entry_from_dir, load_system_entry};
use crate::types::{EyeInfo, GraphicsApi, HeadsetInfo, UnavailableReason};

/// The number a card has on this computer until the next start of it, the same in every interface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Luid(pub u64);

impl Luid {
    /// From the two halves Windows gives.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub(crate) fn of_halves(low: u32, high: i32) -> Self {
        Self((u64::from(high.cast_unsigned()) << 32) | u64::from(low))
    }
}

/// Picks the card with this number. A card which doesn't tell its number is none of them.
#[cfg(any(windows, test))]
pub(crate) fn pick<T>(cards: impl IntoIterator<Item = (Option<Luid>, T)>, wanted: Luid) -> Option<T> {
    let mut cards = cards.into_iter();
    cards
        .find(|(number, _)| *number == Some(wanted))
        .map(|(_, card)| card)
}

/// An OpenXR runtime with a headset on it. Given to [`GpuOptions::maker`](rsz_render::GpuOptions::maker) the graphics device is made as the
/// runtime wants it; then [`OpenXrHeadset::open`](super::OpenXrHeadset::open) begins the session.
pub struct HeadsetSystem {
    pub(super) instance: xr::Instance,
    pub(super) id: xr::SystemId,
    info: HeadsetInfo,
    vulkan: bool,
    /// The card Direct3D 12 has to run on.
    direct3d: Option<Luid>,
    /// The runtime made the Vulkan device, so a session may be begun on it.
    pub(super) made: AtomicBool,
}

impl std::fmt::Debug for HeadsetSystem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeadsetSystem")
            .field("info", &self.info)
            .field("vulkan", &self.vulkan)
            .field("direct3d", &self.direct3d)
            .finish_non_exhaustive()
    }
}

impl HeadsetSystem {
    /// Looks for a headset with the OpenXR loader of this computer.
    ///
    /// This may wake the runtime. Only call it when the player has switched the headset on, and never in a test.
    pub fn find() -> Result<Self, UnavailableReason> {
        Self::of_entry(&load_system_entry()?)
    }

    /// The same with the loader in `dir` and no other. Without one there nothing is started.
    pub fn find_in_dir(dir: &Path) -> Result<Self, UnavailableReason> {
        Self::of_entry(&load_entry_from_dir(dir)?)
    }

    fn of_entry(entry: &xr::Entry) -> Result<Self, UnavailableReason> {
        let supported = entry
            .enumerate_extensions()
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
        let mut enabled = xr::ExtensionSet::default();
        enabled.khr_vulkan_enable2 = supported.khr_vulkan_enable2 && !cfg!(target_vendor = "apple");
        enabled.khr_visibility_mask = supported.khr_visibility_mask;
        enabled.ext_user_presence = supported.ext_user_presence;
        let direct3d = enable_direct3d(&supported, &mut enabled);
        if !enabled.khr_vulkan_enable2 && !direct3d {
            return Err(UnavailableReason::UnsupportedGraphics {
                backend: "Vulkan/D3D12".into(),
                detail: "runtime exposes neither XR_KHR_vulkan_enable2 nor XR_KHR_d3d12_enable".into(),
            });
        }
        let app = xr::ApplicationInfo {
            application_name: "RuSzyna",
            application_version: 1,
            engine_name: "RuSzyna",
            engine_version: 1,
            api_version: xr::Version::new(1, 0, 0),
        };
        let instance = entry
            .create_instance(&app, &enabled, &[], &())
            .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
        let id = instance
            .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
            .map_err(|err| UnavailableReason::NoHeadset(err.to_string()))?;
        let info = describe(&instance, id, &enabled)?;
        // both have to be asked for before a session is begun with them, and one which fails leaves the other
        let vulkan = enabled.khr_vulkan_enable2
            && instance
                .graphics_requirements::<xr::Vulkan>(id)
                .inspect_err(|err| tracing::warn!(%err, "the headset can't be used with Vulkan"))
                .is_ok();
        let direct3d = if direct3d {
            wanted_card(&instance, id)
        } else {
            None
        };
        Ok(Self {
            instance,
            id,
            info,
            vulkan,
            direct3d,
            made: AtomicBool::new(false),
        })
    }

    /// What is known about the runtime and the headset.
    pub fn info(&self) -> &HeadsetInfo {
        &self.info
    }

    #[cfg(windows)]
    #[allow(
        unsafe_code,
        reason = "asks the Direct3D 12 adapter below wgpu for its number"
    )]
    fn direct3d_card(&self, instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
        let wanted = self.direct3d?;
        let cards = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::DX12));
        let numbered = cards.into_iter().map(|card| {
            // SAFETY: the adapter is only read, and lives as long as `card`
            let number = unsafe { card.as_hal::<wgpu::hal::api::Dx12>() }
                .and_then(|inner| unsafe { inner.raw_adapter().GetDesc1() }.ok())
                .map(|about| Luid::of_halves(about.AdapterLuid.LowPart, about.AdapterLuid.HighPart));
            (number, card)
        });
        pick(numbered, wanted)
    }

    #[cfg(not(windows))]
    fn direct3d_card(&self, _: &wgpu::Instance) -> Option<wgpu::Adapter> {
        None
    }
}

impl DeviceMaker for HeadsetSystem {
    fn instance(&self, wanted: &wgpu::InstanceDescriptor) -> Option<wgpu::Instance> {
        if self.vulkan && wanted.backends.contains(wgpu::Backends::VULKAN) {
            match super::vulkan::instance(self) {
                Ok(instance) => return Some(instance),
                Err(error) => tracing::warn!("the headset gives no Vulkan: {error}"),
            }
        }
        if self.direct3d.is_some() && wanted.backends.contains(wgpu::Backends::DX12) {
            let mut own = wgpu::InstanceDescriptor::new_without_display_handle();
            own.backends = wgpu::Backends::DX12;
            own.flags = wanted.flags;
            return Some(wgpu::Instance::new(own));
        }
        None
    }

    fn adapter(&self, instance: &wgpu::Instance) -> Option<wgpu::Adapter> {
        super::vulkan::card(self, instance).or_else(|| self.direct3d_card(instance))
    }

    fn device(
        &self,
        adapter: &wgpu::Adapter,
        wanted: &wgpu::DeviceDescriptor<'_>,
    ) -> Option<(wgpu::Device, wgpu::Queue)> {
        if adapter.get_info().backend != wgpu::Backend::Vulkan {
            // with Direct3D 12 the right card is enough
            return None;
        }
        let made = super::vulkan::device(self, adapter, wanted)
            .inspect_err(|error| tracing::warn!("the headset makes no Vulkan device: {error}"))
            .ok()?;
        self.made.store(true, Ordering::Relaxed);
        Some(made)
    }
}

/// Asks for Direct3D 12 where the runtime has it. The extension exists on Windows only.
#[cfg(windows)]
fn enable_direct3d(supported: &xr::ExtensionSet, enabled: &mut xr::ExtensionSet) -> bool {
    enabled.khr_d3d12_enable = supported.khr_d3d12_enable;
    enabled.khr_d3d12_enable
}

#[cfg(not(windows))]
fn enable_direct3d(_: &xr::ExtensionSet, _: &mut xr::ExtensionSet) -> bool {
    false
}

/// The card the runtime wants Direct3D 12 on.
#[cfg(windows)]
fn wanted_card(instance: &xr::Instance, id: xr::SystemId) -> Option<Luid> {
    instance
        .graphics_requirements::<xr::D3D12>(id)
        .inspect_err(|err| tracing::warn!(%err, "the headset can't be used with Direct3D 12"))
        .ok()
        .map(|wants| Luid::of_halves(wants.adapter_luid.LowPart, wants.adapter_luid.HighPart))
}

#[cfg(not(windows))]
fn wanted_card(_: &xr::Instance, _: xr::SystemId) -> Option<Luid> {
    None
}

fn describe(
    instance: &xr::Instance,
    id: xr::SystemId,
    enabled: &xr::ExtensionSet,
) -> Result<HeadsetInfo, UnavailableReason> {
    let runtime = instance
        .properties()
        .map_err(|err| UnavailableReason::RuntimeNotFound(err.to_string()))?;
    let none = |err: xr::sys::Result| UnavailableReason::NoHeadset(err.to_string());
    let system = instance.system_properties(id).map_err(none)?;
    let views = instance
        .enumerate_view_configuration_views(id, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(none)?;
    let [left, right] = views[..] else {
        let count = views.len();
        return Err(UnavailableReason::NoHeadset(format!(
            "it has {count} views, not 2"
        )));
    };
    let eye = |view: xr::ViewConfigurationView| EyeInfo {
        size: (
            view.recommended_image_rect_width.max(1),
            view.recommended_image_rect_height.max(1),
        ),
        max_size: (
            view.max_image_rect_width.max(1),
            view.max_image_rect_height.max(1),
        ),
        sample_count: view.recommended_swapchain_sample_count.max(1),
    };
    let version = runtime.runtime_version;
    Ok(HeadsetInfo {
        runtime_name: runtime.runtime_name,
        runtime_version: (version.major(), version.minor(), version.patch()),
        system_name: system.system_name,
        graphics: if enabled.khr_vulkan_enable2 {
            GraphicsApi::Vulkan
        } else {
            GraphicsApi::D3D12
        },
        eyes: [eye(left), eye(right)],
        has_visibility_mask: enabled.khr_visibility_mask,
        has_user_presence: enabled.ext_user_presence,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_the_runtime_wants_is_taken_and_no_other() {
        let strong = Luid::of_halves(0x1_2345, 0);
        let weak = Luid::of_halves(0x1_2346, 0);
        let cards = || [(Some(weak), "weak"), (None, "nameless"), (Some(strong), "strong")];
        assert_eq!(pick(cards(), strong), Some("strong"));
        assert_eq!(pick(cards(), weak), Some("weak"));
        // the same lower half is not enough
        assert_eq!(pick(cards(), Luid::of_halves(0x1_2345, 1)), None);
        assert_eq!(pick([(None, "nameless")], Luid(0)), None);
    }

    #[test]
    fn a_number_keeps_both_halves() {
        assert_eq!(Luid::of_halves(7, -1), Luid(0xffff_ffff_0000_0007));
        assert_eq!(Luid::of_halves(u32::MAX, 1), Luid(0x1_ffff_ffff));
    }
}
