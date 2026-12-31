// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_trees.cpp, tests/unit/test_trees_characterisation.cpp
//! The text model, the textures, and trees in more detail.

use rsz_core::glam::{Vec2, Vec3, Vec4};
use rsz_trees::*;

fn species_named(id: &str) -> Species {
    builtin_species_by_id(id).unwrap_or_else(|| panic!("missing builtin species {id}"))
}

fn tree_of(species: &Species, seed: u32, share: f32) -> Instance {
    Instance {
        seed,
        height: species.height_min + (species.height_max - species.height_min) * share,
        ..Instance::default()
    }
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn text_model_has_every_lod_and_drops_winter_leaves() {
    let oak = species_named("dab_szypulkowy");
    let birch = species_named("brzoza_brodawkowata");
    let write = |species: &Species, time: Season| -> String {
        let tree = tree_of(species, 1, 0.0);
        let skeleton = grow(species, &tree);
        let levels = vec![
            build_mesh(&skeleton, species, &tree, 0, 1.0, false, false),
            build_mesh(&skeleton, species, &tree, 1, 1.0, false, false),
        ];
        let mut out = String::new();
        let settings = ExportSettings {
            time,
            ..ExportSettings::default()
        };
        write_t3d(&mut out, &levels, species, &settings);
        out
    };
    let summer = write(&birch, Season::Summer);
    assert!(summer.contains("Name: lod0_bark"));
    assert!(summer.contains("Name: lod1_bark"));
    assert!(summer.contains("Name: lod0_leaves0"));
    assert!(summer.contains("MinDistance: 150"));
    let winter = write(&birch, Season::Winter);
    assert!(!winter.contains("leaves"));
    assert!(write(&oak, Season::Winter).contains("lod0_leaves0"));
}

fn submodel_triangles(text: &str) -> Vec<(String, usize)> {
    let mut submodels = Vec::new();
    let mut name = String::new();
    for line in text.lines() {
        if let Some(n) = line.strip_prefix("Name: ") {
            name = n.to_owned();
        } else if let Some(c) = line.strip_prefix("NumIndices: ") {
            submodels.push((name.clone(), c.parse::<usize>().unwrap() / 3));
        }
    }
    submodels
}

#[test]
fn leaves_written_once_petals_keep_backs() {
    let plum = species_named("mirabelka");
    let tree = tree_of(&plum, 5, 0.5);
    let skeleton = grow(&plum, &tree);
    let share = PoolSettings::default().share;
    let mesh = build_mesh(&skeleton, &plum, &tree, 0, share, false, false);
    let leaves = mesh.find(PartKind::Leaves).expect("leaves");
    let flowers = mesh.find(PartKind::Flowers).expect("flowers");
    assert!(flowers.two_sided && !flowers.lit_as_crown);

    let mut summer = String::new();
    write_t3d(
        &mut summer,
        std::slice::from_ref(&mesh),
        &plum,
        &ExportSettings {
            time: Season::Summer,
            ..ExportSettings::default()
        },
    );
    let mut leaf_tris = 0;
    let mut written = 0;
    for (name, tris) in submodel_triangles(&summer) {
        written += tris;
        if seen_from_both_sides(&name) {
            leaf_tris += tris;
        }
    }
    assert_eq!(leaf_tris, leaves.indices.len() / 3);
    assert!((written as f64) < 0.7 * (written + leaf_tris) as f64);

    let mut spring = String::new();
    write_t3d(
        &mut spring,
        std::slice::from_ref(&mesh),
        &plum,
        &ExportSettings {
            time: Season::Spring,
            ..ExportSettings::default()
        },
    );
    let submodels = submodel_triangles(&spring);
    let flower_tris = submodels
        .iter()
        .find(|(n, _)| n == "lod0_flowers")
        .expect("lod0_flowers")
        .1;
    assert_eq!(flower_tris, 2 * (flowers.indices.len() / 3));
}

#[test]
fn textures_tile_carry_colours_and_write_tga() {
    let birch = species_named("brzoza_brodawkowata");
    let oak = species_named("dab_szypulkowy");
    assert_eq!(look_of_bark(&birch), BarkLook::Birch);
    assert_eq!(look_of_bark(&oak), BarkLook::Furrowed);

    let bark = bark_image(&oak, oak.bark, false, 64);
    assert_eq!(bark.rgb.len(), 64 * 64 * 3);
    let at = |x: usize, y: usize, c: usize| i32::from(bark.rgb[(y * 64 + x) * 3 + c]);
    let mut edges = 0;
    for y in 0..64 {
        edges = edges.max((at(0, y, 1) - at(63, y, 1)).abs());
    }
    for x in 0..64 {
        edges = edges.max((at(x, 0, 1) - at(x, 63, 1)).abs());
    }
    assert!(edges < 40, "edges={edges}");

    let green: f64 = bark
        .rgb
        .iter()
        .skip(1)
        .step_by(3)
        .map(|&b| f64::from(b))
        .sum::<f64>()
        / (64.0 * 64.0);
    assert!(
        (green - f64::from(oak.bark.y)).abs() <= 0.35 * f64::from(oak.bark.y),
        "green={green} vs {}",
        oak.bark.y
    );

    let leaf = leaf_image(&oak, oak.leaf_summer, 32);
    assert_eq!(leaf.rgb.len(), 32 * 32 * 3);
    let atlas = leaf_atlas(&oak, oak.leaf_spring, oak.leaf_autumn, 32);
    assert_eq!(atlas.width, 64);
    assert_eq!(atlas.rgb.len(), 64 * 64 * 3);
    assert_eq!(texture_name(&oak, "bark"), "dab_szypulkowy_bark");

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("bark.tga");
    write_tga(&bark, &path).expect("write_tga");
    assert_eq!(std::fs::metadata(&path).expect("meta").len(), 18 + 64 * 64 * 3);
}

#[test]
fn detailed_mode_shaped_leaves_seasons_bark_normals_and_branch_sway() {
    assert_eq!(
        made_folder(Season::Autumn, 0.4, true),
        format!("treegenx/autumn_40_g{}d/", rsz_trees::GENERATOR_VERSION)
    );
    for id in [
        "dab_szypulkowy",
        "klon_zwyczajny",
        "lipa_drobnolistna",
        "wierzba_placzaca",
        "sosna_zwyczajna",
    ] {
        let species = species_named(id);
        let tree = tree_of(&species, 11, 1.0);
        let skeleton = grow(&species, &tree);
        let plain = build_mesh(&skeleton, &species, &tree, 0, 1.0, false, false);
        let detailed = build_mesh(&skeleton, &species, &tree, 0, 1.0, false, true);
        let tris = |m: &TreeMesh, k: PartKind| m.find(k).map_or(0, |p| p.indices.len() / 3);
        assert_eq!(tris(&plain, PartKind::ShapedLeaves), 0);
        assert_eq!(
            detailed.find(PartKind::Leaves).unwrap().indices,
            plain.find(PartKind::Leaves).unwrap().indices
        );
        let outlined = tris(&detailed, PartKind::ShapedLeaves);
        if species.leaves.is_needles() {
            assert_eq!(outlined, 0);
        } else {
            let plain_leaves = tris(&plain, PartKind::Leaves);
            assert!(outlined > plain_leaves * 3 / 2 && outlined <= plain_leaves * 3);
            assert!(
                detailed
                    .find(PartKind::Leaves)
                    .unwrap()
                    .vertices
                    .iter()
                    .all(|v| v.phase >= LEAF_MARK)
            );
        }
        assert_eq!(
            tris(
                &build_mesh(&skeleton, &species, &tree, 1, 1.0, false, true),
                PartKind::ShapedLeaves
            ),
            0
        );
    }

    // Detailed seasons
    let look = |id: &str, t: Season, d: bool| look_of(&species_named(id), t, d);
    assert!(
        look("wierzba_placzaca", Season::Spring, true).leaves
            > 2.0 * look("dab_szypulkowy", Season::Spring, true).leaves
    );
    assert!(
        look("dab_szypulkowy", Season::Autumn, true).leaves
            > look("brzoza_brodawkowata", Season::Autumn, true).leaves + 0.3
    );
    assert_ne!(
        look("klon_zwyczajny", Season::Autumn, true).last,
        look("dab_szypulkowy", Season::Autumn, true).last
    );
    assert!(
        look("wierzba_placzaca", Season::Summer, true).first.y
            > look("wierzba_placzaca", Season::Summer, false).first.y
    );
    assert!(
        look("olsza_czarna", Season::Summer, true).first.y
            < look("olsza_czarna", Season::Summer, false).first.y
    );
    assert_eq!(
        look("wierzba_placzaca", Season::Spring, false).leaves,
        look("dab_szypulkowy", Season::Spring, false).leaves
    );
    assert!(seen_from_both_sides("lod0_leaves1_near"));
    assert_eq!(SHAPED_LEAVES_END, 50.0);

    // Bark normals
    let decode = |img: &rsz_trees::Image, x: usize, y: usize| -> Vec3 {
        let i = (y * img.width as usize + x) * 3;
        Vec3::new(
            f32::from(img.rgb[i]),
            f32::from(img.rgb[i + 1]),
            f32::from(img.rgb[i + 2]),
        ) / 127.5
            - Vec3::ONE
    };
    let oak_n = bark_normals(&species_named("dab_szypulkowy"), 64);
    let beech_n = bark_normals(&species_named("buk_zwyczajny"), 64);
    for y in 0..64 {
        for x in 0..64 {
            let n = decode(&oak_n, x, y);
            assert!(n.z > 0.0 && approx(n.length(), 1.0, 0.02));
        }
    }
    let tilt = |img: &rsz_trees::Image| -> f32 {
        (0..64)
            .step_by(3)
            .flat_map(|y| (0..64).step_by(3).map(move |x| 1.0 - decode(img, x, y).z))
            .sum()
    };
    assert!(tilt(&oak_n) > tilt(&beech_n) * 1.5);

    // Branch sway
    assert_eq!(branch_sway(0.0, 5), 0.0);
    assert_eq!(branch_of(2.0), Vec2::ZERO);
    for bone in [1, 7, 23, 47] {
        let w = 2.0 + branch_sway(0.137, bone);
        assert!(approx(branch_of(w).x, 0.14, 1e-5));
        assert!(approx(branch_of(2.0 + branch_sway(5.0, bone)).x, 0.5, 1e-5));
    }
    let oak = species_named("dab_szypulkowy");
    let tree = tree_of(&oak, 3, 1.0);
    let skeleton = grow(&oak, &tree);
    let detailed = build_mesh(&skeleton, &oak, &tree, 1, 1.0, false, true);
    assert!(
        detailed
            .parts
            .iter()
            .flat_map(|p| &p.vertices)
            .any(|v| v.swing > 0.0)
    );
    assert!(
        skeleton
            .bones
            .iter()
            .any(|b: &Bone| b.branch && b.parent >= 0 && skeleton.bones[b.parent as usize].branch)
    );
    assert!(
        sway_reach(Vec4::new(0.1, 0.0, 0.0, 2.0 + branch_sway(0.2, 3)))
            > sway_reach(Vec4::new(0.1, 0.0, 0.0, 2.0)) + 0.3
    );
}

#[test]
fn characterisation_write_t3d() {
    let vertex_at = |x: f32, y: f32, z: f32, flex: f32, rank: f32, shade: f32| Vertex {
        position: Vec3::new(x, y, z),
        normal: Vec3::Z,
        uv: Vec2::new(x * 0.5, y * 0.25),
        tangent: Vec4::new(1.0, 0.0, 0.0, -1.0),
        bone: y as u8,
        phase: rank * 0.5,
        flex,
        rank,
        shade,
        swing: 0.0,
    };
    let part_of = |kind: PartKind, h: f32, two_sided: bool, lit_as_crown: bool| MeshPart {
        kind,
        two_sided,
        lit_as_crown,
        vertices: vec![
            vertex_at(0.0, h, 0.0, 0.0, 0.1, 0.05),
            vertex_at(1.0, h, 0.0, 0.0, 0.3, 0.4),
            vertex_at(1.0, h + 1.5, 0.25, 0.5, 0.55, 0.6),
            vertex_at(0.0, h + 2.0, 0.5, 1.0, 0.7, 0.9),
            vertex_at(0.5, h + 3.0, -0.5, 0.25, 0.95, 1.0),
        ],
        indices: vec![0, 1, 2, 0, 2, 3, 2, 3, 4],
    };
    let levels = vec![
        TreeMesh {
            level: 0,
            parts: vec![
                part_of(PartKind::Bark, 0.0, false, false),
                part_of(PartKind::Leaves, 4.0, true, true),
                part_of(PartKind::Flowers, 6.0, true, false),
                part_of(PartKind::Fruits, 5.0, false, false),
            ],
        },
        TreeMesh {
            level: 1,
            parts: vec![
                part_of(PartKind::Bark, 0.0, false, false),
                part_of(PartKind::Leaves, 4.5, true, false),
                part_of(PartKind::Twigs, 3.0, false, false),
            ],
        },
        TreeMesh {
            level: 2,
            parts: vec![
                part_of(PartKind::Twigs, 2.0, false, false),
                part_of(PartKind::Fruits, 7.0, false, false),
            ],
        },
        TreeMesh {
            level: -1,
            parts: vec![part_of(PartKind::Leaves, 1.0, false, false)],
        },
    ];
    let plum = species_named("mirabelka");
    let mut evergreen = plum.clone();
    evergreen.evergreen = true;
    evergreen.id = "evergreen".into();
    let mut oak = plum.clone();
    oak.keeps_dry_leaves = true;
    oak.flower_size = 0.0;
    oak.fruit_day = 100.0;
    oak.id = "oak".into();

    let mut text = String::new();
    for species in [&plum, &evergreen, &oak] {
        for time in [Season::Spring, Season::Summer, Season::Autumn, Season::Winter] {
            for textured in [false, true] {
                let mut settings = ExportSettings {
                    time,
                    textured,
                    ..ExportSettings::default()
                };
                if textured {
                    settings.distances = vec![100.0];
                }
                write_t3d(&mut text, &levels, species, &settings);
            }
        }
    }
    write_t3d(&mut text, &[], &plum, &ExportSettings::default());
    assert_eq!(text.len(), 152_688);
    assert_eq!(hash_text(&text), 11_026_629_924_329_257_956_u64);
}
