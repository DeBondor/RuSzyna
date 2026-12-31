// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_trees.cpp, tests/unit/test_trees_characterisation.cpp
//! The growth of the skeleton and the geometry.

use std::fmt::Write as _;

use rsz_core::glam::Vec3;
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

fn fingerprint(skeleton: &Skeleton) -> u64 {
    let mut hash = hash_text("skeleton");
    let mut fold = |value: i64| {
        hash ^= value as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    fold(skeleton.nodes.len() as i64);
    for point in &skeleton.nodes {
        fold(i64::from(point.parent));
        fold((point.position.x * 100.0).round() as i64);
        fold((point.position.y * 100.0).round() as i64);
        fold((point.position.z * 100.0).round() as i64);
    }
    hash
}

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn approx_rel(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps * b.abs().max(1.0)
}

#[test]
fn same_seed_grows_same_tree_other_seed_another() {
    let oak = species_named("dab_szypulkowy");
    let first = grow(&oak, &tree_of(&oak, 7, 0.5));
    let again = grow(&oak, &tree_of(&oak, 7, 0.5));
    let other = grow(&oak, &tree_of(&oak, 8, 0.5));
    assert_eq!(fingerprint(&first), fingerprint(&again));
    assert_ne!(fingerprint(&first), fingerprint(&other));
    let mesh = build_mesh(&first, &oak, &tree_of(&oak, 7, 0.5), 0, 1.0, false, false);
    let mesh_again = build_mesh(&again, &oak, &tree_of(&oak, 7, 0.5), 0, 1.0, false, false);
    assert_eq!(mesh.triangles(), mesh_again.triangles());
}

#[test]
fn seed_gives_exact_cross_compiler_fingerprint() {
    let birch = species_named("brzoza_brodawkowata");
    let skeleton = grow(&birch, &tree_of(&birch, 2026, 0.5));
    assert_eq!(fingerprint(&skeleton), 0x3973_b55d_262a_3c8c_u64);
}

#[test]
fn every_species_grows_tall_whole_with_sound_branches() {
    for id in builtin_species() {
        let species = species_named(id);
        let tree = tree_of(&species, 11, 0.5);
        let skeleton = grow(&species, &tree);
        assert!(skeleton.nodes.len() > 50, "{id}");
        assert!(
            approx_rel(skeleton.maximum.y, tree.height, 0.15),
            "{id}: max.y={} vs height={}",
            skeleton.maximum.y,
            tree.height
        );
        for (index, point) in skeleton.nodes.iter().enumerate() {
            assert!(point.parent < index as i32);
            assert!(point.position.is_finite());
            assert!(point.radius > 0.0);
            assert!(point.bone >= 0 && (point.bone as usize) < skeleton.bones.len());
        }
        for point in &skeleton.nodes {
            if point.parent >= 0 {
                assert!(point.radius <= skeleton.nodes[point.parent as usize].radius * 1.01);
            }
        }
    }
}

#[test]
fn bones_are_few_and_hang_together() {
    let willow = species_named("wierzba_placzaca");
    let skeleton = grow(&willow, &tree_of(&willow, 3, 0.5));
    assert!(!skeleton.bones.is_empty());
    assert!(skeleton.bones.len() <= BONES_MOST);
    assert_eq!(skeleton.bones[0].parent, -1);
    for index in 0..skeleton.bones.len() {
        let mut bone = index as i32;
        let mut steps = 0;
        while bone >= 0 && steps <= BONES_MOST {
            bone = skeleton.bones[bone as usize].parent;
            steps += 1;
        }
        assert_eq!(bone, -1);
        assert!(skeleton.bones[index].stiffness > 0.0);
    }
}

#[test]
fn nothing_grows_above_trim_height() {
    let oak = species_named("dab_szypulkowy");
    let mut tree = tree_of(&oak, 5, 0.5);
    tree.trim_height = 9.0;
    let skeleton = grow(&oak, &tree);
    for point in &skeleton.nodes {
        assert!(point.position.y <= 9.05);
    }
    assert!(skeleton.maximum.y < 9.5);
}

#[test]
fn forest_crown_is_higher_and_poor_vitality_has_dead_branches() {
    let oak = species_named("dab_szypulkowy");
    let lowest_leafy = |skeleton: &Skeleton| -> f32 {
        skeleton
            .nodes
            .iter()
            .filter(|n| n.order >= 1)
            .map(|n| n.position.y)
            .fold(1e9_f32, f32::min)
    };
    let open = tree_of(&oak, 9, 0.5);
    let forest = Instance {
        grown: Form::Forest,
        ..open
    };
    assert!(lowest_leafy(&grow(&oak, &forest)) > lowest_leafy(&grow(&oak, &open)) + 1.0);
    assert!(grow(&oak, &open).nodes.iter().all(|n| !n.dead));
    let poor = Instance {
        vitality: 0.3,
        ..open
    };
    assert!(grow(&oak, &poor).nodes.iter().any(|n| n.dead));
}

#[test]
fn geometry_is_sound_within_budget_and_leaves_sorted_by_rank() {
    for id in builtin_species() {
        let species = species_named(id);
        let tree = tree_of(&species, 21, 1.0);
        let skeleton = grow(&species, &tree);
        let full = build_mesh(&skeleton, &species, &tree, 0, 1.0, false, false);
        let lighter = build_mesh(&skeleton, &species, &tree, 1, 1.0, false, false);
        assert!(full.triangles() < 70_000, "{id}: {}", full.triangles());
        assert!(lighter.triangles() < full.triangles(), "{id}");
        for part in &full.parts {
            assert_eq!(part.indices.len() % 3, 0);
            for &index in &part.indices {
                assert!((index as usize) < part.vertices.len());
            }
            for point in &part.vertices {
                assert!(point.position.is_finite());
                assert!(approx(point.normal.length(), 1.0, 0.01));
                assert!(usize::from(point.bone) < skeleton.bones.len());
            }
        }
        let leaves = full.find(PartKind::Leaves).expect("leaves");
        let sorted = leaves
            .indices
            .windows(2)
            .all(|w| leaves.vertices[w[0] as usize].rank <= leaves.vertices[w[1] as usize].rank);
        assert!(sorted, "{id}");
    }
}

#[test]
fn bark_triangles_face_out() {
    let oak = species_named("dab_szypulkowy");
    let tree = tree_of(&oak, 4, 0.5);
    let mesh = build_mesh(&grow(&oak, &tree), &oak, &tree, 0, 1.0, false, false);
    let bark = mesh.find(PartKind::Bark).expect("bark");
    let mut outward = 0_usize;
    let mut counted = 0_usize;
    for tri in bark.indices.as_chunks::<3>().0 {
        let a = bark.vertices[tri[0] as usize];
        let b = bark.vertices[tri[1] as usize];
        let c = bark.vertices[tri[2] as usize];
        let face = (b.position - a.position).cross(c.position - a.position);
        if face.length() < 1e-9 {
            continue;
        }
        counted += 1;
        if face.dot(a.normal + b.normal + c.normal) > 0.0 {
            outward += 1;
        }
    }
    assert!(outward as f64 >= 0.97 * counted as f64);
}

fn leaf_area(mesh: &TreeMesh) -> f64 {
    let Some(leaves) = mesh.find(PartKind::Leaves) else {
        return 0.0;
    };
    let mut area = 0.0_f64;
    for tri in leaves.indices.as_chunks::<3>().0 {
        let a = leaves.vertices[tri[0] as usize].position;
        let b = leaves.vertices[tri[1] as usize].position;
        let c = leaves.vertices[tri[2] as usize].position;
        area += 0.5 * f64::from((b - a).cross(c - a).length());
    }
    area
}

#[test]
fn every_lod_is_lighter_and_keeps_crown_area() {
    for id in builtin_species() {
        let species = species_named(id);
        let tree = tree_of(&species, 5, 0.7);
        let skeleton = grow(&species, &tree);
        let levels: Vec<TreeMesh> = (0..LEVELS)
            .map(|level| build_mesh(&skeleton, &species, &tree, level as i32, 1.0, false, false))
            .collect();
        let nearest = leaf_area(&levels[0]);
        for level in 1..LEVELS {
            assert!(
                levels[level].triangles() < levels[level - 1].triangles(),
                "{id} L{level}"
            );
            let area = leaf_area(&levels[level]);
            assert!(
                area > nearest * 0.6 && area < nearest * 4.0,
                "{id} L{level}: {area} vs {nearest}"
            );
        }
        assert!(levels.last().unwrap().triangles() < 1500, "{id}");
    }
}

#[test]
fn leaves_lit_out_of_crown_and_darker_inside() {
    let lime = species_named("lipa_drobnolistna");
    let tree = tree_of(&lime, 3, 0.5);
    let skeleton = grow(&lime, &tree);
    let mesh = build_mesh(&skeleton, &lime, &tree, 0, 1.0, false, false);
    let leaves = mesh.find(PartKind::Leaves).expect("leaves");
    assert!(leaves.lit_as_crown);

    let mut middle = Vec3::ZERO;
    for p in &leaves.vertices {
        middle += p.position;
    }
    middle /= leaves.vertices.len() as f32;

    let mut outward = 0_usize;
    let (mut deep, mut out) = (0.0_f32, 0.0_f32);
    let (mut deep_count, mut out_count) = (0_usize, 0_usize);
    for p in &leaves.vertices {
        if p.normal.dot(p.position - middle) > 0.0 {
            outward += 1;
        }
        let d = (p.position - middle).length();
        if d < 1.0 {
            deep += p.shade;
            deep_count += 1;
        } else if d > 3.0 {
            out += p.shade;
            out_count += 1;
        }
    }
    assert!(outward as f64 > 0.8 * leaves.vertices.len() as f64);
    assert!(deep_count > 0 && out_count > 0);
    assert!(deep / (deep_count as f32) < out / out_count as f32);
}

#[test]
fn characterisation_flowers_and_fruits() {
    let mut text = String::new();
    for id in ["mirabelka", "tarnina", "dab_szypulkowy"] {
        let species = species_named(id);
        let tree = tree_of(&species, 77, 0.5);
        let skeleton = grow(&species, &tree);
        for level in 0..LEVELS {
            for share in [1.0_f32, 0.3, 0.05] {
                let mesh = build_mesh(&skeleton, &species, &tree, level as i32, share, false, false);
                for kind in [PartKind::Flowers, PartKind::Fruits] {
                    match mesh.find(kind) {
                        None => text.push_str("none\n"),
                        Some(part) => {
                            let _ = writeln!(
                                text,
                                "{} {} {}",
                                kind as i32,
                                part.vertices.len(),
                                part.indices.len()
                            );
                            for p in &part.vertices {
                                let _ = writeln!(
                                    text,
                                    "{} {} {}",
                                    (p.position.x * 100.0).round() as i64,
                                    (p.position.y * 100.0).round() as i64,
                                    (p.position.z * 100.0).round() as i64
                                );
                            }
                        }
                    }
                }
            }
        }
    }
    assert_eq!(hash_text(&text), 10_902_539_091_826_053_273_u64);
}
