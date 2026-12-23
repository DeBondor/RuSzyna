// SPDX-License-Identifier: MPL-2.0
//! The groups of bindings the programs of the scene share.
//!
//! Every program of the scene has the same groups: 0 the frame, 1 what is its own (the material for models), 2 the effects,
//! 3 the view of a pass, read from a moving offset. So the groups 0 and 2 stay bound through a whole pass.

use crate::effects::slots;
use crate::gpu::Gpu;

pub(crate) fn picture_entry(
    binding: u32,
    sample_type: wgpu::TextureSampleType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) const SMOOTH: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: true };
pub(crate) const EXACT: wgpu::TextureSampleType = wgpu::TextureSampleType::Float { filterable: false };

pub(crate) fn sampler_entry(binding: u32, ty: wgpu::SamplerBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(ty),
        count: None,
    }
}

pub(crate) fn uniform_entry(binding: u32, moving: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: moving,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The groups all programs of the scene share.
#[derive(Debug)]
pub(crate) struct Layouts {
    /// Group 0: the frame, the lamps, the sky, the maps of the shadows.
    pub frame: wgpu::BindGroupLayout,
    /// Group 1 of models: their material.
    pub material: wgpu::BindGroupLayout,
    /// Group 2: see [`slots`]. Without any binding for cards which take too few textures.
    pub effects: wgpu::BindGroupLayout,
    /// Group 3: a buffer read from a moving offset: the view of a shadow map, the place of a section.
    pub pass: wgpu::BindGroupLayout,
}

fn frame_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let storage = |binding, visibility| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    let array = |binding, sample_type| wgpu::BindGroupLayoutEntry {
        ty: wgpu::BindingType::Texture {
            sample_type,
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        ..picture_entry(binding, sample_type)
    };
    let (vertex, both) = (wgpu::ShaderStages::VERTEX, wgpu::ShaderStages::VERTEX_FRAGMENT);
    let filtering = wgpu::SamplerBindingType::Filtering;
    vec![
        uniform_entry(0, false),
        storage(1, vertex),
        storage(2, both),
        storage(3, both),
        array(4, wgpu::TextureSampleType::Depth),
        sampler_entry(5, wgpu::SamplerBindingType::Comparison),
        picture_entry(6, SMOOTH),
        sampler_entry(7, filtering),
        storage(8, vertex),
        picture_entry(9, EXACT),
        picture_entry(10, SMOOTH),
        sampler_entry(11, filtering),
        array(12, SMOOTH),
        storage(13, vertex),
    ]
}

impl Layouts {
    pub fn new(gpu: &Gpu, material: &wgpu::BindGroupLayout) -> Self {
        let layout = |label, entries: &[_]| {
            gpu.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(label),
                    entries,
                })
        };
        let effects = if gpu.takes_effects() {
            slots::entries()
        } else {
            Vec::new()
        };
        Self {
            frame: layout("frame", &frame_entries()),
            material: material.clone(),
            effects: layout("effects", &effects),
            pass: layout("pass", &[uniform_entry(0, true)]),
        }
    }

    /// The layout of a program of the scene with a group of its own in the place 1, if it has one, and that of the pass in the
    /// place 3, if it asks for it.
    pub fn scene(
        &self,
        gpu: &Gpu,
        label: &str,
        own: Option<&wgpu::BindGroupLayout>,
        pass: bool,
    ) -> wgpu::PipelineLayout {
        let groups = [
            Some(&self.frame),
            own,
            Some(&self.effects),
            pass.then_some(&self.pass),
        ];
        gpu.device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: if pass { &groups } else { &groups[..3] },
                immediate_size: 0,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu::EFFECT_TEXTURES;
    use wgpu::{BindingType, BufferBindingType, ShaderStages};

    /// Bindings of a stage: textures, samplers, uniform buffers, storage buffers.
    fn count(entries: &[wgpu::BindGroupLayoutEntry], stage: ShaderStages) -> [u32; 4] {
        let mut counts = [0; 4];
        for entry in entries.iter().filter(|entry| entry.visibility.contains(stage)) {
            let kind = match entry.ty {
                BindingType::Texture { .. } => 0,
                BindingType::Sampler(_) => 1,
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                } => 2,
                BindingType::Buffer { .. } => 3,
                other => panic!("{other:?}"),
            };
            counts[kind] += 1;
        }
        counts
    }

    #[test]
    fn all_groups_together_keep_within_the_limits_of_ordinary_cards() {
        let limits = wgpu::Limits::defaults();
        let material = crate::resources::material_entries();
        let frame = frame_entries();
        let pass = [uniform_entry(0, true)];
        let effects = slots::entries();
        for stage in [ShaderStages::VERTEX, ShaderStages::FRAGMENT] {
            let sum = |groups: &[&[wgpu::BindGroupLayoutEntry]]| {
                groups.iter().fold([0; 4], |sum, group| {
                    let more = count(group, stage);
                    [0, 1, 2, 3].map(|kind| sum[kind] + more[kind])
                })
            };
            let [textures, samplers, uniforms, storages] = sum(&[&frame, &material, &effects, &pass]);
            println!("{stage:?}: {textures} textures, {samplers} samplers, {uniforms} uniform and {storages} storage buffers");
            assert!(samplers <= limits.max_samplers_per_shader_stage);
            assert!(uniforms <= limits.max_uniform_buffers_per_shader_stage);
            assert!(storages <= limits.max_storage_buffers_per_shader_stage);
            // more than the 16 a browser promises, so there is a way without the effects
            assert!(textures <= EFFECT_TEXTURES, "{textures}");
            let [bare, ..] = sum(&[&frame, &material, &pass]);
            assert!(bare <= limits.max_sampled_textures_per_shader_stage, "{bare}");
        }
    }
}
