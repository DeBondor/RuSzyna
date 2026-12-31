// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_trees.cpp, tests/unit/test_tree_sway.cpp
//! The names, the pool, the distances, and the old flat trees.

use std::collections::BTreeSet;

use rsz_trees::*;

fn approx(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol
}

fn approx_rel(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps * b.abs().max(1.0)
}

#[test]
fn variant_named_and_parsed_back() {
    let made = Variant {
        species: "dab_szypulkowy".into(),
        height: 14,
        grown: Form::Forest,
        index: 2,
    };
    assert_eq!(made.name(), "dab_szypulkowy_h14_f_v2");
    assert_eq!(made.model(), "treegenx/dab_szypulkowy_h14_f_v2");
    for name in [
        "dab_szypulkowy_h14_f_v2",
        "treegenx/dab_szypulkowy_h14_f_v2.t3d",
        "models/treegenx/dab_szypulkowy_h14_f_v2",
    ] {
        let read = parse_variant(name).unwrap_or_else(|| panic!("failed on {name}"));
        assert_eq!(read, made);
    }
    assert!(parse_variant("drzewa/dab01").is_none());
    assert!(parse_variant("dab_h14_x_v2").is_none());
    assert!(parse_variant("dab_h0_o_v2").is_none());
    assert!(parse_variant("dab_h14_o_v0").is_none());
}

#[test]
fn placement_deterministic_and_spreads_over_pool() {
    let pool = PoolSettings::default();
    let first = place("brzoza_brodawkowata", 17.3, Form::Open, 77, &pool);
    let again = place("brzoza_brodawkowata", 17.3, Form::Open, 77, &pool);
    assert_eq!(first.model.name(), again.model.name());
    assert_eq!(first.yaw, again.yaw);
    assert!((1..=pool.variants).contains(&first.model.index));
    assert!(approx(first.scale.y * first.model.height as f32, 17.3, 1e-4));
    assert!(approx_rel(first.scale.x, first.scale.y, 0.15));

    for step in 0..55 {
        let height = 2.0 + 0.7 * step as f32;
        let of = class_height(height, &pool) as f32;
        assert!(of / height < 1.0 + pool.step);
        assert!(height / of < 1.0 + pool.step);
    }
    let mut used = BTreeSet::new();
    for seed in 0..200_u32 {
        used.insert(
            place("sosna_zwyczajna", 20.0, Form::Forest, seed, &pool)
                .model
                .index,
        );
    }
    assert_eq!(used.len() as i32, pool.variants);
}

#[test]
fn variant_written_as_t3d_for_season() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("mirabelka_h4_o_v1.t3d");
    let shrub = Variant {
        species: "mirabelka".into(),
        height: 4,
        grown: Form::Open,
        index: 1,
    };
    let mut warnings = Vec::new();
    write_variant(
        &shrub,
        MadeAs {
            time: Season::Spring,
            share: 0.4,
            detailed: false,
        },
        None,
        &path,
        &mut warnings,
    )
    .expect("write_variant");
    let text = std::fs::read_to_string(&path).expect("read t3d");
    assert!(text.contains("Name: lod0_flowers"));
    assert!(text.contains("Name: lod1_bark"));
    assert!(!dir.path().join("mirabelka_h4_o_v1.t3d.part").exists());

    let unknown = Variant {
        species: "baobab".into(),
        ..shrub
    };
    let err = write_variant(
        &unknown,
        MadeAs {
            time: Season::Summer,
            share: 0.4,
            detailed: false,
        },
        None,
        &path,
        &mut warnings,
    )
    .unwrap_err();
    assert!(err.contains("baobab"));
    assert_eq!(
        made_folder(Season::Autumn, 0.4, false),
        format!("treegenx/autumn_40_g{}/", rsz_trees::GENERATOR_VERSION)
    );
    assert_eq!(season_of(200), Season::Summer);
    assert_eq!(season_of(10), Season::Winter);
}

#[test]
fn two_sided_submodels_and_translucent_leaves_predicates() {
    let tree = "models/treegenx/summer_40_g16/dab_szypulkowy_h14_o_v2";
    assert!(two_sided_submodel(tree, "lod0_leaves0"));
    assert!(two_sided_submodel(tree, "lod3_leaves2"));
    assert!(two_sided_submodel("treegenx/brzoza_h12_o_v1", "lod1_twigs"));
    assert!(!two_sided_submodel(tree, "lod0_bark"));
    assert!(!two_sided_submodel(tree, "lod0_branches"));
    assert!(!two_sided_submodel(tree, "lod0_flowers"));
    assert!(!two_sided_submodel(tree, "lod0_fruits"));
    assert!(!two_sided_submodel("models/drzewa/dab01", "lod0_leaves0"));
    assert!(!two_sided_submodel("models/moje/treegenx/dab", "lod0_twigs"));
    assert!(!two_sided_submodel("", "lod0_leaves0"));

    assert!(translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_leaves0"
    ));
    assert!(translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_leaves2.tga"
    ));
    assert!(translucent_leaves(
        "Models\\TreeGenX\\winter_100_g16\\topola_wloska_leaves1"
    ));
    assert!(!translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_bark"
    ));
    assert!(!translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_twig"
    ));
    assert!(!translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_leaves3"
    ));
    assert!(!translucent_leaves(
        "models/treegenx/summer_40_g16/dab_szypulkowy_leaves"
    ));
    assert!(!translucent_leaves("models/drzewa/dab_leaves0"));
    assert!(!translucent_leaves("textures/l61_plants/drzewo1024a"));
    assert!(!translucent_leaves(""));
}

#[test]
fn variant_of_is_tree_and_session_models() {
    assert_eq!(
        variant_of("treegenx/dab_szypulkowy_h14_o_v2", "models/"),
        "treegenx/dab_szypulkowy_h14_o_v2"
    );
    assert_eq!(
        variant_of("models/treegenx/dab_szypulkowy_h14_o_v2", "models/"),
        "treegenx/dab_szypulkowy_h14_o_v2"
    );
    assert_eq!(
        variant_of(
            &format!(
                "{}dab_szypulkowy_h14_o_v2",
                made_folder(Season::Winter, 0.4, false)
            ),
            "models/"
        ),
        "treegenx/dab_szypulkowy_h14_o_v2"
    );
    assert_eq!(
        variant_of(
            &format!(
                "models/{}tarnina_h3_e_v1",
                made_folder(Season::Spring, 1.0, false)
            ),
            "models/"
        ),
        "treegenx/tarnina_h3_e_v1"
    );
    for bad in [
        "",
        "treegenx/",
        "drzewa/dab_szypulkowy_h14_o_v2",
        "treegenx/other/dab_szypulkowy_h14_o_v2",
        "treegenx/summer/dab_szypulkowy_h14_o_v2",
        "treegenx/summer_40_g1/more/dab_szypulkowy_h14_o_v2",
        "treegenx/dab_szypulkowy",
        "treegenx/dab_szypulkowy_h14_x_v2",
        "treegenx/dab_szypulkowy_h999_o_v2",
        "models/drzewa/treegenx/dab_szypulkowy_h14_o_v2",
    ] {
        assert!(variant_of(bad, "models/").is_empty(), "{bad}");
    }
    assert!(is_tree(
        "models/treegenx/summer_100_g13/dab_szypulkowy_h14_o_v2.e3d"
    ));
    assert!(is_tree("TreeGenX\\Dab_Szypulkowy_h14_o_v2.T3D"));
    assert!(!is_tree("models/drzewa/dab.e3d"));
    assert!(!is_tree("treegenx/readme.txt"));

    // test_tree_sway.cpp cases
    assert!(is_tree_model("models/treegenx/summer_40/dab_szypulkowy_h14_o_v2"));
    assert!(is_tree_model(
        "models/treegenx/winter_40_g4_t/sosna_zwyczajna_h22_o_v1"
    ));
    assert!(is_tree_model("treegenx/dab_szypulkowy_h14_o_v2"));
    assert!(is_tree_model("Models\\TreeGenX\\summer_40\\brzoza_h12_o_v1"));
    assert!(!is_tree_model("models/tory/rozjazd_l60"));
    assert!(!is_tree_model("dynamic/pkp/et42_v2/112e-a"));
    assert!(!is_tree_model("models/drzewa/dab01"));
    assert!(!is_tree_model("models/moje/treegenx/dab"));
    assert!(!is_tree_model(""));

    let mut models = SessionModels::default();
    assert!(!models.begun());
    models.begin(Season::Autumn, 0.4, false);
    let mut asked = 0;
    let mut told = 0;
    let expected = format!(
        "{}dab_szypulkowy_h14_o_v2",
        made_folder(Season::Autumn, 0.4, false)
    );

    let resolve_once = |models: &mut SessionModels, name: &str, asked: &mut usize, told: &mut usize| {
        models.resolve(
            name,
            |variant, _| {
                *asked += 1;
                if variant.species == "brak" {
                    Err("no species brak".into())
                } else {
                    Ok(())
                }
            },
            Some(|_: &Variant, err: &str| {
                *told += 1;
                assert_eq!(err, "no species brak");
            }),
        )
    };
    assert_eq!(
        resolve_once(&mut models, "drzewa/dab", &mut asked, &mut told),
        "drzewa/dab"
    );
    assert_eq!(asked, 0);
    for _ in 0..1000 {
        assert_eq!(
            resolve_once(
                &mut models,
                "treegenx/dab_szypulkowy_h14_o_v2",
                &mut asked,
                &mut told
            ),
            expected
        );
    }
    assert_eq!(
        resolve_once(
            &mut models,
            "models/treegenx/dab_szypulkowy_h14_o_v2",
            &mut asked,
            &mut told
        ),
        expected
    );
    assert_eq!(
        resolve_once(
            &mut models,
            &format!(
                "{}dab_szypulkowy_h14_o_v2",
                made_folder(Season::Winter, 1.0, false)
            ),
            &mut asked,
            &mut told
        ),
        expected
    );
    assert_eq!(asked, 1);
    for _ in 0..1000 {
        assert_eq!(
            resolve_once(&mut models, "treegenx/brak_h14_o_v1", &mut asked, &mut told),
            "treegenx/brak_h14_o_v1"
        );
    }
    assert_eq!((asked, told, models.made(), models.failed()), (2, 1, 1, 1));
    assert_ne!(
        resolve_once(
            &mut models,
            "treegenx/dab_szypulkowy_h14_o_v3",
            &mut asked,
            &mut told
        ),
        expected
    );
    assert_eq!(asked, 3);

    models.reset();
    assert!(!models.begun());
    assert_eq!((models.made(), models.failed()), (0, 0));
    models.begin(Season::Summer, 7.0, false);
    assert!(approx(models.share(), 1.0, 1e-6));
}

#[test]
fn variant_distances_shadow_lod_and_lod_fade() {
    assert_eq!(variant_distances(20), POOL_DISTANCES);
    assert_eq!(variant_distances(37), POOL_DISTANCES);
    let shorter = variant_distances(6);
    assert!(approx(shorter[0], POOL_DISTANCES[0] * 6.0 / 20.0, 1e-4));
    assert!(approx(shorter[1], POOL_DISTANCES[1] * 6.0 / 20.0, 1e-4));
    assert!(approx(variant_distances(1)[0], POOL_DISTANCES[0] * 0.25, 1e-4));
    for height in [1, 2, 6, 14, 20, 37] {
        let d = variant_distances(height);
        assert_eq!(d[2], POOL_DISTANCES[2]);
        assert_eq!(d[3], POOL_DISTANCES[3]);
        for i in 1..d.len() {
            assert!(d[i] > d[i - 1]);
        }
        assert!(level_distance(OCCLUSION_LEVEL) > d[OCCLUSION_LEVEL - 1]);
    }

    let nearest_end = shorter[0] * shorter[0];
    let level_at = |sq: f32| shorter.iter().filter(|&&end| end * end <= sq).count();
    assert_eq!(level_at(shadow_square_distance(0.0, nearest_end)), 1);
    assert_eq!(level_at(shadow_square_distance(25.0, nearest_end)), 1);
    assert_eq!(
        level_at(shadow_square_distance(nearest_end * 0.99, nearest_end)),
        1
    );
    assert_eq!(shadow_square_distance(nearest_end, nearest_end), nearest_end);
    assert_eq!(shadow_square_distance(25.0, 0.0), 25.0);

    let bound = 100.0 * 100.0;
    for d in [0.0_f32, 50.0, 89.0, 90.0, 100.0, 150.0] {
        assert_eq!(lod_fade(d * d, bound), 0.0);
    }
    assert!(approx(lod_fade(95.0 * 95.0, bound), 0.5, 1e-5));
    assert!(approx(lod_fade(91.0 * 91.0, bound), 0.1, 1e-5));
    assert!(approx(lod_fade(99.0 * 99.0, bound), 0.9, 1e-5));
    assert_eq!(lod_fade(1e6, f32::MAX), 0.0);
}

#[test]
fn lerp_and_classic_trees() {
    assert_eq!(lerp(0.1, 0.7, 0.3), 0.1_f32 + (0.7_f32 - 0.1_f32) * 0.3_f32);
    assert_eq!(lerp(3.0, 3.0, 0.9), 3.0);
    assert_eq!(lerp(-2.0, 6.0, 0.0), -2.0);
    assert_eq!(lerp(-2.0, 6.0, 1.0), 6.0);

    assert_eq!(
        classic_species("l61_plants/drzewo1024a"),
        Some("brzoza_brodawkowata")
    );
    assert_eq!(classic_species("l61_plants/drzewo512r"), Some("topola_wloska"));
    assert_eq!(
        classic_species("L61_Plants\\Drzewo1024K.dds"),
        Some("sosna_zwyczajna")
    );
    assert_eq!(classic_species("plants/rozi_krzew_4"), Some("mirabelka"));
    assert_eq!(classic_species("zima/plants/buk1"), Some("buk_zwyczajny"));
    assert_eq!(classic_species("zima/plants/jesion2"), Some("klon_zwyczajny"));
    assert!(matches!(
        classic_species("moje/krzaczek7"),
        Some("tarnina" | "mirabelka")
    ));
    assert!(classic_species("moje/drzewko7").is_some());
    assert_eq!(classic_species("trees/spruce_m_01"), Some("swierk_pospolity"));
    assert_eq!(
        classic_species("trees/winter/pine_m_01_winter"),
        Some("sosna_zwyczajna")
    );
    assert_eq!(classic_species("trees/birch_b_01"), Some("brzoza_brodawkowata"));
    assert!(matches!(
        classic_species("moje/rose_b_02"),
        Some("tarnina" | "mirabelka")
    ));
    assert!(classic_species("trees/sign_01").is_none());
    let broad = classic_species("trees/tree_m_01").expect("broadleaf");
    assert!(broad != "sosna_zwyczajna" && broad != "swierk_pospolity");
    for excluded in [
        "l61_plants/drzewo512dead1",
        "drzewa-las2_v2",
        "grass_l61/@18",
        "rzepak",
        "plants/nawloc",
        "plants/trava3",
    ] {
        assert!(classic_species(excluded).is_none(), "{excluded}");
    }

    let settings = PoolSettings::default();
    let birch: Vec<String> = [
        "l61_plants/drzewo1024a",
        "120.5",
        "3.0",
        "-40.25",
        "30",
        "14",
        "4",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let text = classic_tree_text("tree.inc", &birch, &settings).expect("tree text");
    assert!(text.starts_with("origin 120.5 3.0 -40.25\n"));
    assert!(text.contains("node -1 0 none model 0 0 0 "));
    assert!(text.contains(" treegenx/brzoza_brodawkowata_h"));
    assert!(text.ends_with("rotate 0 0 0\nendorigin\n"));
    let node = classic_tree_node("tree.inc", &birch, &settings).expect("node");
    assert_eq!(
        text,
        format!("origin 120.5 3.0 -40.25\nrotate 0 0 0\n{node}\nrotate 0 0 0\nendorigin\n")
    );
    assert!(classic_tree_node("grass.inc", &birch, &settings).is_none());
    let nearby = classic_tree_text("SCENERY/TreeSmall.inc", &birch, &settings).expect("small");
    assert!(nearby.contains("node 300 0 none model"));
}
