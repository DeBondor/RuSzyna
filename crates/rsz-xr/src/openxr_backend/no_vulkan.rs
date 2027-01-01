// SPDX-License-Identifier: MPL-2.0
//! In the place of `vulkan.rs` on the systems of Apple, where `wgpu` has no Vulkan.

use super::HeadsetSystem;

pub(super) fn instance(_: &HeadsetSystem) -> Result<wgpu::Instance, String> {
    Err("there is no Vulkan on this system".into())
}

pub(super) fn card(_: &HeadsetSystem, _: &wgpu::Instance) -> Option<wgpu::Adapter> {
    None
}

pub(super) fn device(
    _: &HeadsetSystem,
    _: &wgpu::Adapter,
    _: &wgpu::DeviceDescriptor<'_>,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
    Err("there is no Vulkan on this system".into())
}
