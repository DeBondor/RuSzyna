// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_eu07m.cpp, tests/unit/test_eu07m_streaming.cpp, tests/unit/test_clip.cpp, tests/unit/test_skinning.cpp
//! Files of the format EU07M, written by the tests and read by the crate.

mod behaviour;
mod garbage;
mod models;
mod moving;
mod reference;
mod write;

use std::f32::consts::{FRAC_PI_2, PI};

use models::*;
use rsz_core::End;
use rsz_core::glam::{Mat4, Quat, Vec3};
use rsz_model::eu07m::*;
use rsz_model::rig::*;
use rsz_model::{Animation, Kind, LoadOptions, Model, Passes, Surface, e3d};
use rsz_text::{Diagnostics, MemoryFiles};
use write::*;

const PLAIN: Packing = Packing {
    zstd: false,
    meshopt: false,
    version: 1,
};

fn all_packings() -> impl Iterator<Item = Packing> {
    let ways = [
        (false, false, 1),
        (true, false, 1),
        (false, true, 0),
        (false, true, 1),
        (true, true, 1),
    ];
    ways.into_iter().map(|(zstd, meshopt, version)| Packing {
        zstd,
        meshopt,
        version,
    })
}

fn tools() -> ReadOptions<'static> {
    ReadOptions {
        verify_hash: true,
        keep_unknown: true,
        ..ReadOptions::default()
    }
}

fn rigged(contents: &Contents) -> Rigged {
    let diagnostics = Diagnostics::default();
    let rigged = read(
        &write(contents, PLAIN),
        "test",
        &LoadOptions::scenery(),
        None,
        &diagnostics,
    );
    rigged.unwrap_or_else(|fault| panic!("{fault}"))
}

fn assert_same(a: &Contents, b: &Contents) {
    // the records are plain data without gaps, so what they print is all there is in them
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}

#[test]
fn what_is_written_is_read_whichever_way_it_is_packed() {
    for maker in [sample(), merged(), grid(), tube_with_channels()] {
        assert_eq!(maker.0.faults(10), [""; 0]);
        for packing in all_packings() {
            let file = write(&maker.0, packing);
            let read = Contents::read(&file, &tools()).unwrap_or_else(|fault| panic!("{packing:?}: {fault}"));
            assert_same(&read, &maker.0);
        }
    }
}

#[test]
fn wide_indices_and_weights_are_read() {
    let mut contents = grid().0;
    contents.indices32 = contents.indices16.iter().map(|index| u32::from(*index)).collect();
    contents.indices16.clear();
    for primitive in &mut contents.primitives {
        primitive.flags |= primitive_flag::INDEX32;
    }
    let weights = contents.weights.iter().map(|weight| WideWeightRecord {
        joints: weight.joints.map(u16::from),
        weights: weight.weights.map(|weight| u16::from(weight) * 257),
    });
    contents.wide_weights = weights.collect();
    contents.weights.clear();
    contents.user_data = contents
        .positions
        .iter()
        .map(|[x, y, z]| [*x, *y, *z, 1.0])
        .collect();
    for packing in all_packings() {
        let read = Contents::read(&write(&contents, packing), &tools()).unwrap();
        assert_same(&read, &contents);
    }
}

#[test]
fn longer_records_of_a_later_version_are_read_by_what_is_known_of_them() {
    let contents = sample().0;
    let mut file = write(&contents, PLAIN);
    let mut table = [contents.nodes.len() as u32, 96].map(u32::to_le_bytes).concat();
    for node in &contents.nodes {
        table.extend(bytemuck::bytes_of(node));
        table.extend([0x5A; 16]);
    }
    let at = entry_place(&file, section::NODES);
    let mut entry = entry_at(&file, at);
    (entry.offset, entry.size, entry.stored_size) =
        (file.len() as u64, table.len() as u64, table.len() as u64);
    file.extend(table);
    put(&mut file, at, entry);
    let length = file.len() as u64;
    put(&mut file, 24, length);
    rehash(&mut file);
    let read = Contents::read(&file, &tools()).unwrap();
    assert_eq!(read.nodes, contents.nodes);
}

fn entry_at(file: &[u8], at: usize) -> SectionEntry {
    bytemuck::pod_read_unaligned(&file[at..at + size_of::<SectionEntry>()])
}

/// Where the entry of the section is in the list.
fn entry_place(file: &[u8], id: FourCc) -> usize {
    let mut places = (0..).map(|entry| 64 + entry * size_of::<SectionEntry>());
    places.find(|at| entry_at(file, *at).id == id).unwrap()
}

fn put<T: bytemuck::Pod>(file: &mut [u8], at: usize, value: T) {
    file[at..at + size_of::<T>()].copy_from_slice(bytemuck::bytes_of(&value));
}

fn rehash(file: &mut [u8]) {
    let hash = hash(&file[64..]);
    put(file, 32, hash);
}

#[test]
fn broken_files_are_refused_with_a_reason() {
    let good = write(&sample().0, PLAIN);
    let place = |id| entry_at(&good, entry_place(&good, id)).offset as usize;
    let node = |number: usize| place(section::NODES) + 8 + number * size_of::<NodeRecord>();
    type Change<'c> = Box<dyn Fn(&mut Vec<u8>) + 'c>;
    let entry = |id: FourCc, change: fn(&mut SectionEntry)| -> Change<'_> {
        let at = entry_place(&good, id);
        Box::new(move |file| {
            let mut entry = entry_at(file, at);
            change(&mut entry);
            put(file, at, entry);
        })
    };
    let word = |at: usize, value: u32| -> Change<'_> { Box::new(move |file| put(file, at, value)) };
    let unknown = FourCc(*b"ZZZZ");
    let slot: ComponentRecord = {
        let at = place(section::COMPONENTS) + 8 + 3 * size_of::<ComponentRecord>();
        bytemuck::pod_read_unaligned(&good[at..at + size_of::<ComponentRecord>()])
    };
    assert_eq!(slot.kind, component::LIGHT_SLOT);
    let slot = place(section::COMPONENT_DATA) + slot.data_offset as usize + 28;
    let cases: Vec<(Change<'_>, &str)> = vec![
        (Box::new(|file| file.truncate(good.len() / 2)), "cut short"),
        (Box::new(|file| file.truncate(63)), "shorter than its head"),
        (Box::new(|file| file[0] = b'X'), "isn't an EU07M"),
        (Box::new(|file| file[4] = 2), "version 2.0"),
        (word(24, 32), "claims 32"),
        (word(16, 0xFFFF_FFF0), "list of the sections"),
        (
            entry(section::NODES, |entry| entry.offset = u64::MAX),
            "outside the file",
        ),
        (
            entry(section::NODES, |entry| entry.size = 1 << 31),
            "claims 2147483648",
        ),
        (entry(section::NODES, |entry| entry.size += 1), "should have"),
        (
            entry(section::NODES, |entry| entry.flags |= section_flag::ZSTD),
            "doesn't unpack",
        ),
        (
            entry(section::NODES, |entry| entry.flags |= section_flag::MESHOPT),
            "only the vertices",
        ),
        (entry(section::BOUNDS, |entry| entry.id = section::NODES), "twice"),
        (
            entry(section::MATERIALS, |entry| entry.id = FourCc(*b"QQQQ")),
            "doesn't know",
        ),
        (
            entry(section::MATERIALS, |entry| {
                (entry.id, entry.flags) = (FourCc(*b"QQQQ"), 0)
            }),
            "no section MATL",
        ),
        (
            entry(unknown, |entry| entry.flags |= section_flag::REQUIRED),
            "doesn't know",
        ),
        (
            entry(section::POSITIONS, |entry| {
                (entry.size, entry.stored_size) = (5, 5)
            }),
            "whole number",
        ),
        (word(place(section::INDICES16), 9), "past its 4 vertices"),
        (word(place(section::PRIMITIVES) + 4, 20), "records of 20 bytes"),
        (
            word(place(section::PRIMITIVES), 1 << 30),
            "can't have 1073741824 records",
        ),
        (word(place(section::STRINGS) + 8, 1), "one after another"),
        (word(node(0) + 4, 3), "isn't before it"),
        (word(node(1) + 8, 5), "lies in the subtree of node 1"),
        (
            word(place(section::WEIGHTS) + 4 * 8, 7),
            "joint its skin doesn't have",
        ),
        (word(slot, 99), "don't hold together"),
    ];
    for (change, reason) in cases {
        let mut file = good.clone();
        change(&mut file);
        let options = ReadOptions::default();
        let fault = Contents::read(&file, &options)
            .err()
            .map(|fault| fault.to_string());
        assert!(
            fault.as_ref().is_some_and(|fault| fault.contains(reason)),
            "{reason}: {fault:?}"
        );
    }
    let mut file = good.clone();
    *file.last_mut().unwrap() ^= 0xFF;
    assert_eq!(Contents::read(&file, &tools()).unwrap_err(), Error::Hash);
}

#[test]
fn tables_which_do_not_hold_together_are_found() {
    fn change(maker: Maker, change: impl Fn(&mut Contents)) -> Contents {
        let mut contents = maker.0;
        change(&mut contents);
        contents
    }
    let clip = || {
        let mut maker = sample();
        maker.swing("swing", 0, 1);
        maker
    };
    let joined = |contents: &mut Contents| contents.primitives.len() - 1;
    let cases = [
        (
            change(merged(), |c| c.bindings.last_mut().unwrap().joint = 2),
            "joint its skin",
        ),
        (
            change(merged(), |c| c.bindings.last_mut().unwrap().role = 3),
            "light slot role",
        ),
        (
            change(merged(), |c| c.primitives.last_mut().unwrap().skin = -1),
            "no skin naming them",
        ),
        (change(merged(), |c| c.bindings.clear()), "no VBND"),
        (
            change(merged(), |c| c.bindings.truncate(c.bindings.len() - 1)),
            "VBND has",
        ),
        (
            change(merged(), |c| c.attributes.push(AttributeRecord::default())),
            "VATT has",
        ),
        (
            change(sample(), |c| {
                c.wide_weights = vec![WideWeightRecord::default(); 7]
            }),
            "both VSKN",
        ),
        (change(sample(), |c| c.weights.clear()), "no weights"),
        (
            change(sample(), |c| c.primitives[1].first_index = 1),
            "past its own",
        ),
        (change(sample(), |c| c.primitives[0].flags |= 0xF), "topology"),
        (change(sample(), |c| c.primitives[0].material = 2), "material 2"),
        (change(sample(), |c| c.primitives[0].node = 5), "node 5"),
        (
            change(sample(), |c| c.primitives[0].vertex_count = 8),
            "vertices out of range",
        ),
        (
            change(sample(), |c| c.nodes[1].flags = node_flag::MATRIX),
            "no matrix",
        ),
        (
            change(sample(), |c| c.nodes[2].component_first = 0),
            "belongs to something else",
        ),
        (
            change(sample(), |c| c.nodes[2].component_count = 99),
            "components out of range",
        ),
        (change(sample(), |c| c.materials[0].replaceable = 1), "material 0"),
        (
            change(sample(), |c| c.skins[0].joint_count = 3),
            "joints out of range",
        ),
        (change(sample(), |c| c.joints[0].node = 7), "node 7"),
        (
            change(sample(), |c| c.group_items[1] = 9),
            "vertex group 0 has vertices",
        ),
        (change(sample(), |c| c.components[0].target = 9), "isn't there"),
        (
            change(sample(), |c| c.components[0].data_offset = 2),
            "data out of range",
        ),
        (change(sample(), |c| c.bounds.truncate(2)), "BNDS"),
        (change(sample(), |c| c.name_index.reverse()), "name index"),
        (
            change(clip(), |c| c.tracks[0].interpolation = 2),
            "cubic rotation",
        ),
        (change(clip(), |c| c.key_times = vec![0.0, 2.0, 1.0]), "from 0 up"),
        (change(clip(), |c| c.tracks[0].node = 5), "node 5"),
        (change(clip(), |c| c.tracks[0].key_count = 4), "out of range"),
        (change(clip(), |c| c.tracks[0].key_count = 0), "no keys"),
        (
            change(clip(), |c| c.clips[0].track_count = 2),
            "tracks out of range",
        ),
        (change(clip(), |c| c.clips[0].duration = f32::NAN), "duration NaN"),
        (change(clip(), |c| c.key_rotations[1].largest = 4), "largest"),
    ];
    for (contents, reason) in cases {
        let faults = contents.faults(16);
        assert!(
            faults.iter().any(|fault| fault.contains(reason)),
            "{reason}: {faults:?}"
        );
        let last = joined(&mut contents.clone());
        assert!(last < 3 && contents.faults(1).len() == 1);
    }
}

#[test]
fn unknown_sections_are_passed_over_unless_asked_for() {
    let mut file = write(&sample().0, PLAIN);
    assert!(
        Contents::read(&file, &ReadOptions::default())
            .unwrap()
            .unknown
            .is_empty()
    );
    assert_eq!(
        Contents::read(&file, &tools()).unwrap().unknown[0].data,
        [1, 2, 3]
    );
    // a later version may put one in the codec
    let at = entry_place(&file, FourCc(*b"ZZZZ"));
    let mut entry = entry_at(&file, at);
    entry.flags |= section_flag::MESHOPT;
    put(&mut file, at, entry);
    rehash(&mut file);
    assert!(Contents::read(&file, &tools()).unwrap().unknown.is_empty());
}

#[test]
fn structure_is_read_without_the_vertices() {
    let structure = ReadOptions {
        streams: false,
        ..ReadOptions::default()
    };
    let contents = merged().0;
    let read = Contents::read(&write(&contents, PLAIN), &structure).unwrap();
    assert!(read.positions.is_empty() && read.indices16.is_empty());
    assert_eq!(read.primitives, contents.primitives);
    // what the primitives claim is still held against the sizes of the streams
    for change in [
        |p: &mut PrimitiveRecord| p.vertex_count += 1,
        |p: &mut PrimitiveRecord| p.first_index += 1,
    ] {
        let mut contents = merged().0;
        change(contents.primitives.last_mut().unwrap());
        let fault = Contents::read(&write(&contents, PLAIN), &structure).unwrap_err();
        assert!(fault.to_string().contains("out of range"), "{fault}");
    }
    // those which are in the store count as if they were in the file
    let mut contents = grid().0;
    refer(&mut contents, &[2]);
    assert!(Contents::read(&write(&contents, PLAIN), &structure).is_ok());
}

#[test]
fn geometry_in_the_store_is_put_in_its_place() {
    let whole = grid().0;
    for primitives in [vec![0], vec![1], vec![2], vec![2, 0], vec![0, 1, 2]] {
        let mut contents = whole.clone();
        let store = write_store(&refer(&mut contents, &primitives));
        let mut files = MemoryFiles::default();
        files.insert("family/geometry.ng3p", &store);
        files.insert("family/one.ng3d", write(&contents, PLAIN));
        let store = Store::open(rsz_text::FileBytes::new(store)).unwrap();
        assert_eq!(store.ids().len(), primitives.len());
        let options = ReadOptions {
            blocks: Some(&store),
            ..tools()
        };
        let read = Contents::read(&write(&contents, PLAIN), &options).unwrap();
        assert_eq!(
            (&read.positions, &read.indices16),
            (&whole.positions, &whole.indices16)
        );
        assert_eq!(
            (&read.attributes, &read.weights),
            (&whole.attributes, &whole.weights)
        );
        let options = LoadOptions::scenery();
        let one = Rigged::load(&files, "family/one", &options, &Diagnostics::default()).unwrap();
        assert_eq!(one.model, rigged(&whole).model);
    }
}

#[test]
fn stores_which_do_not_fit_are_refused() {
    let mut contents = grid().0;
    let blocks = refer(&mut contents, &[2, 0]);
    let file = write(&contents, PLAIN);
    let read = |store: Option<Vec<u8>>| {
        let store = store.map(|store| Store::open(rsz_text::FileBytes::new(store)).unwrap());
        let options = ReadOptions {
            verify_hash: true,
            blocks: store.as_ref().map(|store| store as &dyn BlockSource),
            ..ReadOptions::default()
        };
        Contents::read(&file, &options).map(drop).unwrap_err().to_string()
    };
    assert!(read(None).contains("there is none"));
    assert!(read(Some(write_store(&blocks[..1]))).contains("primitive 0 isn't in it"));
    // the same names with other blocks
    struct Changed(Vec<(BlockId, Vec<u8>)>);
    impl BlockSource for Changed {
        fn block(&self, id: BlockId) -> Option<Vec<u8>> {
            self.0
                .iter()
                .find(|(name, _)| *name == id)
                .map(|(_, block)| block.clone())
        }
    }
    type Change = fn(&mut Vec<u8>);
    let cases: [(Change, bool, &str); 5] = [
        (|block| block[16] ^= 1, true, "isn't the one"),
        (|block| block[4] ^= 1, false, "other counts"),
        (|block| block.truncate(100), false, "cut short"),
        (|block| block[0] &= !4, false, "lacks a stream"),
        (|block| block.clear(), false, "isn't the one"),
    ];
    for (change, verify_hash, reason) in cases {
        let changed = blocks.iter().map(|block| {
            let mut changed = block.clone();
            change(&mut changed);
            (block_id(block), changed)
        });
        let changed = Changed(changed.collect());
        let options = ReadOptions {
            verify_hash,
            blocks: Some(&changed),
            ..ReadOptions::default()
        };
        let fault = Contents::read(&file, &options).map(drop).unwrap_err().to_string();
        assert!(fault.contains(reason), "{reason}: {fault}");
    }
    // two primitives can't have the same vertices in the store
    contents.primitives[0].base_vertex = 3;
    assert!(
        contents
            .faults(9)
            .iter()
            .any(|fault| fault.contains("shares its vertices"))
    );
    let mut store = write_store(&blocks);
    assert!(Store::open(rsz_text::FileBytes::new(store[..30].to_vec())).is_err());
    store[8] = 200;
    assert!(Store::open(rsz_text::FileBytes::new(store.clone())).is_err());
    store[4] = 2;
    assert!(Store::open(rsz_text::FileBytes::new(store)).is_err());
}

#[test]
fn sample_makes_a_model() {
    let mut maker = sample();
    maker.0.nodes[1].range_max_squared = 400.0;
    let Rigged {
        model, components, ..
    } = rigged(&maker.0);
    let names: Vec<_> = model.iter().map(|(_, submodel)| submodel.name.as_str()).collect();
    assert_eq!(names, ["root", "Body", "hose", "hose_j0", "hose_j1"]);
    let body = model.find("body").unwrap();
    let submodel = &model[body];
    // the mesh wins over the light, as in the original
    let geometry = submodel.geometry().unwrap();
    assert_eq!(
        (geometry.vertices().len(), geometry.indices()),
        (4, &[0, 1, 2, 0, 2, 3][..])
    );
    assert!(geometry.vertices()[0].normal.abs_diff_eq(Vec3::Z, 1e-4));
    assert_eq!(geometry.vertices()[2].uv.to_array(), [1.0, 1.0]);
    assert_eq!(submodel.surface, Surface::Material("wagon/body.mat".into()));
    assert_eq!(submodel.passes, Passes::Opaque);
    assert_eq!(
        submodel.transform,
        Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
    );
    assert_eq!(submodel.max_distance_squared, 400.0);
    assert_eq!(
        model[model.find("root").unwrap()].max_distance_squared,
        15_000.0 * 15_000.0
    );
    assert_eq!(
        model[model.find("hose").unwrap()].kind,
        Kind::Group,
        "lines aren't drawn"
    );

    assert_eq!(components.len(), 5);
    let Component::Socket(socket) = &components[0].component else {
        panic!()
    };
    assert_eq!(
        (socket.role.as_str(), socket.end, socket.index),
        ("hook", Some(End::Front), 2)
    );
    assert_eq!(
        (components[0].target, socket.position),
        (Target::Submodel(body), Vec3::Z)
    );
    let Component::Chain(chain) = &components[2].component else {
        panic!()
    };
    assert_eq!(
        (chain.kind, chain.bones.len(), &chain.lengths[..]),
        (ChainKind::BrakeHose, 2, &[0.5][..])
    );
    assert_eq!(
        (chain.ends[0].map(ComponentId::index), chain.ends[1]),
        (Some(0), None)
    );
    let Component::LightSlot(slot) = &components[3].component else {
        panic!()
    };
    assert_eq!(
        (slot.slot, slot.colour, &slot.lit[..], slot.lights[0].index()),
        (3, None, &[body][..], 1)
    );
    let Component::Properties(properties) = &components[4].component else {
        panic!()
    };
    assert_eq!(
        (properties[0].key.as_str(), &properties[0].value),
        ("rigid", &Value::Bool(true))
    );
}

#[test]
fn joined_parts_follow_their_bones_and_lamps() {
    let Rigged {
        rig,
        light_vertices,
        model,
        ..
    } = rigged(&merged().0);
    let root = model.find("root").unwrap();
    let (_, skin) = rig.skins.iter().find(|(id, _)| *id == root).unwrap();
    assert_eq!(skin.skeleton, 1);
    assert_eq!(
        (skin.weights[0], skin.weights[7]),
        (VertexWeights::whole(0), VertexWeights::whole(1))
    );
    let (id, vertices) = &light_vertices[0];
    assert_eq!(
        (*id, vertices[3], vertices[4]),
        (root, LightVertex::Always, LightVertex::Lit(3))
    );
}

/// What an `.e3d` keeps in a submodel comes back from the components.
#[test]
fn lights_stars_texts_and_clocks_are_kept_in_components() {
    let mut maker = Maker::default();
    maker.node("top", -1);
    let lamp = maker.node("Light_On01", 0);
    let stars = maker.node("stars", 0);
    let text = maker.node("text", 0);
    let clock = maker.node("hand", 0);
    maker.0.materials = vec![MaterialRecord {
        self_illumination: 0.75,
        emission: [0.0, 0.0, 0.0, 0.5],
        specular: [2.0, 0.5, 0.0, 1.0],
        ..MaterialRecord::default()
    }];
    maker.component(component::LIGHT, target::NODE, lamp, &light(0x12));
    maker.component(
        component::STARS,
        target::NODE,
        stars,
        &payload().put([2_u32, 0xFF, 0xFF00]),
    );
    maker.component(component::TEXT, target::NODE, text, &payload());
    maker.component(component::ANIMATION, target::NODE, clock, &payload().put(9_u32));
    maker.component(component::MATERIAL, target::NODE, clock, &payload().put(0_u32));
    for x in [1.0, 2.0] {
        maker.vertex([x, 0.0, 0.0], Vec3::Z, [0.0; 2]);
    }
    maker.mesh(
        stars,
        PrimitiveRecord {
            vertex_count: 2,
            index_count: 2,
            flags: topology::POINTS,
            ..PrimitiveRecord::default()
        },
    );
    let Rigged { model, .. } = rigged(&maker.0);
    let get = |name| &model[model.find(name).unwrap()];
    let lamp = get("light_on01");
    let Kind::Light(light) = &lamp.kind else { panic!() };
    assert_eq!(
        (light.power, light.near_fade, light.casts_shadows),
        (2.0, Some((40.0, 80.0)), false)
    );
    assert_eq!(
        (lamp.diffuse, lamp.self_illumination),
        (Vec3::new(1.0, 0.5, 0.25), 2.0)
    );
    assert!(!lamp.visible, "the lit part of a lamp starts hidden");
    let Kind::Stars(stars) = &get("stars").kind else {
        panic!()
    };
    assert_eq!((stars[0].colour, stars[1].colour), (Vec3::X, Vec3::Y));
    assert_eq!((stars[1].position, stars.len()), (Vec3::new(2.0, 0.0, 0.0), 2));
    assert_eq!(get("text").kind, Kind::Text);
    let clock = get("hand");
    assert_eq!(clock.animation, Animation::Minutes);
    assert_eq!((clock.self_illumination, clock.light_level), (0.75, 0.5));
    assert_eq!(clock.specular, Vec3::new(1.0, 0.5, 0.0));
}

#[test]
fn converted_model_is_read_as_the_e3d_it_was_made_of() {
    // the pass and the transform go by the flags of the submodel
    let mut maker = sample();
    for (flags, passes, moved) in [
        (0x8020, Passes::Translucent, true),
        (0x20, Passes::Translucent, false),
        (0x4000, Passes::Opaque, true),
        (0x8030, Passes::Both, true),
    ] {
        maker.0.nodes[1].legacy_flags = flags;
        let model = rigged(&maker.0).model;
        let body = &model[model.find("body").unwrap()];
        assert_eq!(
            (body.passes, body.transform != Mat4::IDENTITY),
            (passes, moved),
            "{flags:x}"
        );
        assert_eq!(body.animated, flags & 0x4000 != 0);
    }
    // a hidden node is hidden only in a model made anew
    maker.0.nodes[1].flags = node_flag::HIDDEN;
    let shown = |contents: &Contents| {
        let model = rigged(contents).model;
        model[model.find("body").unwrap()].visible
    };
    assert!(shown(&maker.0));
    maker.0.nodes[1].legacy_flags = 0;
    assert!(!shown(&maker.0));
}

#[test]
fn further_primitives_hang_on_their_node() {
    let mut maker = sample();
    let again = maker.0.primitives[0];
    let first = maker.0.primitives.len() as u32;
    let coarse = PrimitiveRecord {
        flags: again.flags | 1 << primitive_flag::LEVEL_SHIFT,
        ..again
    };
    let strip = PrimitiveRecord {
        flags: topology::TRIANGLE_STRIP | primitive_flag::TRANSLUCENT,
        first_index: 1,
        index_count: 3,
        material: 1,
        ..again
    };
    maker.0.primitives.extend([again, coarse, strip]);
    (
        maker.0.meshes[0].primitive_first,
        maker.0.meshes[0].primitive_count,
    ) = (first, 3);
    let model = rigged(&maker.0).model;
    let body = model.find("body").unwrap();
    let [child] = model[body].children() else {
        panic!("{:?}", model[body].children())
    };
    let strip = &model[*child];
    assert_eq!(
        strip.geometry().unwrap().indices(),
        [1, 2, 3],
        "the vertices from the first on"
    );
    assert_eq!(
        (strip.passes, &strip.surface.to_string()[..]),
        (Passes::Translucent, "-1")
    );
    assert_eq!(model.len(), 6);
}

#[test]
fn matrix_of_a_node_is_used_whole() {
    let mut maker = tube();
    let mut skewed = Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0));
    skewed.y_axis.x = 0.5;
    maker.0.nodes[TUBE_TIP as usize].flags |= node_flag::MATRIX;
    maker.0.matrices.push(MatrixRecord {
        node: TUBE_TIP,
        reserved: [0; 3],
        matrix: skewed.to_cols_array(),
    });
    let model = rigged(&maker.0).model;
    assert_eq!(model[model.find("tube_tip").unwrap()].transform, skewed);
}

#[test]
fn frames_and_turns_survive_their_packing() {
    let mut random = rsz_core::Rng::named(3, "frames");
    for attempt in 0..2000 {
        let mut vector = || Vec3::from_array(std::array::from_fn(|_| random.range(-1.0, 1.0) as f32));
        let (normal, tangent, axis) = (vector(), vector(), vector());
        if normal.length() < 0.1 || normal.cross(tangent).length() < 0.1 || axis.length() < 0.1 {
            continue;
        }
        let normal = normal.normalize();
        let tangent = tangent.reject_from(normal).normalize();
        let sign = if attempt % 2 == 0 { 1.0 } else { -1.0 };
        let frame = pack_frame(normal, tangent, sign);
        let (n, t) = AttributeRecord { frame, uv: [0.0; 2] }.unpack();
        assert!(n.dot(normal) > 0.99999 && t.truncate().dot(tangent) > 0.99999 && t.w == sign);
        let turn = Quat::from_axis_angle(axis.normalize(), attempt as f32 * 0.01);
        assert!(pack_turn(turn).unpack().dot(turn).abs() > 1.0 - 1e-6);
    }
    // near half a turn the sign is all that is left of w
    for sign in [1.0, -1.0] {
        let frame = pack_frame(Vec3::NEG_Z, Vec3::NEG_X, sign);
        let (normal, tangent) = AttributeRecord { frame, uv: [0.0; 2] }.unpack();
        assert!(normal.dot(Vec3::NEG_Z) > 0.9999 && tangent.w == sign);
    }
}

#[test]
fn newer_format_comes_first_and_a_broken_one_gives_way() {
    let mut older = Model::default();
    older.add(None, rsz_model::Submodel::new("older", Kind::Group));
    let older = e3d::write(&older, e3d::Precision::Full).unwrap();
    let newer = write(&sample().0, PLAIN);
    let mut files = MemoryFiles::default();
    files.insert("both.e3d", &older);
    files.insert("both.ng3d", &newer);
    files.insert("broken.e3d", &older);
    files.insert("broken.ng3d", &newer[..100]);
    files.insert("alone.ng3d", &newer[..100]);
    files.insert("older.e3d", &older);
    let load = |path| {
        let diagnostics = Diagnostics::default();
        let model = Rigged::load(&files, path, &LoadOptions::scenery(), &diagnostics);
        let name = model.map(|rigged| rigged.model.iter().next().unwrap().1.name.clone());
        (name.map_err(|fault| fault.to_string()), diagnostics.has_errors())
    };
    assert_eq!(load("both"), (Ok("root".into()), false));
    assert_eq!(load("broken"), (Ok("older".into()), true));
    assert_eq!(load("older"), (Ok("older".into()), false));
    assert!(
        load("alone")
            .0
            .unwrap_err()
            .starts_with("alone.ng3d: the file is cut short")
    );
    assert!(load("nothing").0.unwrap_err().starts_with("there is neither"));
}

#[test]
fn small_file_can_not_make_a_huge_model() {
    // ten thousand nodes with the same grid would be 40 million vertices
    let mut contents = grid().0;
    let template = NodeRecord {
        parent: 0,
        mesh: 2,
        ..contents.nodes[4]
    };
    for at in contents.nodes.len() as u32..10_000 {
        contents.nodes.push(NodeRecord {
            subtree_end: at + 1,
            ..template
        });
    }
    contents.nodes[0].subtree_end = 10_000;
    contents.bounds.clear();
    let file = write(&contents, PLAIN);
    let fault = read(&file, "", &LoadOptions::scenery(), None, &Diagnostics::default()).unwrap_err();
    assert!(
        matches!(fault, Error::TooMuch { what: "vertices", .. }),
        "{fault}"
    );
    // nor can many primitives take for ever with the same indices
    let mut contents = grid().0;
    let grid = contents.primitives[2];
    contents.primitives.resize(20_000, grid);
    let fault = Contents::read(&write(&contents, PLAIN), &ReadOptions::default()).unwrap_err();
    assert!(fault.to_string().contains("too many"), "{fault}");
}

#[test]
fn frame_which_claims_too_much_is_refused_at_once() {
    // a frame of a few bytes which says that there are 800 megabytes in it
    let mut file = write(&sample().0, PLAIN);
    let at = entry_place(&file, section::POSITIONS);
    let mut entry = entry_at(&file, at);
    let mut frame = zstd(&[0; 100]);
    frame[6..14].copy_from_slice(&(12_u64 << 26).to_le_bytes());
    entry.offset = file.len() as u64;
    (entry.stored_size, entry.size, entry.flags) = (frame.len() as u64, 12 << 26, 3);
    file.extend(frame);
    put(&mut file, at, entry);
    let length = file.len() as u64;
    put(&mut file, 24, length);
    let fault = Contents::read(&file, &ReadOptions::default()).unwrap_err();
    assert!(fault.to_string().contains("doesn't unpack"), "{fault}");
}
