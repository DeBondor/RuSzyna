// SPDX-License-Identifier: MPL-2.0
//! Integration tests: rsz-model `.t3d`/`.e3d`/`.mat` round-trip, rsz-texture TGA decoding, size-limited `TreeCache`,
//! scenery resolver, classic tree replacement, flat-picture impostors, and hostile-input proptests.

use proptest::prelude::*;
use rsz_model::e3d::Precision;
use rsz_model::{LoadOptions, MaterialFile, Model};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_trees::{
    ClassicTreeOptions, ExportSettings, Form, Instance, LEAF_SHADES, LEVELS, MadeAs, Mixes, PartKind,
    Prewarmed, Season, TreeCache, TreeError, TreeLibrary, TreeMaterialKind, TreeOrigin, bark_material_text,
    branch_of, branch_sway, build_impostor, build_mesh, build_model, builtin_species_by_id,
    classic_model_tree, classic_species, classic_species_for_model, classic_tree_text, export_e3d, grow,
    is_tree, model_sway_reach, parse_species, parse_variant, read_forest_answer, replace_classic_model,
    resolve_tree_model, season_name, variant_of, write_t3d,
};
use rsz_vfs::UserDir;

#[test]
fn exported_t3d_reads_cleanly_in_rsz_model_with_userdata() {
    let oak = builtin_species_by_id("dab_szypulkowy").unwrap();
    let tree = Instance::for_age(&oak, 42, 0.5);
    let skeleton = grow(&oak, &tree);
    let levels: Vec<_> = (0..LEVELS)
        .map(|l| build_mesh(&skeleton, &oak, &tree, l as i32, 0.4, false, true))
        .collect();
    let settings = ExportSettings {
        time: Season::Autumn,
        distances: vec![200.0, 500.0, 1500.0, 3000.0],
        textured: true,
        detailed: true,
    };
    let mut t3d_text = String::new();
    write_t3d(&mut t3d_text, &levels, &oak, &settings);

    let mut files = MemoryFiles::default();
    files.insert("models/treegenx/oak_test.t3d", t3d_text);
    files.insert(
        "models/treegenx/dab_szypulkowy_bark.mat",
        bark_material_text(&oak),
    );

    let diagnostics = Diagnostics::default();
    let loaded = rsz_model::t3d::read(
        &files,
        "models/treegenx/oak_test.t3d",
        &LoadOptions::scenery(),
        &diagnostics,
    )
    .expect("rsz-model reads exported t3d");
    assert!(
        diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        diagnostics.take()
    );
    assert!(!loaded.is_empty());
    assert!(loaded.find("lod0_bark").is_some());
    assert!(
        (0..LEAF_SHADES).any(|s| loaded.find(&format!("lod0_leaves{s}_near")).is_some()),
        "expected detailed near leaves on lod0"
    );
    assert!(
        (0..LEAF_SHADES).any(|s| loaded.find(&format!("lod3_leaves{s}")).is_some()),
        "expected leaves on lod3"
    );

    // Every mesh submodel carries sway userdata and non-zero reach.
    let mut userdata_count = 0;
    for (_, sub) in loaded.iter() {
        if let Some(geom) = sub.geometry() {
            assert_eq!(geom.user_data().len(), geom.vertices().len());
            userdata_count += geom.user_data().len();
        }
    }
    assert!(userdata_count > 100);
    let reach = model_sway_reach(&loaded);
    assert!(reach > 0.2 && reach < 6.0, "reach={reach}");

    // Detailed bark `.mat` parses cleanly with rsz-model.
    let mat_diag = Diagnostics::default();
    let (_, mat_file) = MaterialFile::find(&files, "models/treegenx/", "dab_szypulkowy_bark", &mat_diag)
        .expect("read mat")
        .expect("found mat");
    assert!(mat_diag.is_empty());
    let resolved_mat = mat_file.resolve(&rsz_model::Conditions::default(), None);
    assert_eq!(resolved_mat.shader.as_deref(), Some("normalmap"));
}

#[test]
fn exported_e3d_full_and_packed_preserve_branch_sway_userdata() {
    let oak = builtin_species_by_id("dab_szypulkowy").unwrap();
    let tree = Instance::for_age(&oak, 3, 1.0);
    let skeleton = grow(&oak, &tree);
    let levels = vec![build_mesh(&skeleton, &oak, &tree, 1, 0.4, false, true)];
    let settings = ExportSettings {
        time: Season::Summer,
        distances: vec![300.0, 700.0, 1500.0, 3000.0],
        textured: true,
        detailed: true,
    };

    let direct = build_model(&levels, &oak, &settings);
    for (_, submodel) in direct.iter() {
        assert_eq!(
            submodel.diffuse,
            rsz_core::glam::Vec3::ONE,
            "{}: the colour is in its picture and counts once",
            submodel.name
        );
    }
    let diagnostics = Diagnostics::default();

    for precision in [Precision::Full, Precision::Packed] {
        let bytes = export_e3d(&levels, &oak, &settings, precision).expect("export e3d");
        let read_back =
            rsz_model::e3d::read(&bytes, "oak.e3d", &LoadOptions::scenery(), &diagnostics).expect("read e3d");
        assert_eq!(read_back.len(), direct.len());
        let mut swinging_branches = 0;
        for (_, sub) in read_back.iter() {
            if let Some(geom) = sub.geometry() {
                assert_eq!(geom.user_data().len(), geom.vertices().len());
                for &ud in geom.user_data() {
                    if branch_of(ud.w).x > 0.0 {
                        swinging_branches += 1;
                    }
                }
            }
        }
        assert!(swinging_branches > 0, "precision={precision:?}");
    }

    // Half-float round-trip check directly through rsz-model's packed `.e3d` format.
    let w_orig = 2.0 + branch_sway(0.137, 23);
    let mut sub = rsz_model::Submodel::new(
        "probe",
        rsz_model::Kind::Mesh(
            rsz_model::Geometry::new(vec![rsz_model::Vertex::default(); 3], Some(vec![0, 1, 2]))
                .unwrap()
                .with_user_data(vec![rsz_core::glam::Vec4::new(0.1, 0.02, 0.5, w_orig); 3])
                .unwrap(),
        ),
    );
    sub.surface = rsz_model::Surface::Colour;
    let mut probe = Model::default();
    probe.add(None, sub);
    let bytes = rsz_model::e3d::write(&probe, Precision::Packed).unwrap();
    let decoded = rsz_model::e3d::read(&bytes, "probe.e3d", &LoadOptions::scenery(), &diagnostics).unwrap();
    let w_kept = decoded.iter().next().unwrap().1.geometry().unwrap().user_data()[0].w;
    assert!((branch_of(w_kept).x - 0.14).abs() < 1e-4);
    assert!((branch_of(w_kept).y - branch_of(w_orig).y).abs() < 1.0 / 32.0);
}

#[test]
fn procedural_textures_decode_in_rsz_texture() {
    let resolved = resolve_tree_model(
        "treegenx/brzoza_brodawkowata_h14_o_v1",
        MadeAs {
            time: Season::Summer,
            share: 0.4,
            detailed: true,
        },
        None,
        None,
    )
    .expect("resolve")
    .expect("is tree");

    for material in resolved.materials.iter() {
        if let Some(tex) = &material.diffuse_texture {
            let tga = tex.to_tga_bytes().expect("tga bytes");
            let loaded = rsz_texture::load(&tga, Some("tga"), &rsz_texture::Options::default())
                .expect("rsz-texture decodes TGA");
            assert!(loaded.warnings.is_empty());
            assert_eq!(loaded.texture.info().width, tex.width);
            assert_eq!(loaded.texture.info().height, tex.height);
        }
        if let Some(norm) = &material.normal_texture {
            let tga = norm.to_tga_bytes().expect("normal tga bytes");
            let loaded = rsz_texture::load(&tga, Some("tga"), &rsz_texture::Options::default())
                .expect("rsz-texture decodes normal TGA");
            assert!(loaded.warnings.is_empty());
            assert_eq!(loaded.texture.info().width, norm.width);
            assert_eq!(loaded.texture.info().height, norm.height);
        }
    }
}

#[test]
fn tree_cache_hits_serves_rsz_model_and_enforces_size_limit() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let user_dir = UserDir::open(tmp.path(), &[]).expect("user dir");
    let cache = TreeCache::new(user_dir.clone(), 64 * 1024 * 1024);
    let made_as = MadeAs {
        time: Season::Spring,
        share: 0.4,
        detailed: true,
    };
    let diagnostics = Diagnostics::default();

    let first = resolve_tree_model("treegenx/mirabelka_h4_o_v1", made_as, None, Some(&cache))
        .expect("resolve")
        .expect("is tree");
    assert_eq!(first.origin, TreeOrigin::Grown);
    assert!(!first.model.is_empty());

    let second = resolve_tree_model("treegenx/mirabelka_h4_o_v1", made_as, None, Some(&cache))
        .expect("resolve cached")
        .expect("is tree");
    assert_eq!(second.origin, TreeOrigin::Cached);
    assert_eq!(second.model.len(), first.model.len());

    // Direct load through rsz_model::Model::load over UserDirFiles.
    let model_path = TreeCache::model_path(&first.species, &first.variant, made_as);
    let stem = model_path.strip_suffix(".e3d").unwrap();
    let loaded = Model::load(&cache.as_files(), stem, &LoadOptions::scenery(), &diagnostics)
        .expect("Model::load from TreeCache");
    assert_eq!(loaded.len(), first.model.len());

    // Add a second variant, then shrink the cache limit and verify eviction stays under max_bytes.
    let _ = resolve_tree_model(
        "treegenx/brzoza_brodawkowata_h14_o_v1",
        made_as,
        None,
        Some(&cache),
    )
    .expect("resolve birch")
    .expect("is tree");
    let before = cache.total_bytes().expect("total bytes");
    assert!(before > 200_000, "before={before}");

    let tiny_limit = before / 2;
    let tighter = TreeCache::new(user_dir, tiny_limit);
    let removed = tighter.tidy().expect("tidy");
    assert!(removed > 0);
    let after = tighter.total_bytes().expect("after bytes");
    assert!(after <= tiny_limit, "after={after} > limit={tiny_limit}");
}

#[test]
fn single_function_resolver_and_library_and_classic_replacement() {
    let made_as = MadeAs {
        time: Season::Summer,
        share: 0.4,
        detailed: true,
    };
    // Non-tree passes through as None.
    assert!(
        resolve_tree_model("models/budynki/stacja.e3d", made_as, None, None)
            .unwrap()
            .is_none()
    );

    // Unknown species returns TreeError::UnknownSpecies.
    assert!(matches!(
        resolve_tree_model("treegenx/baobab_h14_o_v1", made_as, None, None),
        Err(TreeError::UnknownSpecies(_))
    ));

    // Valid tree resolves mesh, materials, levels, tight bounds, and sway-widened bounds.
    let oak = resolve_tree_model("treegenx/dab_szypulkowy_h14_o_v2", made_as, None, None)
        .unwrap()
        .expect("resolved oak");
    assert_eq!(oak.levels.len(), LEVELS);
    assert!(oak.materials.iter().any(|m| m.kind == TreeMaterialKind::Bark
        && m.normal_texture.is_some()
        && m.material_text.is_some()));
    assert!(
        oak.materials
            .iter()
            .any(|m| matches!(m.kind, TreeMaterialKind::Leaves(0)) && m.two_sided && m.translucent_leaves)
    );
    assert!(oak.sway_reach > 0.1);
    assert!(oak.culled_bounds.max.y > oak.bounds.max.y);
    assert!(oak.culled_bounds.min.x < oak.bounds.min.x);

    // Custom species profile from Files overrides built-in parameters.
    let mut files = MemoryFiles::default();
    files.insert(
        "data/treegenx/custom_pine.txt",
        "id custom_pine\ngrowth whorls\ncrown cone\nleaves needle_brush\nheight 8 16\nevergreen 1\n",
    );
    let custom = resolve_tree_model("treegenx/custom_pine_h12_f_v1", made_as, Some(&files), None)
        .unwrap()
        .expect("custom species");
    assert_eq!(custom.species.id, "custom_pine");
    assert!(custom.species.evergreen);

    // TreeLibrary parallel prewarm + memoised lookup.
    let mut lib = TreeLibrary::new(made_as, None);
    let made = lib.prewarm(
        &[
            "treegenx/sosna_zwyczajna_h18_f_v1",
            "treegenx/sosna_zwyczajna_h18_f_v1",
            "treegenx/tarnina_h3_o_v2",
            "models/budynki/dom.e3d",
        ],
        None,
    );
    assert_eq!(
        made,
        Prewarmed {
            made: 2,
            failed: Vec::new(),
        }
    );
    assert_eq!(lib.len(), 2);
    assert!(!lib.is_empty());
    assert!(lib.resolve("treegenx/tarnina_h3_o_v2", None).unwrap().is_some());

    // Classic replacement: off by default, works when enabled, skips excluded/non-tree models.
    let default_opts = ClassicTreeOptions::default();
    assert!(!default_opts.enabled);
    assert!(
        replace_classic_model("tree.inc", &["l61_plants/drzewo1024a"], 14.0, 12, &default_opts).is_none()
    );

    let enabled = ClassicTreeOptions {
        enabled: true,
        ..ClassicTreeOptions::default()
    };
    let repl = replace_classic_model(
        "models/old_quad.t3d",
        &["l61_plants/drzewo1024a"],
        14.0,
        12,
        &enabled,
    )
    .expect("birch replacement");
    assert_eq!(repl.species, "brzoza_brodawkowata");
    assert!(
        resolve_tree_model(&repl.placement.model.model(), made_as, None, None)
            .unwrap()
            .is_some()
    );

    assert_eq!(
        classic_species_for_model("models/old_quad.t3d", &["textures/zima/plants/dab1.dds"]),
        Some("dab_szypulkowy")
    );
    assert!(classic_species_for_model("models/drzewa/dabrowa.e3d", &[]).is_none());
    assert!(
        classic_species_for_model("models/mixed.t3d", &["l61_plants/drzewo1024a", "textures/brick"])
            .is_none()
    );
    assert!(classic_species_for_model("models/old_quad.t3d", &["l61_plants/drzewo512dead1"]).is_none());
    assert!(classic_species_for_model("models/old_quad.t3d", &["plants/trava3"]).is_none());
    assert!(classic_species_for_model("models/dom.e3d", &["textures/brick"]).is_none());
    assert!(classic_species_for_model("treegenx/dab_szypulkowy_h14_o_v1", &[]).is_none());
}

#[test]
fn flat_picture_impostor_captures_silhouette_and_seasons() {
    let birch = builtin_species_by_id("brzoza_brodawkowata").unwrap();
    let tree = Instance {
        seed: 9,
        height: 16.0,
        grown: Form::Open,
        ..Instance::default()
    };
    let skeleton = grow(&birch, &tree);
    let summer_mesh = build_mesh(&skeleton, &birch, &tree, 2, 0.4, false, false);
    let winter_mesh = build_mesh(&skeleton, &birch, &tree, 2, 1.0, true, false);

    let summer_imp = build_impostor(&summer_mesh, &birch, Season::Summer, false, 64);
    let winter_imp = build_impostor(&winter_mesh, &birch, Season::Winter, false, 64);
    assert_eq!(summer_imp.mesh.triangles(), 4);
    assert_eq!(summer_imp.image.rgba.len(), 64 * 64 * 4);
    let opaque =
        |img: &rsz_trees::ImpostorImage| img.rgba.iter().skip(3).step_by(4).filter(|&&a| a > 0).count();
    let summer_px = opaque(&summer_imp.image);
    let winter_px = opaque(&winter_imp.image);
    assert!(summer_px > 200, "summer_px={summer_px}");
    assert!(winter_px > 10, "winter_px={winter_px}");
    assert!(
        summer_px > winter_px,
        "summer {summer_px} should cover more than bare winter {winter_px}"
    );
    assert!(summer_imp.mesh.find(PartKind::Leaves).unwrap().two_sided);
    assert_eq!(season_name(Season::Summer), "summer");
}

#[test]
#[ignore = "measures generation time per LOD and memory of a 20,000-tree forest"]
fn measure_generation_time_and_forest_memory() {
    use std::time::Instant;

    let sample_species = [
        "dab_szypulkowy",
        "sosna_zwyczajna",
        "brzoza_brodawkowata",
        "swierk_pospolity",
        "mirabelka",
    ];
    let seeds = [7_u32, 42, 2026];
    let mut skel_ns = 0_u128;
    let mut lod_ns = [0_u128; LEVELS];
    let mut imp_ns = 0_u128;
    let mut lod_tris = [0_usize; LEVELS];
    let mut count = 0_usize;

    for id in sample_species {
        let species = builtin_species_by_id(id).unwrap();
        for &seed in &seeds {
            let tree = Instance::for_age(&species, seed, 0.6);
            let t0 = Instant::now();
            let skeleton = grow(&species, &tree);
            skel_ns += t0.elapsed().as_nanos();

            let mut lod2_mesh = None;
            for level in 0..LEVELS {
                let tl = Instant::now();
                let mesh = build_mesh(&skeleton, &species, &tree, level as i32, 0.4, false, false);
                lod_ns[level] += tl.elapsed().as_nanos();
                lod_tris[level] += mesh.triangles();
                if level == 2 {
                    lod2_mesh = Some(mesh);
                }
            }
            let ti = Instant::now();
            let _imp = build_impostor(lod2_mesh.as_ref().unwrap(), &species, Season::Summer, false, 128);
            imp_ns += ti.elapsed().as_nanos();
            count += 1;
        }
    }
    let avg_ms = |ns: u128| ns as f64 / count as f64 / 1e6;
    println!(
        "Per-tree avg over {} runs (5 species x 3 seeds, pool share 0.4, plain):",
        count
    );
    println!("  skeleton: {:.2} ms", avg_ms(skel_ns));
    for level in 0..LEVELS {
        println!(
            "  LOD{}:     {:.2} ms (avg {} tris)",
            level,
            avg_ms(lod_ns[level]),
            lod_tris[level] / count
        );
    }
    println!("  impostor (128px): {:.2} ms", avg_ms(imp_ns));
    let total_4lod = skel_ns + lod_ns.iter().sum::<u128>();
    println!("  total (skeleton + LOD0..3): {:.2} ms", avg_ms(total_4lod));

    // Detailed mode timing on the same sample
    let mut det_lod0_ns = 0_u128;
    for id in sample_species {
        let species = builtin_species_by_id(id).unwrap();
        for &seed in &seeds {
            let tree = Instance::for_age(&species, seed, 0.6);
            let skeleton = grow(&species, &tree);
            let tl = Instant::now();
            let _ = build_mesh(&skeleton, &species, &tree, 0, 0.4, false, true);
            det_lod0_ns += tl.elapsed().as_nanos();
        }
    }
    println!("  LOD0 (detailed=true): {:.2} ms", avg_ms(det_lod0_ns));

    // Forest of 20,000 trees using habitat mixes + pool settings.
    const FOREST_SIZE: usize = 20_000;
    let mixes = Mixes::defaults();
    let pool = rsz_trees::PoolSettings::default();
    let settings_cycle = [
        rsz_trees::Setting::ForestMixed,
        rsz_trees::Setting::ForestConifer,
        rsz_trees::Setting::ForestBroadleaf,
        rsz_trees::Setting::Trackside,
        rsz_trees::Setting::Open,
    ];
    let forms_cycle = [Form::Forest, Form::Forest, Form::Edge, Form::Open];
    let mut placements = Vec::with_capacity(FOREST_SIZE);
    let mut names: Vec<String> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for i in 0..FOREST_SIZE {
        let seed = (i as u32).wrapping_mul(2_654_435_761).wrapping_add(17);
        let setting = settings_cycle[i % settings_cycle.len()];
        let form = forms_cycle[i % forms_cycle.len()];
        let height = 3.0 + ((seed >> 16) % 270) as f32 * 0.1;
        let sp = rsz_trees::choose_from(setting, &mixes, height, seed);
        let placed = rsz_trees::place(&sp, height, form, seed ^ 0x9e37_79b9, &pool);
        let model_name = placed.model.model();
        if seen.insert(model_name.clone()) {
            names.push(model_name);
        }
        placements.push(placed);
    }

    let made_as = MadeAs {
        time: Season::Summer,
        share: pool.share,
        detailed: false,
    };
    let mut lib = TreeLibrary::new(made_as, None);
    let name_refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let t_pre = Instant::now();
    let pre = lib.prewarm(&name_refs, None);
    let pre_s = t_pre.elapsed().as_secs_f64();

    let mut total_verts = 0_usize;
    let mut total_indices = 0_usize;
    let mut total_submodels = 0_usize;
    let mut mat_bytes = 0_usize;
    let mut seen_mats = std::collections::HashSet::new();
    for tree in lib.trees() {
        for (_, sub) in tree.model.iter() {
            total_submodels += 1;
            if let Some(geom) = sub.geometry() {
                total_verts += geom.vertices().len();
                total_indices += geom.indices().len();
            }
        }
        let ptr = std::sync::Arc::as_ptr(&tree.materials) as usize;
        if seen_mats.insert(ptr) {
            for m in tree.materials.iter() {
                if let Some(img) = &m.diffuse_texture {
                    mat_bytes += img.rgb.len();
                }
                if let Some(img) = &m.normal_texture {
                    mat_bytes += img.rgb.len();
                }
            }
        }
    }

    // CPU bytes inside TreeLibrary (Model vertices + user_data + indices + shared textures) + 20,000 placements.
    let model_vertex_bytes = total_verts
        * (std::mem::size_of::<rsz_model::Vertex>() + std::mem::size_of::<rsz_core::glam::Vec4>());
    let model_index_bytes = total_indices * std::mem::size_of::<u32>();
    let placement_bytes = placements.len() * std::mem::size_of::<rsz_trees::Placement>()
        + placements
            .iter()
            .map(|p| p.model.species.capacity())
            .sum::<usize>();
    // Compact per-instance render data: 4x3 f32 transform + u32 variant + 16B metadata = 64B (or 128B rsz-render Record)
    let gpu_vertex_bytes = total_verts * (32 + 16) + total_indices * 4; // 32B GpuVertex + 16B sway vec4 + 4B index
    let gpu_texture_bytes = seen_mats.len() * (256 * 256 * 4 * 5); // 5 RGBA8 textures (bark, twig, 3 leaf atlases) w/o mips; ~1.33x with mips
    let gpu_instance_bytes = FOREST_SIZE * 128;

    println!(
        "Forest of {FOREST_SIZE} trees: {} unique variants across {} species, prewarmed in {:.2} s (failed={})",
        pre.made,
        seen_mats.len(),
        pre_s,
        pre.failed.len()
    );
    println!(
        "  Geometry: {} submodels, {} verts, {} tris",
        total_submodels,
        total_verts,
        total_indices / 3
    );
    println!(
        "  CPU memory: models {:.2} MiB (verts+sway {:.2} + indices {:.2}) + textures {:.2} MiB + placements {:.2} MiB = {:.2} MiB total",
        (model_vertex_bytes + model_index_bytes) as f64 / (1024.0 * 1024.0),
        model_vertex_bytes as f64 / (1024.0 * 1024.0),
        model_index_bytes as f64 / (1024.0 * 1024.0),
        mat_bytes as f64 / (1024.0 * 1024.0),
        placement_bytes as f64 / (1024.0 * 1024.0),
        (model_vertex_bytes + model_index_bytes + mat_bytes + placement_bytes) as f64 / (1024.0 * 1024.0),
    );
    println!(
        "  Est. GPU memory: geometry {:.2} MiB + RGBA8 textures {:.2} MiB (with mips {:.2} MiB) + 20k instances {:.2} MiB = {:.2} MiB",
        gpu_vertex_bytes as f64 / (1024.0 * 1024.0),
        gpu_texture_bytes as f64 / (1024.0 * 1024.0),
        gpu_texture_bytes as f64 * 1.333 / (1024.0 * 1024.0),
        gpu_instance_bytes as f64 / (1024.0 * 1024.0),
        (gpu_vertex_bytes as f64 + gpu_texture_bytes as f64 * 1.333 + gpu_instance_bytes as f64)
            / (1024.0 * 1024.0),
    );
}

proptest! {
    #[test]
    fn parsers_never_panic_on_garbage(input in ".*") {
        let _ = parse_species(&input);
        let _ = Mixes::read(&input);
        let _ = parse_variant(&input);
        let _ = read_forest_answer(&input);
        let _ = classic_species(&input);
        let _ = variant_of(&input, "models/");
        let _ = is_tree(&input);
        let params: Vec<String> = input.split_whitespace().map(str::to_owned).collect();
        let _ = classic_tree_text(&input, &params, &rsz_trees::PoolSettings::default());
        let _ = resolve_tree_model(&input, MadeAs::default(), None, None);
    }
}

/// As tall as the crossed pictures of the two models were, with a variant picked by the place.
#[test]
fn a_flat_tree_placed_as_a_model_is_grown_as_tall_as_it_was() {
    let pool = rsz_trees::PoolSettings::default();
    let tree =
        |model: &str, texture: &str, scale: f32, at| classic_model_tree(model, texture, scale, at, &pool);
    let birch = "L61_plants\\drzewo1024a.dds";
    for (model, scale, height) in [
        ("tree.t3d", 1.0, 14.9054_f32),
        ("models/tree", 0.5, 7.4527),
        ("Tree_small.t3d", 2.0, 10.08984),
    ] {
        let placed = tree(model, birch, scale, [10.0, -20.0]).expect("a tree");
        assert_eq!(placed.model.species, "brzoza_brodawkowata");
        let tall = placed.model.height as f32 * placed.scale.y;
        assert!((tall - height).abs() < 0.01, "{model}: {tall} for {height}");
    }
    assert_eq!(
        tree("tree.t3d", birch, 1.0, [10.001, -20.0]),
        tree("tree.t3d", birch, 1.0, [10.0, -20.001])
    );
    let places = (0..20).map(|at| {
        tree("tree.t3d", birch, 1.0, [f64::from(at), 0.0])
            .expect("a tree")
            .yaw
            .to_bits()
    });
    assert!(places.collect::<std::collections::HashSet<_>>().len() > 10);
    for (model, texture, scale) in [
        ("tree2.t3d", birch, 1.0),
        ("drzewa/tree.t3d", birch, 1.0),
        ("tree.t3d", "plants/trava3", 1.0),
        ("tree.t3d", birch, 0.0),
        ("tree.t3d", birch, f32::NAN),
    ] {
        assert_eq!(tree(model, texture, scale, [0.0, 0.0]), None, "{model} {texture}");
    }
}
