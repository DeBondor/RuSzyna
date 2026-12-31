// SPDX-License-Identifier: MPL-2.0
//! The generator against the C++ one, bit for bit: `reference/cpp.txt` was written by `reference/reference.cpp`, which was
//! built with the sources of MaSzyna. Every number of every vertex counts in the hashes; only what goes through the sine of
//! a library (the wind) is compared within a tolerance.

use std::fmt::Write as _;

use rsz_core::glam::{Vec2, Vec3, Vec4};
use rsz_trees::*;

const REFERENCE: &str = include_str!("reference/cpp.txt");

/// FNV-1a over 32 bit words, as in `reference.cpp`.
struct Folder(u64);

impl Folder {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }

    fn word(&mut self, value: u32) {
        self.0 = (self.0 ^ u64::from(value)).wrapping_mul(0x0100_0000_01b3);
    }

    fn int(&mut self, value: i32) {
        self.word(value as u32);
    }

    fn float(&mut self, value: f32) {
        self.word(value.to_bits());
    }

    fn vec(&mut self, value: Vec3) {
        self.float(value.x);
        self.float(value.y);
        self.float(value.z);
    }
}

fn hash_skeleton(skeleton: &Skeleton) -> u64 {
    let mut all = Folder::new();
    for node in &skeleton.nodes {
        all.vec(node.position);
        all.int(node.parent);
        all.float(node.radius);
        all.int(node.order);
        all.int(node.chain);
        all.int(node.bone);
        all.int(i32::from(node.dead));
    }
    for chain in &skeleton.chains {
        all.int(chain.nodes.len() as i32);
        all.int(chain.attached);
        all.int(chain.order);
        all.int(chain.bone);
    }
    for bone in &skeleton.bones {
        all.int(bone.parent);
        all.vec(bone.pivot);
        all.vec(bone.tip);
        all.float(bone.radius);
        all.float(bone.stiffness);
        all.int(i32::from(bone.branch));
    }
    all.vec(skeleton.minimum);
    all.vec(skeleton.maximum);
    all.0
}

fn hash_part(part: &MeshPart) -> u64 {
    let mut all = Folder::new();
    all.int(i32::from(part.two_sided));
    all.int(i32::from(part.lit_as_crown));
    for v in &part.vertices {
        all.vec(v.position);
        all.vec(v.normal);
        all.float(v.uv.x);
        all.float(v.uv.y);
        all.vec(v.tangent.truncate());
        all.float(v.tangent.w);
        all.int(i32::from(v.bone));
        all.float(v.phase);
        all.float(v.flex);
        all.float(v.rank);
        all.float(v.shade);
        all.float(v.swing);
    }
    for &index in &part.indices {
        all.word(index);
    }
    all.0
}

fn species_lines(id: &str) -> String {
    let species = builtin_species_by_id(id).expect("a species the game knows");
    let mut out = String::new();
    for (seed, share, grown, vitality, pollarded, trim) in [
        (1_u32, 0.2_f32, Form::Open, 1.0_f32, false, 0.0_f32),
        (2026, 0.55, Form::Edge, 0.6, false, 0.0),
        (4_294_967_291, 0.95, Form::Forest, 1.0, true, 0.8),
    ] {
        let height = species.height_min + (species.height_max - species.height_min) * share;
        let tree = Instance {
            seed,
            height,
            vitality,
            grown,
            pollarded,
            trim_height: trim * height,
        };
        let skeleton = grow(&species, &tree);
        let _ = writeln!(
            out,
            "skeleton {id} {seed} {} {} {} {:016x}",
            skeleton.nodes.len(),
            skeleton.chains.len(),
            skeleton.bones.len(),
            hash_skeleton(&skeleton)
        );
        for level in 0..LEVELS as i32 {
            for (name, leaves, bare, detailed) in [
                ("full", 1.0, false, false),
                ("pool", 0.4, false, true),
                ("bare", 1.0, true, false),
            ] {
                let mesh = build_mesh(&skeleton, &species, &tree, level, leaves, bare, detailed);
                for part in &mesh.parts {
                    let _ = writeln!(
                        out,
                        "mesh {id} {seed} {level} {name} {} {} {} {:016x}",
                        part.kind as i32,
                        part.vertices.len(),
                        part.indices.len(),
                        hash_part(part)
                    );
                }
            }
        }
    }
    for (number, season) in [Season::Spring, Season::Summer, Season::Autumn, Season::Winter]
        .into_iter()
        .enumerate()
    {
        for detailed in [false, true] {
            let look = look_of(&species, season, detailed);
            let bare = look.leaves <= 0.0;
            let _ = writeln!(
                out,
                "look {id} {number} {} {:08x} {} {} {} {} {} {} {} {}",
                i32::from(detailed),
                look.leaves.to_bits(),
                look.first.x,
                look.first.y,
                look.first.z,
                look.last.x,
                look.last.y,
                look.last.z,
                i32::from(look.flowers),
                i32::from(look.fruits)
            );
            let variant = parse_variant(&format!("{id}_h9_e_v2")).expect("a variant");
            let tree = instance_of(&variant);
            let skeleton = grow(&species, &tree);
            let share = if bare { 1.0 } else { 0.4 };
            let meshes: Vec<_> = (0..LEVELS as i32)
                .map(|level| build_mesh(&skeleton, &species, &tree, level, share, bare, detailed))
                .collect();
            let settings = ExportSettings {
                time: season,
                distances: variant_distances(variant.height).to_vec(),
                textured: true,
                detailed,
            };
            let mut text = String::new();
            write_t3d(&mut text, &meshes, &species, &settings);
            let _ = writeln!(
                out,
                "t3d {id} {number} {} {} {:016x}",
                i32::from(detailed),
                text.len(),
                hash_text(&text)
            );
        }
    }
    for size in [256, 60] {
        for (name, size, image) in [
            ("bark", size, bark_image(&species, species.bark, false, size)),
            (
                "twig",
                size,
                bark_image(&species, species.leaf_autumn, true, size),
            ),
            ("normals", size, bark_normals(&species, size)),
            (
                "leaves",
                size / 2,
                leaf_atlas(&species, species.leaf_spring, species.leaf_autumn, size / 2),
            ),
        ] {
            let _ = writeln!(out, "{name} {id} {size} {:016x}", hash_bytes(&image.rgb));
        }
    }
    out
}

/// The lines of the reference which `mine` has otherwise.
fn compare<'a>(expected: impl Iterator<Item = &'a str>, mine: &str) {
    let expected: Vec<&str> = expected.collect();
    let mine: Vec<&str> = mine.lines().collect();
    let off: Vec<String> = expected
        .iter()
        .zip(&mine)
        .filter(|(theirs, ours)| theirs != ours)
        .map(|(theirs, ours)| format!("C++  {theirs}\nhere {ours}"))
        .collect();
    assert!(
        off.is_empty(),
        "{} of {} lines are off, the first:\n{}",
        off.len(),
        expected.len(),
        off[..off.len().min(12)].join("\n")
    );
    assert_eq!(expected.len(), mine.len());
    assert!(!mine.is_empty());
}

fn compare_species(id: &str) {
    let expected = REFERENCE
        .lines()
        .filter(|line| line.split(' ').nth(1) == Some(id) && !line.starts_with("classic"));
    compare(expected, &species_lines(id));
}

macro_rules! species_tests {
    ($($name:ident)*) => {
        $(#[test]
        fn $name() {
            compare_species(stringify!($name));
        })*

        #[test]
        fn every_species_is_compared() {
            assert_eq!(builtin_species(), [$(stringify!($name)),*]);
        }
    };
}

species_tests! {
    sosna_zwyczajna swierk_pospolity dab_szypulkowy brzoza_brodawkowata mirabelka wierzba_placzaca olsza_czarna
    topola_czarna topola_wloska lipa_drobnolistna klon_zwyczajny robinia_akacjowa buk_zwyczajny grab_pospolity tarnina
}

#[test]
fn classic_trees_become_the_same_nodes() {
    let mut mine = String::new();
    let expected: Vec<&str> = REFERENCE.lines().filter(|l| l.starts_with("classic")).collect();
    for line in &expected {
        let texture = line.split(' ').nth(1).expect("a texture");
        let parameters = [texture, "120.5", "3.0", "-40.25", "330.5", "14.5", "4"].map(String::from);
        let node = classic_tree_node("Scenery/TreeSmall.inc", &parameters, &PoolSettings::default());
        let _ = writeln!(mine, "classic {texture} {}", node.as_deref().unwrap_or("none"));
    }
    assert_eq!(expected.len(), 102);
    compare(expected.into_iter(), &mine);
}

#[test]
fn species_and_places_are_drawn_the_same() {
    let mixes = Mixes::defaults();
    let mut mine = String::new();
    let _ = writeln!(mine, "mixes {:016x}", hash_text(&mixes.write()));
    for kind in [
        Setting::ForestConifer,
        Setting::ForestBroadleaf,
        Setting::ForestMixed,
        Setting::ForestWet,
        Setting::Thicket,
        Setting::Waterside,
        Setting::Trackside,
        Setting::Roadside,
        Setting::Open,
    ] {
        let mut all = String::new();
        for seed in 0..500_u32 {
            all += &choose_from(kind, &mixes, 1.0 + (seed % 23) as f32, seed.wrapping_mul(7919));
            all.push('\n');
        }
        let _ = writeln!(mine, "choose {} {:016x}", kind as usize, hash_text(&all));
    }
    let place_there = Context {
        forest: ForestRecord {
            kind: Cover::Forest,
            species: "buk_zwyczajny".into(),
            habitat: "BMśw".into(),
            ..ForestRecord::default()
        },
        ..Context::default()
    };
    let mut all = String::new();
    for seed in 0..500 {
        all += &choose(&place_there, &mixes, seed);
        all.push('\n');
    }
    let _ = writeln!(mine, "dominant {:016x}", hash_text(&all));
    let settings = PoolSettings::default();
    let mut all = Folder::new();
    for step in 0..600 {
        all.int(class_height(0.1 * step as f32, &settings));
    }
    let _ = writeln!(mine, "classes {:016x}", all.0);
    let mut all = Folder::new();
    for seed in 0..2000_u32 {
        let height = 1.0 + 0.02 * seed as f32;
        let placed = place(
            "dab_szypulkowy",
            height,
            Form::Edge,
            seed.wrapping_mul(2_654_435_761),
            &settings,
        );
        all.int(placed.model.height);
        all.int(placed.model.index);
        all.vec(placed.scale);
        all.float(placed.yaw);
    }
    let _ = writeln!(mine, "places {:016x}", all.0);
    let kinds = ["mixes", "choose", "dominant", "classes", "places"];
    let expected = REFERENCE
        .lines()
        .filter(|line| kinds.contains(&line.split(' ').next().unwrap_or_default()));
    compare(expected, &mine);
}

#[test]
fn the_wind_goes_the_same() {
    let lines: Vec<&str> = REFERENCE.lines().filter(|l| l.starts_with("sway")).collect();
    assert_eq!(lines.len(), 40);
    for line in lines {
        let numbers: Vec<f32> = line
            .split(' ')
            .skip(1)
            .map(|w| w.parse().expect("a number"))
            .collect();
        let t = numbers[0];
        let step = t as i32;
        let userdata = Vec4::new(0.02 * t, 0.05, 0.025 * t, 2.0 + branch_sway(0.013 * t, step));
        let wind = Vec3::new(0.6 * t, 0.0, 7.0 - 0.4 * t);
        let place = Vec2::new(13.7 * t - 60.0, 9.1 * t);
        let gust = if step % 3 == 0 { -1.0 } else { 0.02 * t };
        let shift = sway_shift(userdata, wind, 15.7 * t, place, gust);
        let blow = wind_gust(Vec2::new(4.03 * t, -7.9 * t));
        let mine = [userdata.w, shift.x, shift.y, shift.z, sway_reach(userdata), blow];
        for (theirs, ours) in numbers[1..].iter().zip(mine) {
            assert!((theirs - ours).abs() < 3e-6, "{line}: {mine:?}");
        }
    }
}
