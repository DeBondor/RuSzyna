// SPDX-License-Identifier: MPL-2.0
//! Formats.

/// Linear light before the tone mapping.
pub const COLOUR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// Depth, 1 at the near plane and 0 at infinity.
pub const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Movement.
pub const MOTION: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// Reactive.
pub const REACTIVE: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
