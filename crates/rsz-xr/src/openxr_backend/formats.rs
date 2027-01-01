// SPDX-License-Identifier: MPL-2.0
//! Which of the formats a runtime offers the pictures are made in.

/// Preferred Vulkan swapchain formats mapped to `wgpu::TextureFormat`.
pub(super) fn choose_vulkan_format(offered: &[u32]) -> Option<(u32, wgpu::TextureFormat)> {
    const PREFERRED: &[(u32, wgpu::TextureFormat)] = &[
        (43, wgpu::TextureFormat::Rgba8UnormSrgb), // VK_FORMAT_R8G8B8A8_SRGB
        (50, wgpu::TextureFormat::Bgra8UnormSrgb), // VK_FORMAT_B8G8R8A8_SRGB
        (37, wgpu::TextureFormat::Rgba8Unorm),     // VK_FORMAT_R8G8B8A8_UNORM
        (44, wgpu::TextureFormat::Bgra8Unorm),     // VK_FORMAT_B8G8R8A8_UNORM
        (97, wgpu::TextureFormat::Rgba16Float),    // VK_FORMAT_R16G16B16A16_SFLOAT
    ];
    PREFERRED.iter().copied().find(|&(vk, _)| offered.contains(&vk))
}

/// Preferred DXGI swapchain formats mapped to `wgpu::TextureFormat`.
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn choose_dxgi_format(offered: &[u32]) -> Option<(u32, wgpu::TextureFormat)> {
    const PREFERRED: &[(u32, wgpu::TextureFormat)] = &[
        (29, wgpu::TextureFormat::Rgba8UnormSrgb), // DXGI_FORMAT_R8G8B8A8_UNORM_SRGB
        (91, wgpu::TextureFormat::Bgra8UnormSrgb), // DXGI_FORMAT_B8G8R8A8_UNORM_SRGB
        (28, wgpu::TextureFormat::Rgba8Unorm),     // DXGI_FORMAT_R8G8B8A8_UNORM
        (87, wgpu::TextureFormat::Bgra8Unorm),     // DXGI_FORMAT_B8G8R8A8_UNORM
        (10, wgpu::TextureFormat::Rgba16Float),    // DXGI_FORMAT_R16G16B16A16_FLOAT
    ];
    PREFERRED
        .iter()
        .copied()
        .find(|&(dxgi, _)| offered.contains(&dxgi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swapchain_format_selection_prefers_srgb() {
        assert_eq!(
            choose_vulkan_format(&[37, 50, 43]),
            Some((43, wgpu::TextureFormat::Rgba8UnormSrgb))
        );
        assert_eq!(
            choose_vulkan_format(&[44, 50]),
            Some((50, wgpu::TextureFormat::Bgra8UnormSrgb))
        );
        assert_eq!(choose_vulkan_format(&[1, 2]), None);

        assert_eq!(
            choose_dxgi_format(&[28, 91, 29]),
            Some((29, wgpu::TextureFormat::Rgba8UnormSrgb))
        );
        assert_eq!(
            choose_dxgi_format(&[87, 91]),
            Some((91, wgpu::TextureFormat::Bgra8UnormSrgb))
        );
        assert_eq!(choose_dxgi_format(&[999]), None);
    }
}
