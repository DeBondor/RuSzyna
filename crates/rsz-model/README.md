# rsz-model

The 3D models of MaSzyna as plain data. Binary `.e3d` and text `.t3d` files become a `Model`: a tree of submodels with transforms,
triangles, lights, stars, materials, skins, visibility distances and animations. `.mat` files become a `MaterialFile`, which
gives a `Material` for a season and a weather. It is a port of `model/Model3d.cpp` and `model/material.cpp`. It draws
nothing, keeps nothing, and opens files only through `rsz_text::Files`.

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
- **Writing.** `e3d::write` makes files the original's format describes, in full or packed precision, for tools and tests.
- **Hostile files.** All references are checked to be in the file, submodels to make a tree, and submodels which share vertices may
  not add up to more than four times what the file has. A binary model is refused at the first such fault. A text model and a
  material are read on after a fault, which is reported with its line.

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

## Missing

- The newer formats of the original: `.ng3d` (EU07M), with its clips and skinning, and the models streamed from it.
- `convertmodels`: transforms worked into the vertices, the extra root ("banana") for vehicles, saving the `.e3d` made of a `.t3d`
  as the game runs. By default the original does the first two for no model.
- Writing text models, and turning a binary model into a text one (`model/e3dtext.cpp`, `t3dwriter`). Two-sided leaves and the
  sway of the trees of TreeGenX belong with those trees.
- The states of the lamps of a model in the scenery, the texts on its displays over time, and events which move its submodels:
  `Model` has only the names, the letters and the motions.
- The copies of materials made by the renderer: matte, tinted, and blended for tracks. Where a shader has its named textures and
  parameters, and what it does without them, is known only to the crate with the shaders.
- Points and lines, which no file of the installation has: such submodels become empty groups, with a warning.
