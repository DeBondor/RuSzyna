# rsz-trees

Procedural 3D trees and shrubs (TreeGenX): built-in and custom species profiles, skeletons, four levels of detail plus an optional
crossed-quad impostor, procedural bark/twig/leaf textures and bark normal maps, seasonal phenology, habitat species mixes,
height-class variant pools, classic flat-tree recognition and replacement, per-vertex wind sway, `.t3d`/`.e3d` export, and a
size-bounded disk cache.

Ported from MaSzyna (`world/trees/*`, `model/TreeGenXModels.*`, `world/windgust.h`, and the shader contracts of
`shaders/vk14/{tree_sway.glsl,mat_leaves.frag}`). Nothing here draws.

```rust
use rsz_trees::{MadeAs, TreeLibrary, resolve_tree_model};

// Single scenery model name -> mesh, materials, LODs, tight and sway-widened bounds.
let tree = resolve_tree_model("treegenx/dab_szypulkowy_h14_o_v2", MadeAs::default(), None, None)?
    .expect("valid TreeGenX variant");
assert_eq!(tree.levels.len(), rsz_trees::LEVELS);

// For a full scenery: prewarm all referenced variants in parallel and share species materials.
let mut library = TreeLibrary::new(MadeAs::default(), None);
let prewarmed = library.prewarm(&["treegenx/sosna_zwyczajna_h18_f_v1"], None);
assert_eq!(prewarmed.made, 1);
# Ok::<(), rsz_trees::TreeError>(())
```

## What is here

- **Species (`builtin`, `species`):** 15 built-in European tree and shrub species (`builtin_species`) plus text profiles read from
  `data/treegenx/<id>.txt` (`parse_species`, `species_named_in_files`, `species_named_in_dir`) with clamping, line-numbered
  warnings, and hostile-input bounds.
- **Growth and geometry (`math`, `skeleton`, `mesh`, `impostor`):** deterministic PCG32 and polynomial `sine`/`cosine` matching
  `world/trees/treemath.h` bit for bit on every compiler and platform; space-colonisation and conifer-whorl skeletons (`grow`)
  with height, age (`Instance::for_age`), form (`Open`, `Edge`, `Forest`), vitality, pollarding, trim height, and up to 48 wind
  bones; 4 LOD meshes (`build_mesh`) with bark tubes, crown-shaded leaves, optional near-field species-outlined leaves
  (`treegenx.detail`), twig haze, blossoms, and fruits; plus a software-rasterised crossed-quad flat-picture impostor
  (`build_impostor`) for beyond LOD 3.
- **Textures and export (`texture`, `export`):** seamlessly tiling bark and twig RGB textures (`bark_image`), tangent-space bark
  normal maps (`bark_normals`), 2×2 seasonal leaf atlases (`leaf_atlas`), 24-bit TGA encoding (`write_tga`), seasonal appearance
  (`look_of`), byte-exact `.t3d` export (`write_t3d`), `.mat` bark normalmap export (`bark_material_text`), and direct
  `rsz-model` / binary `.e3d` export (`build_model`, `export_e3d`).
- **Habitat, pool, and classic replacement (`habitat`, `pool`, `classic`):** forest-inventory answer parsing
  (`read_forest_answer`), 9 landscape settings and species mixes (`Mixes`, `choose`, `choose_from`), geometric height classes and
  deterministic placement (`PoolSettings`, `place`, `variant_distances`, `shadow_square_distance`, `lod_fade`, `OCCLUSION_LEVEL`),
  per-session resolver (`SessionModels`), `TreeOptions` (`treegenx.*`), classic tree include rewriting (`classic_species`,
  `classic_tree_node`, `classic_tree_text`, and `is_classic_include` with `classic_placement` for a loader which places the tree
  itself), and model/material replacement (`classic_species_for_model`, `replace_classic_model`,
  off by default).
- **Scenery resolution and disk cache (`resolve`, `cache`):** single-function scenery model resolver (`resolve_tree_model`),
  parallel scenery library (`TreeLibrary`), and a size-bounded cache in a player `rsz_vfs::UserDir` (`TreeCache`,
  `DEFAULT_MAX_BYTES = 256 MiB`) storing `.e3d`, `.tga`, and `.mat` files with oldest-first eviction (`tidy`) and `rsz_text::Files`
  access (`UserDirFiles`).
- **The trees of one loading (`stock`):** `TreeStock::new` makes every variant named by a scenery on all cores, once and into the
  cache, and says what it did (`StockReport`); afterwards `tree`, `radius` and `materials_of` give them one at a time, so the
  triangles of a forest are never in memory together. Without a cache they stay in memory.
- **Wind sway (`sway`):** per-vertex sway userdata (`sway_of`, `branch_sway`, `branch_of`), CPU evaluation matching
  `tree_sway.glsl` (`sway_shift`, `sway_reach`, `model_sway_reach`), shared 256 m gust field (`wind_gust`, `wind_gust_carried`),
  and detailed leaf marker/tint (`tree_leaf`, `tree_tint`), using `rsz_core::math` for all transcendental calls.

## Reference comparison against C++

`tests/reference.rs` checks every built-in species (all 15), 3 seeds each, all 4 LODs (full, pool+detailed, bare), all 4 seasons
in plain and detailed `.t3d` export, bark/twig/normal/leaf textures at 256 and 60 px, 102 classic tree textures, habitat mixes,
height classes, placements, and wind sway against `tests/reference/cpp.txt` — bit for bit for all generated geometry, textures,
and `.t3d` text, and within `3e-6` for the trigonometric wind sum.

To regenerate `tests/reference/cpp.txt` from the MaSzyna C++ sources (`$REF`, outside this repository), compile
`tests/reference/reference.cpp` together with `$REF/world/trees/*.cpp` using C++20 and GLM, and run:

```sh
g++ -std=c++20 -O2 -I"$REF" -I"$GLM" \
    crates/rsz-trees/tests/reference/reference.cpp \
    "$REF"/world/trees/*.cpp -o reference.exe
for id in $(./reference.exe); do ./reference.exe "$id"; done > crates/rsz-trees/tests/reference/cpp.txt
./reference.exe rest >> crates/rsz-trees/tests/reference/cpp.txt
```

One thing differs on purpose: in the models made for the game (`build_model`) a part with a picture has a white colour, for the picture
holds the colour already. The original multiplies the two, and its crowns go black. The `.t3d` text is as the original writes it.

## Speed and memory

Measured on the repository's default test profile (`opt-level = 1` for workspace crates, `opt-level = 2` for dependencies) via
`cargo test -p rsz-trees --test integration measure_generation_time_and_forest_memory -- --ignored --nocapture`:

- Per-tree average (5 species × 3 seeds, `share = 0.4`, plain): skeleton `38.2 ms`, LOD 0 `2.95 ms` (20,221 tris; `4.60 ms`
  detailed), LOD 1 `0.77 ms` (4,233 tris), LOD 2 `0.38 ms` (795 tris), LOD 3 `0.28 ms` (237 tris), 128 px impostor `0.85 ms`;
  total skeleton + LOD 0..3 `42.6 ms`.
- Forest of 20,000 trees (852 distinct variants across 12 species, 3 growth forms, heights 3–30 m): prewarmed in `3.67 s`;
  `1,298.6 MiB` CPU (`1,286.0 MiB` variant models, `11.25 MiB` shared textures, `1.36 MiB` placements) and estimated `1,025 MiB`
  GPU (`~350–440 MiB` for a typical ~290-variant scenery pool; CPU `Model`s are dropped after GPU upload).

## Missing

- **Standalone `eu07_treegen` CLI (`tools/treegen/treegen.cpp`):** not ported as a separate binary (see `docs/PARITY.md`); every
  library function it uses (`builtin_species`, `parse_species`, `grow`, `build_mesh`, `write_t3d`) is present here.
- **Impostor integration:** `build_impostor` generates the crossed-quad mesh and RGBA picture, but `ResolvedTree` and
  `rsz-render` do not switch to it beyond LOD 3; neither does the original.
