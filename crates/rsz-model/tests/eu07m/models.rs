// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_eu07m.cpp, tests/unit/test_skinning.cpp, tests/unit/test_clip.cpp
//! The models of the tests.

use rsz_core::glam::{Quat, Vec3};
use rsz_model::eu07m::*;

use crate::write::{pack_frame, pack_turn};

/// Puts a model together, table by table.
#[derive(Default)]
pub struct Maker(pub Contents);

impl Maker {
    pub fn string(&mut self, text: &str) -> u32 {
        let strings = &mut self.0.strings;
        let known = strings.iter().position(|string| string == text);
        known.unwrap_or_else(|| {
            strings.push(text.into());
            strings.len() - 1
        }) as u32
    }

    /// A node after all the others, which has to be on the last ones by the rules of the format.
    pub fn node(&mut self, name: &str, parent: i32) -> u32 {
        let id = self.0.nodes.len() as u32;
        let name = self.string(name);
        self.0.nodes.push(NodeRecord {
            name,
            parent,
            subtree_end: id + 1,
            ..NodeRecord::default()
        });
        let mut holder = usize::try_from(parent).ok();
        while let Some(at) = holder {
            self.0.nodes[at].subtree_end = id + 1;
            holder = usize::try_from(self.0.nodes[at].parent).ok();
        }
        id
    }

    pub fn component(&mut self, kind: FourCc, target_kind: u8, target: u32, data: &Payload) -> u32 {
        let all = &mut self.0.component_data;
        all.resize(all.len().next_multiple_of(4), 0);
        let id = self.0.components.len() as u32;
        self.0.components.push(ComponentRecord {
            kind,
            version: 1,
            target_kind,
            flags: 0,
            target,
            data_offset: all.len() as u32,
            data_size: data.0.len() as u32,
        });
        all.extend(&data.0);
        if target_kind == target::NODE {
            let node = &mut self.0.nodes[target as usize];
            if node.component_count == 0 {
                node.component_first = id;
            }
            node.component_count += 1;
        }
        id
    }

    /// A primitive which is a mesh of its own on a node.
    pub fn mesh(&mut self, node: u32, primitive: PrimitiveRecord) {
        self.0.meshes.push(MeshRecord {
            primitive_first: self.0.primitives.len() as u32,
            primitive_count: 1,
            skin: primitive.skin,
            flags: 0,
        });
        self.0.nodes[node as usize].mesh = self.0.meshes.len() as i32 - 1;
        self.0.primitives.push(PrimitiveRecord { node, ..primitive });
    }

    pub fn vertex(&mut self, position: [f32; 3], normal: Vec3, uv: [f32; 2]) {
        self.0.positions.push(position);
        self.0.attributes.push(AttributeRecord {
            frame: pack_frame(normal, Vec3::X, 1.0),
            uv,
        });
    }

    /// A clip with one track, which turns a node about `x`.
    pub fn swing(&mut self, name: &str, flags: u32, node: u32) -> u32 {
        let name = self.string(name);
        let contents = &mut self.0;
        contents.clips.push(ClipRecord {
            name,
            flags,
            track_first: contents.tracks.len() as u32,
            track_count: 1,
            duration: 2.0,
            reserved: [0; 3],
        });
        contents.tracks.push(TrackRecord {
            node,
            path: 1,
            interpolation: 1,
            key_count: 3,
            time_first: contents.key_times.len() as u32,
            value_first: contents.key_rotations.len() as u32,
            ..TrackRecord::default()
        });
        contents.key_times.extend([0.0, 1.0, 2.0]);
        let keys = [0.0_f32, 60.0, 0.0].map(|degrees| pack_turn(Quat::from_rotation_x(degrees.to_radians())));
        contents.key_rotations.extend(keys);
        contents.clips.len() as u32 - 1
    }
}

/// The data of a component.
#[derive(Default)]
pub struct Payload(pub Vec<u8>);

impl Payload {
    pub fn put<T: bytemuck::Pod>(mut self, value: T) -> Self {
        self.0.extend(bytemuck::bytes_of(&value));
        self
    }
}

pub fn payload() -> Payload {
    Payload::default()
}

const TRIANGLES: u32 = topology::TRIANGLES | primitive_flag::INDEXED | primitive_flag::OPAQUE;
const QUAD: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
const CORNERS: [u16; 6] = [0, 1, 2, 0, 2, 3];
const NO_TURN: [f32; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// Something in every section: a root, a body with a quad and a light, a hose skinned to two bones.
pub fn sample() -> Maker {
    let mut maker = Maker::default();
    let root = maker.node("root", -1);
    let body = maker.node("Body", root as i32);
    let hose = maker.node("hose", root as i32);
    let bones = [
        maker.node("hose_j0", hose as i32),
        maker.node("hose_j1", hose as i32),
    ];
    maker.0.nodes[body as usize].translation = [1.0, 2.0, 3.0];
    let name = maker.string("wagon/body.mat");
    maker.0.materials = vec![
        MaterialRecord {
            name,
            ..MaterialRecord::default()
        },
        MaterialRecord {
            replaceable: -1,
            ..MaterialRecord::default()
        },
    ];
    for [x, y] in QUAD {
        maker.vertex([x, y, 0.0], Vec3::Z, [x, y]);
    }
    maker.0.weights = vec![WeightRecord::default(); 4];
    maker.0.indices16.extend(CORNERS);
    maker.mesh(
        body,
        PrimitiveRecord {
            index_count: 6,
            vertex_count: 4,
            material: 0,
            flags: TRIANGLES,
            sphere: [0.5, 0.5, 0.0, 0.5_f32.sqrt()],
            ..PrimitiveRecord::default()
        },
    );
    // the vertex in the middle is shared by both bones
    for (z, weights) in [[255, 0], [128, 127], [0, 255]].into_iter().enumerate() {
        maker.vertex([0.0, 0.0, z as f32], Vec3::Z, [0.0; 2]);
        maker.0.weights.push(WeightRecord {
            joints: [0, 1, 0, 0],
            weights: [weights[0], weights[1], 0, 0],
        });
    }
    maker.mesh(
        hose,
        PrimitiveRecord {
            base_vertex: 4,
            vertex_count: 3,
            index_count: 3,
            material: 1,
            skin: 0,
            flags: topology::LINE_STRIP,
            ..PrimitiveRecord::default()
        },
    );
    maker.0.skins.push(SkinRecord {
        joint_first: 0,
        joint_count: 2,
        root: hose as i32,
        reserved: 0,
    });
    maker.0.joints = bones.map(|node| joint(node, NO_TURN)).to_vec();

    let hook = maker.string("hook");
    let socket = payload()
        .put(hook)
        .put([1_u8, 0, 2, 0])
        .put([0.0_f32, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    let socket = maker.component(component::SOCKET, target::NODE, body, &socket);
    let light = maker.component(component::LIGHT, target::NODE, body, &light(0));
    let chain = payload()
        .put([0_u8, 0, 2, 0])
        .put(0_i32)
        .put([0.0_f32; 4])
        .put([socket, NONE])
        .put(bones)
        .put(0.5_f32);
    maker.component(component::CHAIN, target::NODE, hose, &chain);
    let slot = payload()
        .put([3_u16, 0])
        .put([0.0_f32, -1.0, -1.0, -1.0])
        .put([1_u16, 0, 1, 0]);
    maker.component(component::LIGHT_SLOT, target::MODEL, 0, &slot.put([body, light]));

    maker.0.group_items = vec![4, 2];
    let group = maker.string("rigid head");
    maker.0.vertex_groups.push(VertexGroupRecord {
        name: group,
        mesh: 1,
        item_first: 0,
        item_count: 1,
        flags: group_flag::RANGES,
        component_first: 4,
        component_count: 1,
        reserved: 0,
    });
    let rigid = maker.string("rigid");
    let property = payload()
        .put(1_u32)
        .put(rigid)
        .put([0_u8; 4])
        .put([1_u32, 0, 0, 0]);
    maker.component(component::PROPERTIES, target::VERTEX_GROUP, 0, &property);
    maker.0.unknown.push(UnknownSection {
        id: FourCc(*b"ZZZZ"),
        data: vec![1, 2, 3],
    });
    finish(&mut maker);
    maker
}

/// The hashes of the names, and boxes which nobody goes by.
pub fn finish(maker: &mut Maker) {
    let contents = &mut maker.0;
    let names = contents.nodes.iter().enumerate();
    let index = names.map(|(node, record)| NameRecord {
        hash: hash(
            contents.strings[record.name as usize]
                .to_ascii_lowercase()
                .as_bytes(),
        ),
        node: node as u32,
        reserved: 0,
    });
    contents.name_index = index.collect();
    contents.name_index.sort_by_key(|entry| (entry.hash, entry.node));
    contents.bounds = vec![BoundsRecord::default(); contents.nodes.len() + 1];
}

pub fn joint(node: u32, inverse_bind: [f32; 12]) -> JointRecord {
    JointRecord {
        node,
        reserved: [0; 3],
        inverse_bind,
    }
}

/// The data of a source of light.
pub fn light(flags: u8) -> Payload {
    payload()
        .put([1_u8, flags, 0, 0])
        .put([1.0_f32, 0.5, 0.25, 1.0])
        .put([2.0_f32, 0.1, 40.0, 80.0])
        .put(2_i32)
        .put([100.0_f32, 0.5, 0.3])
}

/// The sample with two quads of two nodes joined into one primitive, the second a lamp of the light slot 3.
pub fn merged() -> Maker {
    let mut maker = sample();
    let first = maker.0.positions.len() as u32;
    for part in 0..2_u16 {
        for [x, y] in QUAD {
            maker.vertex([x, y, part.into()], Vec3::Z, [0.0; 2]);
        }
        maker.0.indices16.extend(CORNERS.map(|corner| corner + part * 4));
    }
    let count = maker.0.positions.len();
    maker.0.weights.resize(count, WeightRecord::default());
    maker.0.bindings.resize(count, BindingRecord::default());
    maker.0.bindings[count - 4..].fill(BindingRecord {
        joint: 1,
        slot: 3,
        role: 1,
        reserved: 0,
    });
    maker.mesh(
        0,
        PrimitiveRecord {
            first_index: 6,
            index_count: 12,
            base_vertex: first,
            vertex_count: 8,
            material: 0,
            skin: 1,
            flags: TRIANGLES | primitive_flag::RIGID_JOINTS | primitive_flag::LIGHT_SLOTS,
            ..PrimitiveRecord::default()
        },
    );
    maker.0.skins.push(SkinRecord {
        joint_first: 2,
        joint_count: 2,
        root: 0,
        reserved: 0,
    });
    maker.0.joints.extend([joint(1, NO_TURN), joint(2, NO_TURN)]);
    maker
}

/// The sample with a grid of 64 by 64 vertices on the root: enough for the codecs to have blocks of every kind.
pub fn grid() -> Maker {
    const SIDE: u16 = 64;
    let mut maker = sample();
    let (base_vertex, first_index) = (maker.0.positions.len() as u32, maker.0.indices16.len() as u32);
    for row in 0..SIDE {
        for column in 0..SIDE {
            let [x, z] = [column, row].map(|place| f32::from(place) * 0.1);
            let normal = Vec3::new(x.sin(), 1.0, z.cos());
            maker.vertex([x, x.sin() * z.cos(), z], normal, [x, z]);
            maker.0.weights.push(WeightRecord::default());
            if row + 1 < SIDE && column + 1 < SIDE {
                let corner = row * SIDE + column;
                let square = [0, 1, SIDE, 1, SIDE + 1, SIDE];
                maker.0.indices16.extend(square.map(|other| corner + other));
            }
        }
    }
    maker.mesh(
        0,
        PrimitiveRecord {
            first_index,
            index_count: maker.0.indices16.len() as u32 - first_index,
            base_vertex,
            vertex_count: u32::from(SIDE) * u32::from(SIDE),
            material: 0,
            flags: TRIANGLES,
            ..PrimitiveRecord::default()
        },
    );
    maker
}

/// The nodes of the tube.
pub const TUBE_BASE: u32 = 2;
pub const TUBE_TIP: u32 = 3;

/// A tube along `z`, 4 m long, with two bones: the base at the origin, and the tip at 2 m on the base. The vertices follow the
/// base below 1.5 m, the tip above 2.5 m, and both in between.
pub fn tube() -> Maker {
    const SIDES: u16 = 16;
    const RINGS: u16 = 21;
    let mut maker = Maker::default();
    let root = maker.node("tube_root", -1);
    let tube = maker.node("tube", root as i32);
    let base = maker.node("tube_base", root as i32);
    let tip = maker.node("tube_tip", base as i32);
    for (node, flags) in [(root, 0x8000), (tube, 0x10), (base, 0xC000), (tip, 0xC000)] {
        maker.0.nodes[node as usize].legacy_flags = flags;
    }
    maker.0.nodes[tip as usize].translation = [0.0, 0.0, 2.0];
    maker.0.materials.push(MaterialRecord {
        diffuse: [0.9, 0.4, 0.1, 1.0],
        ..MaterialRecord::default()
    });
    for ring in 0..RINGS {
        let z = 4.0 * f32::from(ring) / f32::from(RINGS - 1);
        let of_tip = ((z - 1.5).clamp(0.0, 1.0) * 255.0).round() as u8;
        for side in 0..SIDES {
            let (sin, cos) = (std::f32::consts::TAU * f32::from(side) / f32::from(SIDES)).sin_cos();
            maker.vertex(
                [0.3 * cos, 0.3 * sin, z],
                Vec3::new(cos, sin, 0.0),
                [f32::from(side) / 16.0, z],
            );
            maker.0.weights.push(WeightRecord {
                joints: [0, 1, 0, 0],
                weights: [255 - of_tip, of_tip, 0, 0],
            });
            if ring + 1 < RINGS {
                let (a, b) = (ring * SIDES + side, ring * SIDES + (side + 1) % SIDES);
                maker
                    .0
                    .indices16
                    .extend([a, b, b + SIDES, a, b + SIDES, a + SIDES]);
            }
        }
    }
    let primitive = PrimitiveRecord {
        vertex_count: maker.0.positions.len() as u32,
        index_count: maker.0.indices16.len() as u32,
        material: 0,
        skin: 0,
        flags: TRIANGLES,
        ..PrimitiveRecord::default()
    };
    maker.mesh(tube, primitive);
    maker.0.skins.push(SkinRecord {
        joint_first: 0,
        joint_count: 2,
        root: root as i32,
        reserved: 0,
    });
    let mut of_tip = NO_TURN;
    of_tip[11] = -2.0;
    maker.0.joints = vec![joint(base, NO_TURN), joint(tip, of_tip)];
    finish(&mut maker);
    maker
}

/// The tube with a channel `bend`, which turns the tip on a hinge about `x` within 1.2 rad, and one named `phase`, which goes
/// through the clip `swing` of the base.
pub fn tube_with_channels() -> Maker {
    let mut maker = tube();
    let clip = maker.swing("swing", 0, TUBE_BASE);
    let hinge = payload()
        .put([1_u8, 1, 0, 0])
        .put(NONE)
        .put([1.0_f32, 0.0, 0.0, -1.2, 1.2, 0.0, 0.0]);
    let hinge = maker.component(component::JOINT, target::NODE, TUBE_TIP, &hinge);
    let names = [maker.string("bend"), maker.string("phase")];
    let bend = payload().put(names[0]).put([-1.0_f32, 1.0, 0.0]).put([1_u16, 0]);
    let bend = bend.put([0_u32, hinge]).put([1.2_f32, 0.0]);
    maker.component(component::CHANNEL, target::MODEL, 0, &bend);
    let phase = payload().put(names[1]).put([0.0_f32, 1.0, 0.0]).put([1_u16, 0]);
    let phase = phase.put([1_u32, clip]).put([1.0_f32, 0.0]);
    maker.component(component::CHANNEL, target::MODEL, 0, &phase);
    maker
}

/// The tube with channels, a clip which plays and the components the others have not.
pub fn tube_with_all() -> Maker {
    let mut moving = tube_with_channels();
    moving.swing("bend", clip_flag::AUTOPLAY, TUBE_TIP);
    let name = moving.string("open");
    let variants = payload()
        .put(name)
        .put([2_u16, 1])
        .put([name, 0, 1, name, 1, 2])
        .put([1_u32, 2, 3]);
    moving.component(component::VARIANTS, target::MODEL, 0, &variants);
    let spring = payload()
        .put([3_u8, 1, 0, 0])
        .put([1, NONE, 2, NONE])
        .put([0.0_f32; 8]);
    moving.component(component::SPRING, target::MODEL, 0, &spring);
    let shape = payload().put([2_u8, 0, 0, 0]).put(name).put([0.1_f32; 10]);
    moving.component(component::COLLISION, target::MODEL, 0, &shape);
    let model = payload().put([name, NONE, name]);
    moving.component(component::MODEL_REFERENCE, target::MODEL, 0, &model);
    moving.component(
        component::EMITTER,
        target::MODEL,
        0,
        &payload().put(1_u32).put([0.0_f32, 1.0, 0.0]),
    );
    assert_eq!(moving.0.faults(9), [""; 0]);
    moving
}

/// The tube with a clip which has every kind of track: each part, stepped, in lines and as a spline.
pub fn tube_with_tracks() -> Maker {
    let mut maker = tube();
    let clips = [("steps", 0, 0), ("lines", 1, 1), ("splines", 2, 0)];
    for (name, curve, flags) in clips {
        let name = maker.string(name);
        let contents = &mut maker.0;
        let track_first = contents.tracks.len() as u32;
        for (node, path) in [
            (TUBE_BASE, 0),
            (TUBE_BASE, 1),
            (TUBE_TIP, 0),
            (TUBE_TIP, 1),
            (TUBE_TIP, 2),
        ] {
            // rotations have no splines in the format
            let interpolation = if path == 1 { curve.min(1) } else { curve };
            let track = TrackRecord {
                node,
                path,
                interpolation,
                key_count: 5,
                time_first: contents.key_times.len() as u32,
                ..TrackRecord::default()
            };
            contents.key_times.extend([0.1, 0.4, 1.3, 1.9, 2.7]);
            let wave = |key: u32, part: u32| (1.7 * key as f32 + 0.9 * part as f32 + node as f32).sin();
            if path == 1 {
                let value_first = contents.key_rotations.len() as u32;
                contents.tracks.push(TrackRecord { value_first, ..track });
                for key in 0..5 {
                    let turn = [0, 1, 2, 3].map(|part| wave(key, part));
                    contents
                        .key_rotations
                        .push(pack_turn(Quat::from_array(turn).normalize()));
                }
                continue;
            }
            let value_first = contents.key_vectors.len() as u32;
            contents.tracks.push(TrackRecord { value_first, ..track });
            let (middle, reach) = if path == 0 { (0.0, 0.5) } else { (1.0, 0.4) };
            for key in 0..if interpolation == 2 { 15 } else { 5 } {
                contents
                    .key_vectors
                    .push([0, 1, 2].map(|part| middle + reach * wave(key, part)));
            }
        }
        contents.clips.push(ClipRecord {
            name,
            flags,
            track_first,
            track_count: contents.tracks.len() as u32 - track_first,
            duration: 3.0,
            reserved: [0; 3],
        });
    }
    maker
}
