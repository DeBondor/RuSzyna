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
| `meadow.rs`, `sow.wgsl`, `blade.wgsl` | sows and draws the plants |
| `press.rs`, `press.wgsl` | grass bent by trains, wheels and feet |
| `wind.rs`, `gust.wgsl`, `surface.wgsl` | gusts, swaying trees |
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
triangles and `Clumps` makes grass of them; the application then draws the pictures only from the reach of the blades on.

## Trees

`MaterialDesc::swaying` makes a material sway, by the height over the origin of the model; everything on the tree needs it, the trunk with
`flutter: 0.0`, and its still parts have to be joined. `is_tree` tells trees by the names of models. Shadows, early depth and movement go
with it.

## Tracks

A track passes into its neighbours where `rsz-track` says so: the material of its ballast gets a number with `MaterialDesc::passing`, and
`TrackPassing` tells what is at its ends in the same frame, made by hand or from the values of `Ballast::passing` with
`TrackPassing::of_values`. The nearest 64 are drawn so.
