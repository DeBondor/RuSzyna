# rsz-model

The 3D models of MaSzyna as plain data. Binary `.e3d` and text `.t3d` files become a `Model`: a tree of submodels with transforms,
triangles, lights, stars, materials, skins, visibility distances and animations. The `.ng3d` files (EU07M) of its development
version become the same, with bones, clips and channels beside it. `.mat` files become a `MaterialFile`, which gives a `Material`
for a season and a weather. It is a port of `model/Model3d.cpp`, `model/material.cpp`, `model/eu07m/`, `model/skinning.cpp` and
`model/clip.cpp`. It draws nothing, keeps nothing, and opens files only through `rsz_text::Files`.

```rust
let diagnostics = Diagnostics::default();
// the .e3d if there is one, else the .t3d
let model = Model::load(&files, "models/pole", &LoadOptions::scenery(), &diagnostics)?;

// a vehicle: the submodels its .mmd file animates have to be named as it is loaded
let moves = |name: &str| animated_names.contains(name);
let vehicle = Model::load(&files, "dynamic/pkp/x/body", &LoadOptions::vehicle(&moves), &diagnostics)?;

// submodels are found by their names, in any case and in the order of the original
let wheel = vehicle.find("wheel1").ok_or("no wheel")?;
let transforms = vehicle.pose(&surroundings, |id| match id == wheel {
    true => Motion::Rotate { axis: Vec3::X, degrees: 30.0 },
    false => Motion::None,                       // clocks, wind and the like move on their own
});

// the triangles in the frame of the model, with the names: floors, collisions, sizes
for part in vehicle.parts(|submodel| submodel.visible && submodel.drawn_at(0.0)) {
    floor.add(part.name(), part.surface(), &part.positions(), part.geometry.indices());
}

// materials
if let MaterialName::File(name) = material_name("tex\\wall.dds")
    && let Some((path, file)) = MaterialFile::find(&files, "dynamic/pkp/x/", &name, &diagnostics)?
{
    let material = file.resolve(&conditions, Some(&mut rng));
}
```

- **The table.** Submodels are known by `SubmodelId`, a place in a table in the order of drawing; a parent comes before what hangs
  on it. `pose()` and `rest_transforms()` give one matrix for each place.
- **Motions** are functions of their parameters: `Animation::degrees`, `Motion::apply`, `digital_clock_motion`, `counter_motion`,
  `billboard`. A submodel which neither is `animated` nor has a transform doesn't move whatever is asked of it, as in the
  original: that is why a vehicle names its moving parts when it is loaded.
- **Passes.** `Passes::BySkin` and `Passes::ByMaterial` depend on the alpha channel of a texture, which is known to the crate
  that loads textures: `Passes::resolve` takes it.
- **Supports seen from far.** `Model::assign_level_distances_with(path, true)` is `gfx.catenary.far_supports` of the original: poles,
  gantries and beams change their level of detail twice as far away and are seen up to 2000 m. `Model::load` takes it from `LoadOptions::far_supports`, off unless the player wants it.
- **Simplified models.** With `LoadOptions::simplify` (`gfx.models.simplify` of the original over 0, off by default) the meshes of `.e3d` and `.t3d`
  files with 64 triangles or more get up to four simplified levels (`Geometry::levels`), 5 mm, 2, 8 and 32 cm from the full one at most
  (`simplify`, by `meshopt-pure`, a port of meshoptimizer to Rust). Meshes with `user_data` and `.ng3d` models, those with bones among them, get none.
- **Writing.** `e3d::write` makes files the original's format describes, in full or packed precision, for tools and tests.
- **Hostile files.** All references are checked to be in the file, submodels to make a tree, and submodels which share vertices may
  not add up to more than four times what the file has. A binary model is refused at the first such fault. A text model and a
  material are read on after a fault, which is reported with its line.

## Bones, clips and `.ng3d`

`Rigged::load` takes the place of `Model::load` wherever things may move by clips. It reads the `.ng3d` file if there is one, and
otherwise gives what `Model::load` gives, with an empty rig.

```rust
let rigged = Rigged::load(&files, "models/crane", &LoadOptions::scenery(), &diagnostics)?;
let Rigged { model, rig, components, .. } = &rigged;     // shared by all cranes

let mut animator = Animator::default();                  // one for each crane: plain data, to be saved and sent
animator.begin(rig, now);                                // the clips which play on their own
animator.play(rig, "lift", now, Play { fade: 0.3, ..Play::default() });
animator.set_channel(rig, "hook", 0.7);

pose.reset();
animator.apply(rig, now, &mut pose);
let transforms = model.pose(&surroundings, |id| pose.motion(id));
for (mesh, skin) in &rig.skins {
    let palette = rig.skeletons[skin.skeleton].palette(*mesh, &transforms);   // `Mat4`s for the graphics card
}
for happened in animator.events(rig, before, now) {}     // markers (a foot comes down), a round, the end of a clip
```

- **`rig`** is one system for the models of the original and for characters of our own. Its documentation says how to make a
  character from code, how masks and weights let clips play at once, and what the vertex shader does. An `Animator` goes by the
  time it is given alone, so a server and its clients come to the same pose.
- **`eu07m`** is the format. `Contents::read` has all its tables as they are, for tools, and `Contents::faults` says what is wrong
  with them. `ReadOptions` leaves out the vertices (`streams`), for a program which reads them later, and the check of the hash.
  `Store` is the file `geometry.ng3p`, in which the models of a folder keep geometry they share; `Rigged::load` opens it when a
  model asks for it.
- **Components** say what the parts of a model are for: lamps, sockets, collisions, springs, variants, properties and the like.
  They come as `Rigged::components` with their submodels. `Rigged::shown` says which submodels are seen by the variants and the lamps,
  by the channels of an `Animator` or by what was chosen (`Choices`), and `Rigged::apply_springs` moves springs and pendulums in a
  `Pose`. The original reads these and does nothing with them, so what they do here follows the format alone.
- **Details** (`Rig::details`): the size of each submodel and of the whole, the coarser shapes (`Details::shapes_of`), and the vertices
  with a name.
- **Markers.** The format has no moments with a name. We keep them as properties `clip.<clip>.<marker>` of the whole model, which
  the original passes over.

## Where it differs from the C++

- A broken binary model is dropped as a whole and the text one is tried, which the error says.
- A submodel of a text file which breaks off (too few numbers) is kept as an empty group and the reading goes on at the next
  `Parent:`. The original took the words of the next ones for its numbers.
- Transforms with a last number other than 1 are divided by it, as OpenGL did when drawing. Transforms of binary submodels
  whose flags don't say they have one are ignored, as the original does, but with a warning.
- Tangents of binary models which are no numbers, and normals which are none or have no sensible length, are put right as they are
  read. The original hands them on as they are.
- A triangle which is both flat and longer than 1 km took the triangle before it away too. It no longer does.
- `Skins::find` splits a name by `|` itself and doesn't load anything.
- `.ng3d`: every primitive of the finest level of detail is there, where the original draws only the first of a mesh. Clips can be
  mixed; the original lets the last one started win at once. A model whose nodes share so much that they come to many times what is
  in the file is refused, as is an `.e3d` whose submodels share long names until they have 64 MiB of them. A broken file gives way to the `.e3d` or `.t3d` beside it, which is reported.

Kept, for content may rely on it: the order in which names are found; the later submodels of a text file are drawn first; the `Light_On` and
`_on` parts start hidden, by different rules for vehicles and scenery; hour hands which jump go at half their pace; one `}` too many
ends a `.mat` file, and `}texture1:` in one word doesn't close a block.

## Checks on an installation

`cargo test --release -p rsz-model --test installation -- --ignored --nocapture --test-threads 1` with `RSZ_MASZYNA_DIR` set reads
all files in parallel and lists every kind of message. The last run, in about 20 s with the files in the cache of the system:

| files | read | refused |
|---|---|---|
| 9564 `.e3d`, 19.8 GB, 299,634 submodels, 274.7 million triangles | all, and the same again when written and read back | 0 |
| 215 `.t3d` | 214 | 1: `models/siec_trakcyjna_ph/stb1.t3d` includes a file which isn't where it says |
| 10,028 `.mat` | 10,012 | 16: 13 are empty files, 3 have nothing but comments |

Told, but no reason to refuse: 4136 binary models have tangents which aren't numbers, 3 have a submodel with senseless normals
(`dynamic/pkp/bhp_v1/bhp-*_passengers.e3d`), 962 scale submodels by their transforms. In the materials there are 7 keys which aren't
known (misspelt, mostly) and 4 sets without their closing bracket.

Of 70 text models with a binary one beside them, 61 give the same triangles and normals as the binary one the original made. The other 9
binary files were exported anew: other normals in 7, rounded sizes in 2.

## Checks against the C++

There are no `.ng3d` files to test with, so the tests write their own, and MaSzyna's code judges both sides.
`tests/cpp/build.sh` builds `model.exe` of `model/eu07m/`, `model/skinning.cpp` and `model/clip.cpp` as they are in `RSZ_CPP_DIR`;
nothing of it is needed for the other tests.

```sh
sh crates/rsz-model/tests/cpp/build.sh        # says where the program is
RSZ_MODEL_REFERENCE=.../model.exe cargo test -p rsz-model --test eu07m -- --include-ignored --nocapture
```

| the last run, 6 s | result |
|---|---|
| nine models, each packed in five ways | MaSzyna's code reads all 45 files; the 180 it writes of them are read here, with the same content |
| the same with their geometry in a store | 17 blocks, read by both sides from the store of the other |
| 4000 files with bytes changed or cut off | 1067 can still be read, and both sides agree on every one of them |
| clips and skins at 24 times each | 403,200 numbers of moved vertices, the largest difference is 3.3e-6 |

## Missing

- Drawing bent meshes, the vertices of lamps (`Rigged::light_vertices`) and the coarser levels of detail is of the renderer. `rsz-app` calls
  `Rigged::shown`, `apply_springs` and `Details::shapes_of` where it draws models; the original reads all three and does nothing by them. Chains, sockets, collisions and emitters are given, and nothing here acts by them.
- Making `.ng3d` files (`eu07m_convert.cpp`, `eu07m_pack.cpp`). The writer of the tests is for tests.
- `convertmodels`: transforms worked into the vertices, the extra root ("banana") for vehicles, saving the `.e3d` made of a `.t3d`
  as the game runs. By default the original does the first two for no model.
- Writing text models, and turning a binary model into a text one (`model/e3dtext.cpp`, `t3dwriter`). Two-sided leaves and the
  sway of the trees of TreeGenX belong with those trees.
- The states of the lamps of a model in the scenery, the texts on its displays over time, and events which move its submodels:
  `Model` has only the names, the letters and the motions.
- The copies of materials made by the renderer: matte, tinted, and blended for tracks. Where a shader has its named textures and
  parameters, and what it does without them, is known only to the crate with the shaders.
- Points and lines, which no file of the installation has: such submodels become empty groups, with a warning.
