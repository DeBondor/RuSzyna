# nature

What grows and what it grows on: fields of grass and crops, ground of heights with painted layers, trees which sway, tracks which pass
into each other. The mathematics is ported from MaSzyna (the heads of the files say from where); every pattern is made by numbers in the
shaders, and there is no picture in it. The parts:

| File | What it does |
| --- | --- |
| `tiles.rs` | `GroundTile`, `Ground`: squares of the ground as plain data, checked, made on any thread |
| `kinds.rs` | `GrassKind`, `Season`, how far each kind is drawn |
| `classic.rs` | grass for old sceneries of plain triangles, and for their crossed pictures of grass |
| `cache.rs`, `shelf.rs` | the squares on the card; the textures of their materials side by side in arrays |
| `relief.rs`, `ground.wgsl` | draws the ground |
| `far.rs`, `far.wgsl` | the ground beyond that, up to the horizon |
| `sowing.rs`, `meadow.rs`, `sow.wgsl`, `blade.wgsl` | which plants to look at, sowing and drawing them |
| `press.rs`, `press.wgsl` | grass bent by trains, wheels and feet |
| `wind.rs`, `gust.wgsl`, `surface.wgsl` | gusts, swaying trees; with `Weather::gusts` the field is that of the simulation, and what falls goes faster in a gust too |
| `tracks.rs`, `surface.wgsl` | a track passing into its neighbours |

## Ground of heights

`rsz-scenery` reads the squares; the application hands them over once and names them again in every frame:

```rust
fn ground_of(map: &Heightmap, tile: &Tile, layers: &[GroundLayer]) -> Result<Ground, BadGround> {
    let (corner, step) = (tile.key.corner(), tile.spacing());
    // the heights around the square, so that the light doesn't break at its edge
    let beyond = |x: i64, z: i64| map.height(corner + DVec2::new(x as f64, z as f64) * step);
    let mut ground = Ground::new(TILE, tile.cells, &tile.heights, &beyond)?;
    let layers: Vec<GroundLayer> = tile.layers.iter().map(|&number| layers[number as usize]).collect();
    ground = match &tile.paint {
        Some(paint) => ground.painted(layers, paint.side, &paint.weights)?,
        None => ground.covered(layers[0]),
    };
    if let Some(holes) = &tile.holes {
        ground = ground.cut(holes.side, &holes.mask)?;
    }
    if let Some(grass) = &tile.grass {
        ground = ground.grown(grass.kinds.clone(), grass.side, &grass.density)?;
    }
    Ok(ground)
}

let frame = Frame { nature: NatureInput { tiles: &tiles, kinds: &kinds, ..NatureInput::default() }, ..frame };
```

- `version` of a square changes with its content, or it is not sent again. New squares go to the card 8 MB a frame, the nearest first; a
  frame with `cut` takes all.
- There are no meshes: the vertex shader takes the heights out of a picture, and a level of detail is another list of indices. Between
  two levels the points slide from the finer to the coarser mesh by their distance, so nothing jumps and neighbours meet at their edges.
  The light comes from a picture of all normals, whatever the mesh. Skirts hide what is left between squares of different spacing.
- Up to eight materials on a square, with normals and gloss, or occlusion, roughness and metal; 128 in a scenery.
- `Ground::keep_away` takes the grass off tracks and roads, thinning out towards them.

### Up to the horizon

`FarTile` is a mesh of ground made by the application (`rsz_scenery::far`), with up to eight materials painted over it and 32 parts. In every frame
`NatureInput::far` names all tiles which are to stay on the card, `shown` the parts of each to draw. There is no far plane to move: the depth is
reversed and its far plane lies in infinity, so a place 100 km away takes nothing from the precision of what is near. Parts in `under` lie beneath near
ground: their depth is that of a place 1.4 times as far, so near ground always hides them, however the two heights differ, and they show only
through its gaps. Far ground takes fog, the light of the sun and the shade of clouds like all ground; it casts no shadow. The pipelines are made
when the first tile comes.

## Grass and crops

A compute pass looks at the plants of every patch of 8 m near the camera, works out each one once, leaves out what is not seen, and
sorts the rest into lists for blades of three, two and one segments, for ears and for heads of cards. The same plants stand at the
same places in every frame. Farther away there are fewer and wider ones, the last of them growing in, so none pops up; where they end the
ground has already taken their colour (`far_grass`). They are lit like everything else, with the sun shining through them.

`Pusher` is a box: feet and wheels with `weight` 1 press the grass down, and it gets up within half a minute; a train with `weight` 0
bends what stands beside it with the air it drags along, the more the faster.

## Old sceneries

Nothing in them says where grass grows, so it goes by the names of the textures (`ClassicGrass::of_material`), as an option of the
application: without the squares nothing is drawn.

```rust
for square in ClassicSquare::near(place, settings.nature.grass_reach as f64) {      // 64 m wide each
    // on another thread, once: the level triangles around it. `grass` is the number of the kind, or `None` for roads, yards and the tops
    // of platforms, also those of models: they keep the grass under them away. Tracks and roads as strips.
    let ground = square.ground(&triangles, &strips);
}
// a kind for each texture, which takes the colour of the texture itself: no edge is seen where the blades end
let kind = GrassKind { ground: Some(material), ..ClassicGrass::Green.kind() };
```

In winter, when the textures show snow, the application leaves the squares out. `clump_of` finds the crossed pictures of grass among
triangles and `Clumps` makes grass of them; the application then draws the pictures only from the reach of the blades on (`MaterialDesc::beyond_blades`: each triangle fades in by its distance;
the original cuts them into shapes of 16 m).

## Trees

`MaterialDesc::swaying` makes a material sway, by the height over the origin of the model; everything on the tree needs it, the trunk with
`flutter: 0.0`, and its still parts have to be joined. `is_tree` tells trees by the names of models. Shadows, early depth and movement go
with it.

**Generated trees** (`rsz-trees`, `src/trees.rs`) sway by their corners, as in the original: how far each bends and flutters, its phase,
and the swing of its branch. `PreparedModel::tree` takes these out of the `user_data` of the model, 8 bytes for a corner, into a buffer of
their own (`SwayStore`, binding 15), so the corners and the shaders of everything else are as they were; `MaterialDesc::on_generated_tree`
makes a material for them. The model says itself which of its levels casts the shadow (`NatureSettings::tree_shadow_levels`: near by the
second one), and the map of what keeps snow and rain off always has the third, unless the tree is bare. In that of dark places
(`lamps::DarkPlaces`) they are not: light comes through a crown, and taken for a roof, as in the original, it made the trunk below it
black by day. With `NatureSettings::tree_level_fade` two levels are there at once near a bound and each pixel shows one of them. Each tree
has a shade of its own by its place, on the leaves in more detail.

## Tracks

A track passes into its neighbours where `rsz-track` says so: the material of its ballast gets a number with `MaterialDesc::passing`, and
`TrackPassing` tells what is at its ends in the same frame, made by hand or from the values of `Ballast::passing` with
`TrackPassing::of_values`. The nearest 64 are drawn so. Colour and normals pass; between two materials with `Features::PBR` the roughness and
the occlusion too, which lie in the free channels of the normals. Not taken over: the metal of the neighbour (ballast has none) and a parallax of its
own for it.

## Settings and what they cost

`NatureSettings::of` has a value for each level of quality. At Low there are no blades: the ground shows its grass alone, and trees still
sway, which costs next to nothing. What is off is not made at all, and trees and tracks without the bits in their materials cost one
comparison.

Milliseconds of the card (Radeon RX 9070 XT, Vulkan) at 1920x1080, in a frame with the effects of the whole crate, from the height of
a standing person between a meadow and a field of wheat, 144 squares of 125 x 125 cells with three materials around, a train passing
and wind; medians, while other programs ran. The first column is what the ground costs more than one flat plate in its place.

| Quality | Ground of heights | Grass and crops on it | Of it sowing |
| --- | --- | --- | --- |
| Low | 0.1 | 0.3 (no blades: the look from afar) | |
| Medium | 0.3 | 0.5 | 0.11 |
| High | 0.4 | 0.8 | 0.15 |
| Ultra | 1.4, of it 0.9 for shadows | 2.1 | 0.37 |

A square of 125 x 125 cells with 251 x 251 samples of four materials and of grass takes about 0.8 MB on the card. The textures of the
materials take 7 MB each at Medium and High, 2 MB at Low and 29 MB at Ultra. For blades and stalks 72 bytes each are kept.

`cargo test -p rsz-render --test nature` checks pictures by numbers. The ignored tests of the same file draw pictures to look at into
`RSZ_RENDER_PICTURES`, measure the times above, and draw the terrains of an installation.

## Differences from the original

- Plants are worked out once a frame by a compute pass, not again for each corner, and only those which are seen.
- When more plants would be drawn than `grass_blades`, they thin out nearer to the camera. In the original those past a limit were missing.
- The ground takes over as many leaves as the blades lose with the distance, and the ground among blades lies in their shade. The original
  mixed the colour in only where the blades end.
- Meshes slide from one level to the next. The original changed them at once behind skirts.
- Trees of any origin sway, by the height of a corner. The original swayed only trees it had generated, by numbers in their corners.
- Grass is pressed down and bent by what passes. The original had nothing of the kind.
- On old ground the blades take the colour of the texture they stand on, not fixed colours by its name.
- Where two tracks pass into each other the place of each pixel decides, not numbers in the corners.
- Plants which are models of the scenery are in shades by their place with `NatureSettings::plant_shade`, off as in the original. There it is a
  part of `gfx.grass.light`, here on its own, and never in a cab, whose walls have the same shader.

## Missing

- **Who calls it.** `rsz-app` does not hand anything over yet: squares of heights, old ground gathered around the camera, which materials
  are on trees, passings of ballast, pushers.
- Far land beyond the squares that are given. A square may be of any size, so coarse ones of some kilometres would do; nobody makes them.
- Butterflies and flies over the meadow.
- Only the first three neighbours' colours and normals pass into a track; its gloss and holes stay its own.
- Shadows of blades fall only near the camera and only at Ultra. The ground casts none from lamps.
- The most a tree sways is not added to the ball it is left out by, so a crown at the very edge of the picture may be missing in a storm.
- Not seen on Metal (the shaders are written for it in the tests), nor measured on integrated graphics.
