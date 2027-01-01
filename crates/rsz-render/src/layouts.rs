// SPDX-License-Identifier: MPL-2.0
//! The groups of bindings the programs of the scene share.
//!
//! Every program of the scene has the same groups: [`FRAME`], [`EFFECTS`], [`VIEW`], [`OWN`]. They go from the one which changes the
//! least to the one which changes the most, for when a group changes, wgpu binds all groups after it again: with the material
//! before the effects a frame of many materials took 4 % longer.

use glam::{Mat4, Vec4};

use crate::collect::Record;
use crate::effects::slots;
use crate::gpu::Gpu;
use crate::lights::LampData;
use crate::uniforms::FrameData;

/// The number of the group with the frame, the lamps, the sky and the maps of the shadows. It stays bound through a whole pass.
pub(crate) const FRAME: u32 = 0;
/// The number of the group with what the effects give, see [`slots`]. It stays bound through a whole pass.
pub(crate) const EFFECTS: u32 = 1;
/// The number of the group read from a moving offset: the view of a shadow map, the place of a section.
pub(crate) const VIEW: u32 = 2;
/// The number of the group which is a program's own: the material for models.
pub(crate) const OWN: u32 = 3;
/// The number of the group with what rays go through ([`rays`](crate::rays)), which only devices with rays have. It is in the place of [`VIEW`]
/// in all programs which don't ask for that: none asks for both. After the material it would be bound again with each, and then wgpu goes
/// through all of its structures and textures: with a thousand draws
/// the threads which finish the commands took 14 ms longer.
pub(crate) const RAYS: u32 = VIEW;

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

/// A uniform buffer of so many bytes, which is the size of the structure in the shader; 0: not known beforehand. wgpu looks at
/// each buffer whose size it does not know again for every draw, so the groups of the scene name them all.
pub(crate) fn uniform_entry(binding: u32, moving: bool, bytes: usize) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: moving,
            min_binding_size: wgpu::BufferSize::new(bytes as u64),
        },
        count: None,
    }
}

/// The groups all programs of the scene share.
#[derive(Debug)]
pub(crate) struct Layouts {
    /// Of the group [`FRAME`].
    pub frame: wgpu::BindGroupLayout,
    /// Of the group [`OWN`] of models.
    pub material: wgpu::BindGroupLayout,
    /// Of the group [`EFFECTS`]. Without any binding for cards which take too few textures.
    pub effects: wgpu::BindGroupLayout,
    /// Of the group [`VIEW`].
    pub pass: wgpu::BindGroupLayout,
    /// Of the group [`RAYS`], if the device has rays.
    pub rays: Option<crate::rays::Base>,
}

fn frame_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    // `bytes` are those of one thing in the list
    let storage = |binding, visibility, bytes: usize| wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: wgpu::BufferSize::new(bytes as u64),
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
        uniform_entry(0, false, size_of::<FrameData>()),
        storage(1, vertex, size_of::<Record>()),
        storage(2, both, size_of::<LampData>()),
        storage(3, both, size_of::<u32>()),
        array(4, wgpu::TextureSampleType::Depth),
        sampler_entry(5, wgpu::SamplerBindingType::Comparison),
        picture_entry(6, SMOOTH),
        sampler_entry(7, filtering),
        storage(8, vertex, size_of::<Vec4>()),
        picture_entry(9, EXACT),
        picture_entry(10, SMOOTH),
        sampler_entry(11, filtering),
        array(12, SMOOTH),
        storage(13, vertex, size_of::<u32>()),
        storage(14, vertex, size_of::<u32>()),
        storage(15, vertex, size_of::<crate::trees::Swaying>()),
        array(16, SMOOTH),
    ]
    .into_iter()
    .map(for_compute)
    .collect()
}

/// What the fragments of the scene read can be read by the compute programs of the effects too.
fn for_compute(entry: wgpu::BindGroupLayoutEntry) -> wgpu::BindGroupLayoutEntry {
    let visibility = if entry.visibility.contains(wgpu::ShaderStages::FRAGMENT) {
        entry.visibility | wgpu::ShaderStages::COMPUTE
    } else {
        entry.visibility
    };
    wgpu::BindGroupLayoutEntry { visibility, ..entry }
}

impl Layouts {
    /// `white`: a texture which is white.
    pub fn new(gpu: &Gpu, material: &wgpu::BindGroupLayout, white: &wgpu::TextureView) -> Self {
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
            pass: layout("pass", &[uniform_entry(0, true, size_of::<Mat4>())]),
            rays: crate::rays::Base::new(gpu, white),
        }
    }

    /// The layout of a program of the scene with the group [`OWN`], if it has one, and with the group [`VIEW`], if it asks for it.
    pub fn scene(
        &self,
        gpu: &Gpu,
        label: &str,
        own: Option<&wgpu::BindGroupLayout>,
        pass: bool,
    ) -> wgpu::PipelineLayout {
        let groups = [
            Some(&self.frame),
            Some(&self.effects),
            if pass {
                Some(&self.pass)
            } else {
                self.rays.as_ref().map(|rays| &rays.layout)
            },
            own,
        ];
        let used = groups
            .iter()
            .rposition(Option::is_some)
            .map_or(0, |last| last + 1);
        gpu.device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &groups[..used],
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
        let pass = [uniform_entry(0, true, size_of::<Mat4>())];
        let effects = slots::entries();
        for entry in [&frame[..], &material, &effects, &pass].into_iter().flatten() {
            if let BindingType::Buffer { min_binding_size, .. } = entry.ty {
                assert!(
                    min_binding_size.is_some(),
                    "binding {}: it slows every draw down",
                    entry.binding
                );
            }
        }
        for stage in [ShaderStages::VERTEX, ShaderStages::FRAGMENT] {
            let sum = |groups: &[&[wgpu::BindGroupLayoutEntry]]| {
                groups.iter().fold([0; 4], |sum, group| {
                    let more = count(group, stage);
                    [0, 1, 2, 3].map(|kind| sum[kind] + more[kind])
                })
            };
            let [textures, samplers, uniforms, storages] = sum(&[&frame, &material, &effects, &pass]);
            println!(
                "{stage:?}: {textures} textures, {samplers} samplers, {uniforms} uniform and {storages} storage buffers"
            );
            assert!(samplers <= limits.max_samplers_per_shader_stage);
            assert!(uniforms <= limits.max_uniform_buffers_per_shader_stage);
            assert!(storages <= limits.max_storage_buffers_per_shader_stage);
            // Metal has 31 places for all buffers of a stage, those of the vertices among them, and `wgpu` keeps two
            assert!(uniforms + storages + limits.max_vertex_buffers <= 29);
            // more than the 16 a browser promises, so there is a way without the effects
            assert!(textures <= EFFECT_TEXTURES, "{textures}");
            let [bare, ..] = sum(&[&frame, &material, &pass]);
            assert!(bare <= limits.max_sampled_textures_per_shader_stage, "{bare}");
        }
    }
}
