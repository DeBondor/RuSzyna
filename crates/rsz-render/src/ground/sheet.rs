// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): `VisibleBlocks` of rendering/common/snowdrifts.cpp, `renderSnow` of
// rendering/vulkan14/vulkan14snow.cpp
//! The surface of the snow: a grid over the map of the ground, drawn in blocks. The far ones have fewer corners.

use glam::{DVec3, Mat4, Vec2, Vec3, Vec4Swizzles};
use wgpu::util::DeviceExt;

use crate::buffers::Growing;
use crate::effects::{Look, Scene, Setup};
use crate::layouts::OWN;
use crate::pipelines::{Deep, Kind, deep, make, module, per_instance};
use crate::shaders::{Base, Program, wgsl};

use super::GroundSettings;
use super::map::Place;

pub(super) const SHEET: Program = Program {
    name: "snow",
    base: Base::Lit,
    own: &[],
    // it is there only on cards which take the pictures of the effects
    effects: &[wgsl!("ground/snow")],
    without: &[],
};

/// Squares along a block.
const SQUARES: u32 = 16;
/// Cells along the largest block.
const LARGEST: u32 = SQUARES * 4;
/// Up and down from the camera a block may reach, metres: only the card knows the heights.
const TALL: f32 = 600.0;

/// A block of the grid: its first cell along `x` and `z`, and the cells from corner to corner.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
struct Block([u32; 4]);

const BLOCK: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![0 => Uint32x4];

#[derive(Debug)]
struct Made {
    cells: wgpu::BindGroupLayout,
    seen: wgpu::RenderPipeline,
    early: Option<wgpu::RenderPipeline>,
    corners: wgpu::Buffer,
    count: u32,
    blocks: Growing,
}

/// The surface of the snow.
#[derive(Debug, Default)]
pub(super) struct Sheet {
    made: Option<Made>,
    group: Option<wgpu::BindGroup>,
    blocks: u32,
}

/// The sides of what is seen, their inner side positive. The near and the far end are left out.
fn sides(clip: &Mat4) -> [glam::Vec4; 4] {
    let rows = clip.transpose();
    [
        rows.w_axis + rows.x_axis,
        rows.w_axis - rows.x_axis,
        rows.w_axis + rows.y_axis,
        rows.w_axis - rows.y_axis,
    ]
}

fn sees(sides: &[glam::Vec4; 4], low: Vec3, high: Vec3) -> bool {
    sides.iter().all(|side| {
        let farthest = Vec3::select(side.xyz().cmpge(Vec3::ZERO), high, low);
        side.xyz().dot(farthest) + side.w >= 0.0
    })
}

/// The blocks to draw of a map of `side` cells of `texel` metres whose corner is at `corner` from the camera.
fn blocks(clip: &Mat4, corner: Vec2, side: u32, texel: f32, reach: f32) -> Vec<Block> {
    let sides = sides(clip);
    let mut found = Vec::new();
    let mut waiting: Vec<(u32, u32, u32)> = (0..side.div_ceil(LARGEST))
        .flat_map(|z| (0..side.div_ceil(LARGEST)).map(move |x| (x * LARGEST, z * LARGEST, 4)))
        .collect();
    while let Some((x, z, step)) = waiting.pop() {
        if x >= side || z >= side {
            continue;
        }
        let long = (SQUARES * step) as f32 * texel;
        let low = corner + Vec2::new(x as f32, z as f32) * texel;
        let high = low + long + texel;
        // the nearest place of the block
        let near = Vec2::ZERO.clamp(low, high);
        if near.abs().max_element() > reach {
            continue;
        }
        let (bottom, top) = (Vec3::new(low.x, -TALL, low.y), Vec3::new(high.x, TALL, high.y));
        if !sees(&sides, bottom, top) {
            continue;
        }
        // half a metre from corner to corner up to 50 m away, one up to 110 m
        let fine = match step {
            4 => near.length() < 110.0,
            2 => near.length() < 50.0 * (texel * 2.0).max(1.0),
            _ => false,
        };
        if fine {
            let half = SQUARES * step / 2;
            for (dx, dz) in [(0, 0), (half, 0), (0, half), (half, half)] {
                waiting.push((x + dx, z + dz, step / 2));
            }
        } else {
            found.push((near.length(), Block([x, z, step, 0])));
        }
    }
    // the nearest first: they hide the others
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, block)| block).collect()
}

impl Sheet {
    pub fn set(&mut self, setup: &Setup<'_>, settings: &GroundSettings) {
        if !settings.cover || !settings.drifts || !setup.gpu.takes_effects() {
            *self = Self::default();
            return;
        }
        if setup.anew || self.made.is_none() {
            self.made = Some(Made::new(setup));
            self.group = None;
        }
    }

    /// Which blocks are seen, or none.
    pub fn prepare(&mut self, look: &Look<'_>, cells: Option<(&wgpu::TextureView, Place)>, settings: &GroundSettings) {
        self.blocks = 0;
        self.group = None;
        let (Some(made), Some((cells, place))) = (&mut self.made, cells) else {
            return;
        };
        let corner: DVec3 = place.0 - look.camera.position;
        let reach = settings.map_texel * settings.map_size as f32 * 0.5;
        let found = blocks(
            &look.view.clip,
            Vec2::new(corner.x as f32, corner.z as f32),
            settings.map_size,
            settings.map_texel,
            reach,
        );
        self.blocks = found.len() as u32;
        made.blocks.write(look.gpu, &found);
        self.group = Some(look.gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("snow"),
            layout: &made.cells,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(cells),
            }],
        }));
    }

    /// Nothing is drawn.
    pub fn rest(&mut self) {
        self.blocks = 0;
    }

    /// Draws it into the picture, or into the early depth.
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, early: bool) {
        let (Some(made), Some(group)) = (&self.made, &self.group) else {
            return;
        };
        let pipeline = if early { made.early.as_ref() } else { Some(&made.seen) };
        let Some(pipeline) = pipeline.filter(|_| self.blocks > 0) else {
            return;
        };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(OWN, group, &[]);
        pass.set_vertex_buffer(0, made.blocks.buffer.slice(..));
        pass.set_index_buffer(made.corners.slice(..), wgpu::IndexFormat::Uint16);
        pass.draw_indexed(0..made.count, 0, 0..self.blocks);
    }

    /// Triangles drawn in this frame, at most.
    #[cfg(test)]
    pub fn triangles(&self) -> u32 {
        self.made.as_ref().map_or(0, |made| made.count / 3) * self.blocks
    }
}

impl Made {
    fn new(setup: &Setup<'_>) -> Self {
        let (gpu, device) = (setup.gpu, &setup.gpu.device);
        let cells = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("snow"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Texture {
                    sample_type: crate::layouts::EXACT,
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let layout = setup.layouts.scene(gpu, "snow", Some(&cells), false);
        let shader = module(gpu, &SHEET);
        let buffers = [per_instance(size_of::<Block>(), &BLOCK)];
        let entry = setup.shape.entry("fs_sheet");
        let kind = Kind {
            vertex: "vs_sheet",
            fragment: &entry,
            buffers: &buffers,
            ..Kind::opaque("snow", &layout, &shader)
        };
        let across = SQUARES + 1;
        let corners: Vec<u16> = (0..SQUARES)
            .flat_map(|z| (0..SQUARES).map(move |x| z * across + x))
            .flat_map(|a| [a, a + across, a + 1, a + 1, a + across, a + across + 1])
            .map(|corner| corner as u16)
            .collect();
        Self {
            seen: make(device, setup.shape, &kind),
            early: setup.shape.early_depth.then(|| {
                deep(
                    device,
                    &Deep {
                        label: "snow, early depth",
                        layout: &layout,
                        module: &shader,
                        vertex: "vs_sheet",
                        fragment: Some("fs_sheet_depth"),
                        buffers: &buffers,
                        samples: setup.shape.samples,
                        cull: true,
                        shadows: false,
                        switches: setup.shape.switches,
                    },
                )
            }),
            count: corners.len() as u32,
            corners: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("snow"),
                contents: bytemuck::cast_slice(&corners),
                usage: wgpu::BufferUsages::INDEX,
            }),
            blocks: Growing::new(gpu, "snow", wgpu::BufferUsages::VERTEX),
            cells,
        }
    }
}

/// In the pass of the opaque things or of the early depth.
pub(super) fn draw(sheet: &Sheet, scene: &Scene<'_>, pass: &mut wgpu::RenderPass<'_>, early: bool) {
    scene.bind(pass);
    sheet.draw(pass, early);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, View};

    fn cells_of(found: &[Block]) -> u32 {
        found
            .iter()
            .map(|Block([_, _, step, _])| (SQUARES * step).pow(2))
            .sum()
    }

    #[test]
    fn the_blocks_seen_cover_the_view_once_and_no_more() {
        let camera = Camera::looking_at(DVec3::ZERO, DVec3::Z);
        let view = View::new(&camera, 1.78, Vec2::ZERO);
        let corner = Vec2::splat(-160.0);
        let found = blocks(&view.clip, corner, 640, 0.5, 160.0);
        // no cell twice
        let mut cells = std::collections::HashSet::new();
        for Block([x, z, step, _]) in &found {
            for dz in 0..SQUARES * step / 16 {
                for dx in 0..SQUARES * step / 16 {
                    assert!(cells.insert((x / 16 + dx, z / 16 + dz)));
                }
            }
        }
        // what is ahead is there, what is behind is not
        assert!(cells.contains(&(20, 21)) && cells.contains(&(20, 38)));
        assert!(!cells.contains(&(20, 5)));
        assert!(cells_of(&found) < 640 * 640 / 2, "{}", cells_of(&found));
        // near blocks are fine, far ones are not
        let steps = |far: bool| {
            let mut of_kind = found
                .iter()
                .filter(|Block([_, z, ..])| (*z > 560) == far && (*z >= 320 && *z < 380) != far);
            of_kind.next().map(|Block([_, _, step, _])| *step)
        };
        assert_eq!((steps(false), steps(true)), (Some(1), Some(4)));
    }

    #[test]
    fn looking_down_one_sees_little() {
        let camera = Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, -10.0, 1.0));
        let view = View::new(&camera, 1.78, Vec2::ZERO);
        let ahead = blocks(&view.clip, Vec2::splat(-160.0), 640, 0.5, 160.0);
        assert!(!ahead.is_empty());
    }
}
