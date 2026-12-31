// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_trees.cpp, tests/unit/test_trees_characterisation.cpp
//! The profiles of the species, and the mixes of species of the kinds of places.

use std::fmt::Write as _;

use rsz_core::glam::IVec3;
use rsz_trees::*;

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

#[test]
fn every_builtin_species_reads_with_name_and_sensible_numbers() {
    let ids = builtin_species();
    assert!(ids.len() >= 6);
    for id in ids {
        let text = builtin_species_text(id).expect("builtin text");
        let parsed = parse_species(text).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert_eq!(parsed.species.id, id);
        assert!(!parsed.species.name.is_empty());
        assert!(parsed.species.height_min > 0.0);
        assert!(parsed.species.height_min <= parsed.species.height_max);
        assert!(parsed.species.leaf_size > 0.0);
        assert!(parsed.warnings.is_empty(), "{id}: {:?}", parsed.warnings);
    }
}

#[test]
fn profile_fault_is_told_with_line_and_profile_read_without_line() {
    let short_line = parse_species("id test\nheight 5\n").expect("valid profile");
    assert_eq!(short_line.warnings.len(), 1);
    assert!(short_line.warnings[0].contains("line 2"));
    let plain = Species::default();
    assert!(approx(short_line.species.height_min, plain.height_min, 1e-6));
    assert!(approx(short_line.species.height_max, plain.height_max, 1e-6));

    let unknown = parse_species("id test\nbranches 4\nleaf_size 0.1\n").expect("valid profile");
    assert_eq!(unknown.warnings.len(), 1);
    assert!(unknown.warnings[0].contains("unknown key"));
    assert!(approx(unknown.species.leaf_size, 0.1, 1e-6));

    let err = parse_species("name \"Bez id\"\n").unwrap_err();
    assert!(err.to_string().contains("no id"));

    let read = parse_species(
        "# a comment\nid test # and another\nname \"Drzewo testowe\"\nheight 4 9\nleaf_summer 1 2 3\nevergreen 1\n",
    )
    .expect("valid profile");
    assert_eq!(read.species.name, "Drzewo testowe");
    assert!(approx(read.species.height_max, 9.0, 1e-6));
    assert_eq!(read.species.leaf_summer, IVec3::new(1, 2, 3));
    assert!(read.species.evergreen);
}

#[test]
fn profile_bounds_clamped_and_hostile_texts_never_panic() {
    let read = parse_species(
        "id test\n\
         influence 0\n\
         attractors 1e12\n\
         twigs 100000\n\
         leaf_size -3\n\
         stiffness nan\n\
         kill inf\n\
         crown_width 1e999\n\
         height 30 12\n\
         stems 5 2\n\
         leaf_summer 300 -4 128\n\
         bud_day 200\nfull_leaf_day 150\ncolour_day 100\nfall_day 50\n",
    )
    .expect("clamped profile");
    let plain = Species::default();
    assert!(approx(read.species.influence, 1.0, 1e-6));
    assert!(approx(read.species.attractors, 20000.0, 1e-6));
    assert!(approx(read.species.twigs, 12.0, 1e-6));
    assert!(approx(read.species.leaf_size, 0.005, 1e-6));
    assert!(approx(read.species.stiffness, plain.stiffness, 1e-6));
    assert!(approx(read.species.kill, plain.kill, 1e-6));
    assert!(approx(read.species.crown_width, plain.crown_width, 1e-6));
    assert!(approx(read.species.height_min, 12.0, 1e-6));
    assert!(approx(read.species.height_max, 30.0, 1e-6));
    assert!(read.species.stems_min <= read.species.stems_max);
    assert_eq!(read.species.leaf_summer, IVec3::new(255, 0, 128));
    assert!(read.species.bud_day <= read.species.full_leaf_day);
    assert!(read.species.full_leaf_day <= read.species.colour_day);
    assert!(read.species.colour_day <= read.species.fall_day);
    assert!(read.warnings.len() >= 13);
    assert!(
        read.warnings
            .iter()
            .any(|w| w.contains("line 2:") && w.contains("influence"))
    );
    assert!(
        read.warnings
            .iter()
            .any(|w| w.contains("line 6:") && w.contains("left out"))
    );

    let tree = Instance {
        seed: 5,
        height: 14.0,
        ..Instance::default()
    };
    let skeleton = grow(&read.species, &tree);
    let mesh = build_mesh(&skeleton, &read.species, &tree, 0, 1.0, false, false);
    assert!(mesh.triangles() > 0);
    for part in &mesh.parts {
        for p in &part.vertices {
            assert!(p.position.is_finite());
        }
    }

    for text in [
        "",
        "\n\n\n",
        "id",
        "id a b c",
        "height",
        "height x y",
        "stems 1",
        "stems 99999999999999999999 1",
        "leaf_summer 1 2",
        "evergreen yes",
        "\"",
        "id \"unclosed",
        "id t\nattractors -1e38\nwhorl_step 0\nleaf_density 1e38\nheight 0 0\nheight 1e9 1e10\nstems -5 -9\n",
    ] {
        let _ = parse_species(text);
    }

    let odd = parse_species(
        "id t\nattractors -1e38\nwhorl_step 0\nleaf_density 1e38\nheight 0 0\nheight 1e9 1e10\nstems -5 -9\ngrowth whorls\n",
    )
    .expect("odd");
    let t = Instance {
        seed: 3,
        height: odd.species.height_max,
        ..Instance::default()
    };
    let _ = build_mesh(&grow(&odd.species, &t), &odd.species, &t, 0, 1.0, false, false);
}

fn dump_species(s: &Species) -> String {
    let mut text = String::new();
    let _ = writeln!(
        text,
        "id {}\nname {}\nkind {}\nshape {}\nleaves {}",
        s.id, s.name, s.kind as i32, s.shape as i32, s.leaves as i32
    );
    let _ = writeln!(
        text,
        "height {} {}\nstems {} {}",
        s.height_min, s.height_max, s.stems_min, s.stems_max
    );
    let _ = writeln!(
        text,
        "{} {} {} {} {} {}",
        s.stem_spread, s.crown_base, s.crown_width, s.trunk_radius, s.trunk_wobble, s.trunk_lean
    );
    let _ = writeln!(
        text,
        "{} {} {} {} {} {} {} {} {} {}",
        s.attractors,
        s.influence,
        s.kill,
        s.tropism_up,
        s.droop,
        s.wander,
        s.clumps,
        s.twigs,
        s.twig_length,
        s.hang
    );
    let _ = writeln!(
        text,
        "{} {} {} {} {} {}",
        s.whorl_step, s.whorl_branches, s.branch_angle, s.branch_droop, s.branch_upturn, s.side_branches
    );
    let _ = writeln!(
        text,
        "{} {} {} {}",
        s.leaf_size, s.leaf_density, s.leaf_budget, s.twig_radius
    );
    let c = |v: IVec3| format!("{} {} {}", v.x, v.y, v.z);
    let _ = writeln!(
        text,
        "{} | {} | {} | {} | {} | {} | {}",
        c(s.bark),
        c(s.twig),
        c(s.leaf_summer),
        c(s.leaf_spring),
        c(s.leaf_autumn),
        c(s.flower),
        c(s.fruit)
    );
    let _ = writeln!(
        text,
        "{} {} {} {}",
        s.flower_size, s.fruit_size, s.evergreen, s.keeps_dry_leaves
    );
    let _ = writeln!(
        text,
        "{} {} {} {} {} {} {}",
        s.bud_day, s.flower_day, s.full_leaf_day, s.fruit_day, s.colour_day, s.fall_day, s.stiffness
    );
    text
}

fn messy_profile() -> String {
    let mut text = String::from(
        "# a profile with slips in it\n\
         id \"wiśnia ptasia\"\n\
         id one two\n\
         name Wiśnia\n\
         name\n\
         \n\
         growth whorls\n\
         growth spiral\n\
         growth\n\
         crown umbrella\n\
         crown square\n\
         leaves needle_flat\n\
         leaves leaves\n\
         height 30 12   # the most first\n\
         height 0.1 200\n\
         height 5\n\
         height five 10\n\
         height 5 nan\n\
         stems 3 2\n\
         stems 0 40\n\
         stems 2\n\
         stems two 4\n\
         stems 2 4\n\
         \ttwig 10 20 30\r\n\
         bark 300 -5 128\n\
         leaf_summer 1 2\n\
         leaf_spring 1 x 3\n\
         flower 7 8 9 10\n\
         evergreen 1\n\
         evergreen yes\n\
         keeps_dry_leaves 2\n\
         keeps_dry_leaves 0 1\n\
         unknown 1 2 3\n\
         stiffness inf\n\
         stiffness 1e9\n\
         kill\n",
    );
    let numbers = [
        "stem_spread",
        "crown_base",
        "crown_width",
        "trunk_radius",
        "trunk_wobble",
        "trunk_lean",
        "attractors",
        "influence",
        "kill",
        "tropism_up",
        "droop",
        "wander",
        "clumps",
        "twigs",
        "twig_length",
        "hang",
        "whorl_step",
        "whorl_branches",
        "branch_angle",
        "branch_droop",
        "branch_upturn",
        "side_branches",
        "leaf_size",
        "leaf_density",
        "leaf_budget",
        "twig_radius",
        "flower_size",
        "fruit_size",
        "bud_day",
        "flower_day",
        "full_leaf_day",
        "fruit_day",
        "colour_day",
        "fall_day",
        "stiffness",
    ];
    for (idx, key) in numbers.iter().enumerate() {
        let step = idx + 1;
        let val = 0.125_f32 * (step % 7) as f32;
        let _ = write!(
            text,
            "{key} {val}\n{key} -1e6\n{key} 1e6\n{key} 0.{step}x\n{key} {step} {step}\n"
        );
    }
    text.push_str("bud_day 200\nfull_leaf_day 150\ncolour_day 120\nfall_day 100\n");
    text
}

#[test]
fn characterisation_profiles_and_builtins() {
    let read = parse_species(&messy_profile()).expect("messy");
    assert_eq!(read.warnings.len(), 186);
    let mut text = dump_species(&read.species);
    for w in &read.warnings {
        text.push_str(w);
        text.push('\n');
    }
    assert_eq!(hash_text(&text), 11_322_197_830_917_537_281_u64);

    let err = parse_species("name x\nheight 1 2\n").unwrap_err();
    assert_eq!(err.to_string(), "the profile has no id");

    let mut known = String::new();
    for id in builtin_species() {
        let parsed = parse_species(builtin_species_text(id).unwrap()).unwrap();
        known.push_str(&dump_species(&parsed.species));
        for w in parsed.warnings {
            known.push_str(&w);
            known.push('\n');
        }
    }
    assert_eq!(hash_text(&known), 301_564_642_061_951_347_u64);
}

#[test]
fn characterisation_profiles_folder() {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("mirabelka.txt"),
        "id something_else\nheight 3 6\nleaves heart\nflower 1 2\n",
    )
    .unwrap();
    std::fs::write(dir.path().join("tarnina.txt"), "name no id here\nheight 2 3\n").unwrap();
    std::fs::write(dir.path().join("brzoza_brodawkowata.txt"), "").unwrap();

    let dir_str = format!("{}/", dir.path().to_string_lossy().replace('\\', "/"));
    let mut text = String::new();
    for id in [
        "mirabelka",
        "tarnina",
        "brzoza_brodawkowata",
        "dab_szypulkowy",
        "nothing_such",
    ] {
        let mut warnings = Vec::new();
        let found = species_named_in_dir(id, Some(dir.path()), &mut warnings);
        let _ = writeln!(text, "{id}: {}", found.is_some());
        if let Some(s) = found {
            text.push_str(&dump_species(&s));
        }
        for line in warnings {
            let clean = line.replacen(&dir_str, "<folder>/", 1);
            text.push_str(&clean);
            text.push('\n');
        }
    }
    let mut ignored = Vec::new();
    let _ = writeln!(
        text,
        "{}",
        species_named_in_dir("mirabelka", None, &mut ignored).is_some()
    );
    let _ = writeln!(
        text,
        "{}",
        species_named_in_dir("mirabelka", Some(dir.path()), &mut ignored)
            .unwrap_or_default()
            .name
    );
    assert_eq!(hash_text(&text), 1_423_977_094_649_114_996_u64);
}

#[test]
fn every_species_in_mixes_and_codes_is_builtin() {
    let known = builtin_species();
    let mixes = Mixes::defaults();
    for entries in &mixes.entries {
        assert!(!entries.is_empty());
        for entry in entries {
            assert!(known.contains(&entry.species.as_str()), "{}", entry.species);
        }
    }
    for code in ["SO", "ŚW", "DB", "BK", "BRZ", "OL", "GB", "LP", "TP", "AK"] {
        assert!(known.contains(&species_of_code(code)), "{code}");
    }
}

#[test]
fn forest_answers_and_settings_parsed_by_words() {
    let pine = read_forest_answer(
        "<table><tr><td>x_kod</td><td>PTLZ01</td></tr><tr><td>rodzaj</td><td>las iglasty</td></tr></table>\
         <table><tr><td>gatunek panujący</td><td>SO</td><td>siedlisko</td><td>BMśw</td></tr></table>",
    );
    assert_eq!(pine.kind, Cover::Forest);
    assert_eq!(pine.leaves, LeafKind::Conifer);
    assert_eq!(pine.species, "sosna_zwyczajna");
    assert_eq!(pine.habitat, "BMśw");

    let bushes = read_forest_answer("<td>zarośla krzewów</td>");
    assert_eq!(bushes.kind, Cover::Bushes);
    let nothing = read_forest_answer("<html><body>no features found</body></html>");
    assert_eq!(nothing.kind, Cover::None);
    assert!(nothing.species.is_empty());

    let nearby = Nearness::default();
    let mut wet = Context::default();
    wet.forest.kind = Cover::Forest;
    wet.forest.habitat = "Ol".into();
    assert_eq!(setting_of(&wet, nearby), Setting::ForestWet);

    let mut field = Context {
        track: 12.0,
        ..Context::default()
    };
    assert_eq!(setting_of(&field, nearby), Setting::Trackside);
    field.water = 5.0;
    assert_eq!(setting_of(&field, nearby), Setting::Waterside);
}

#[test]
fn mixes_round_trip_and_respect_height_and_dominant() {
    let mut mixes = Mixes::defaults();
    mixes.dominant = 0.5;
    mixes.reach.track = 40.0;
    *mixes.of_mut(Setting::Open) = vec![
        MixEntry::bounded("tarnina", 1.0, 0.0, 4.0),
        MixEntry::bounded("dab_szypulkowy", 1.0, 4.0, 100.0),
    ];
    let read = Mixes::read(&mixes.write()).expect("round trip");
    assert!(approx(read.dominant, 0.5, 1e-6));
    assert!(approx(read.reach.track, 40.0, 1e-6));
    assert_eq!(read.of(Setting::Open).len(), 2);
    assert!(approx(read.of(Setting::Open)[0].tallest, 4.0, 1e-6));

    let mut place = Context::default();
    for seed in 0..100_u32 {
        place.height = 2.5;
        assert_eq!(choose(&place, &read, seed), "tarnina");
        place.height = 20.0;
        assert_eq!(choose(&place, &read, seed), "dab_szypulkowy");
    }
    place.forest.kind = Cover::Forest;
    place.forest.species = "buk_zwyczajny".into();
    let dominant: usize = (0..1000_u32)
        .filter(|&seed| choose(&place, &read, seed) == "buk_zwyczajny")
        .count();
    assert!((401..700).contains(&dominant), "dominant={dominant}");

    let err = Mixes::read("dab_szypulkowy 3\n").unwrap_err();
    assert!(err.0.contains("line 1"));

    assert!(Mixes::read("mix forest_mixed\nsosna_zwyczajna nan\n").is_err());
    assert!(Mixes::read("mix forest_mixed\nsosna_zwyczajna inf\n").is_err());
    assert!(Mixes::read("dominant nan\n").is_err());
    let clamped = Mixes::read("dominant 7\nmix forest_mixed\nsosna_zwyczajna 2\n").expect("clamped");
    assert!(approx(clamped.dominant, 1.0, 1e-6));
}
