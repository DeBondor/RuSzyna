// SPDX-License-Identifier: MPL-2.0
//! Whatever is in a file, reading it ends, and what comes of it holds together.

use proptest::prelude::*;
use rsz_model::rig::{Animator, Pose};

use super::*;

/// Uses all of a model, so that anything which doesn't hold together shows.
fn use_all(rigged: &Rigged) {
    let Rigged {
        model,
        rig,
        components,
        ..
    } = rigged;
    let mut animator = Animator::default();
    animator.begin(rig, 0.0);
    for clip in &rig.clips {
        animator.play(rig, &clip.name, 0.0, Play::default());
    }
    animator.events(rig, 0.0, 100.0);
    let mut pose = Pose::new(model);
    animator.apply(rig, 0.7, &mut pose);
    let transforms = model.pose(&Default::default(), |id| pose.motion(id));
    assert_eq!((transforms.len(), rig.rest().len()), (model.len(), model.len()));
    for (id, skin) in &rig.skins {
        let palette = rig.skeletons[skin.skeleton].palette(*id, &transforms);
        let vertices = model[*id].geometry().unwrap().vertices();
        assert_eq!(vertices.len(), skin.weights.len());
        assert!(
            skin.weights
                .iter()
                .all(|vertex| vertex.bones.iter().all(|bone| (*bone as usize) < palette.len()))
        );
        skin_vertices(vertices, &skin.weights, &palette);
    }
    for (_, submodel) in model.iter() {
        if let Some(geometry) = submodel.geometry() {
            assert!(
                geometry
                    .vertices()
                    .iter()
                    .all(|vertex| vertex.position.is_finite() && vertex.normal.is_finite())
            );
            geometry.triangles().for_each(drop);
        }
    }
    for attached in components {
        if let Component::Variants(variants) = &attached.component {
            variants.states().for_each(drop);
        }
    }
}

fn read_any(file: &[u8], store: &Store) {
    let options = ReadOptions {
        blocks: Some(store),
        ..ReadOptions::default()
    };
    if let Ok(contents) = Contents::read(file, &options) {
        assert_eq!(contents.faults(3), [""; 0]);
    }
    let structure = ReadOptions {
        streams: false,
        ..options
    };
    let _ = Contents::read(file, &structure);
    let diagnostics = Diagnostics::default();
    if let Ok(rigged) = read(
        file,
        "garbage",
        &LoadOptions::scenery(),
        Some(store),
        &diagnostics,
    ) {
        use_all(&rigged);
    }
}

/// One with all the kinds of components, and one with everything else, with its geometry in a store.
fn examples() -> &'static [(Vec<u8>, Store)] {
    static EXAMPLES: std::sync::LazyLock<Vec<(Vec<u8>, Store)>> = std::sync::LazyLock::new(|| {
        let mut examples = Vec::new();
        for contents in [sample().0, merged().0, tube_with_all().0] {
            for packing in all_packings() {
                let mut contents = contents.clone();
                let blocks = if packing.zstd {
                    refer(&mut contents, &[0])
                } else {
                    Vec::new()
                };
                let store = Store::open(rsz_text::FileBytes::new(write_store(&blocks))).unwrap();
                let file = write(&contents, packing);
                let options = LoadOptions::scenery();
                read(&file, "", &options, Some(&store), &Diagnostics::default()).unwrap();
                examples.push((file, store));
            }
        }
        examples
    });
    &EXAMPLES
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 3000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn damaged_files_are_read_or_refused(
        example in any::<prop::sample::Index>(),
        bytes in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4),
        words in prop::collection::vec((any::<prop::sample::Index>(), prop_oneof![-3_i32..300, any::<i32>()]), 0..4),
        cut in prop::option::weighted(0.05, any::<prop::sample::Index>()),
    ) {
        let (file, store) = example.get(examples());
        let mut file = file.clone();
        for (at, byte) in bytes {
            let at = at.index(file.len());
            file[at] = byte;
        }
        let fields = file.len() / 4;
        for (at, word) in words {
            put(&mut file, at.index(fields) * 4, word);
        }
        if let Some(cut) = cut {
            file.truncate(cut.index(file.len()));
        }
        read_any(&file, store);
    }

    #[test]
    fn any_bytes_are_read_or_refused(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let store = &examples()[0].1;
        read_any(&bytes, store);
        let mut file = b"EU7M\x01\0\0\0".to_vec();
        file.extend(&bytes);
        read_any(&file, store);
        if let Ok(store) = Store::open(rsz_text::FileBytes::new([b"EU7P\x01\0\0\0", &bytes[..]].concat())) {
            for id in store.ids().collect::<Vec<_>>() {
                store.block(id);
            }
        }
    }

    #[test]
    fn vertices_come_back_from_the_codec(
        seed in any::<u64>(),
        count in 0_usize..700,
        noise in 0_u8..9,
        version in 0_u8..2,
        damage in prop::option::of((any::<prop::sample::Index>(), any::<u8>())),
    ) {
        // some of the bytes hardly change from one vertex to the next, others are anything
        let mut random = rsz_core::Rng::named(seed, "vertices");
        let mut contents = sample().0;
        contents.user_data = Vec::new();
        contents.vertex_groups.clear();
        contents.components.clear();
        contents.nodes.iter_mut().for_each(|node| (node.component_first, node.component_count) = (0, 0));
        for at in contents.positions.len()..contents.positions.len() + count {
            let bits: [u32; 3] = std::array::from_fn(|i| {
                (random.next_u64() as u32 & (0xFF >> noise) << (i * 7)).wrapping_add(at as u32)
            });
            contents.positions.push(bits.map(f32::from_bits));
            contents.attributes.push(AttributeRecord::default());
            contents.weights.push(WeightRecord::default());
        }
        let mut file = write(&contents, Packing { zstd: false, meshopt: true, version });
        let read = Contents::read(&file, &ReadOptions::default()).unwrap();
        prop_assert_eq!(bytemuck::cast_slice::<_, u8>(&read.positions), bytemuck::cast_slice::<_, u8>(&contents.positions));
        if let Some((at, byte)) = damage {
            let entry = entry_at(&file, entry_place(&file, section::POSITIONS));
            let at = at.index(entry.stored_size as usize) + entry.offset as usize;
            file[at] = byte;
            let _ = Contents::read(&file, &ReadOptions::default());
        }
    }
}
