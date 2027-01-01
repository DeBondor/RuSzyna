# Windscreen

What is on the glass of a cab: drops which land, flow together, run down and are driven by the wind of the speed, wipers, mist, snow, frost,
dirt and breath, seen from inside and from outside. Shaders: `src/shaders/windscreen`. Tests: `tests/windscreen.rs`, `tests.rs` here.

```rust
// once, when the cab is loaded. Glass is what has a material made for windscreens, or a name of glass
let wet = desc.features.has(Features::WIPED) || is_glass(submodel);
let desc = if wet { desc.with_weather() } else { desc };
let panes = Panes::find(&model, |_, submodel| glass_of(submodel));      // Some(Glass { mask }) for each piece of glass
let skins = split_glass(&mut body);                                      // the windows of the body, which wear its livery

// in each frame
windscreen: WindscreenInput {
    cab: Some(WetCab {
        velocity, temperature, shelter, dirt, frost, breath,
        wipers: [Some(0.4), Some(0.4), None, None],                      // for panes with a picture of their field
        blades: &[Blade { from, to }],                                   // for the others: `Blade::of` a submodel
        ..WetCab::new(transform, &panes)
    }),
},
```

The settings are `Settings::windscreen`. Without `water`, at Low, on cards which take too few textures, and on the glass of all other
vehicles there are plain drops which stand (`plain.wgsl`).

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Drops at a time | plain ones | 12 288 | 24 576 | 49 152 |
| Texels a metre, if all panes find room | | 600 | 1000 | 1300 |

## How it works

- **Panes** (`panes.rs`). The triangles of the glass are put together into up to 16 panes, each with a frame of its own in metres. So the water
  doesn't need texture coordinates made for it. Any surface with `Features::WIPED` near a pane shows its water, by its place.
- **Drops** (`water.wgsl`, `drops.wgsl`). Each is held by the line it touches the glass at, pulled by its weight and the air, follows wetted paths, leaves
  droplets behind, flows into larger ones and is taken along by the blades. The card moves them and draws them into a picture of the tilt
  of the water.
- **Cover** (`cover.wgsl`), in cells of some millimetres: mist, snow with the water it melts into, frost, dirt. Snow slides off in slabs.
- **The glass** (`surface.wgsl`) shows what is behind it through all of that: drops turn it upside down, mist blurs it. The cab itself is never pulled into a
  drop. The patterns of snow and frost are made in code.

## Differences from the original

- The original keeps the water in the coordinates of the texture and needs materials made for it, of which the installation has a few. Here
  any cab works; seen on seven of them, among them one of the EN57 without any such material.
- The air pulls four times as hard as in its simulation, as its drawn rain has it.
- Upright glass gets rain in still air too, by eddies as strong as the original has them for snow.
- Snow comes evenly instead of flake by flake; the lumps are in the pattern. So little comes in one picture that the snow is kept in
  whole floats and nothing of it is dropped while more falls; else there would be none with many pictures a second.
- Mist, frost, dirt and breath are our own.

## Cost

Milliseconds of the card at 1920x1080 on a Radeon RX 9070 XT (Vulkan) in the worst case: the glass fills the picture, it pours, wipers and train go
(`what_the_windscreen_costs`, three runs). Without a cab in the frame only the copies of the picture and the depth are left, 0.15 ms and less.

| | Together | of it the water itself | the picture without the effect |
| --- | --- | --- | --- |
| Medium | 0.53 to 0.58 | 0.15 | 1.8 to 2.0 |
| High | 0.56 to 0.60 | 0.25 | 2.4 to 2.5 |
| Ultra | 0.72 to 0.74 | 0.39 to 0.41 | 2.8 to 3.0 |

What the processor spends was not measured.

## Missing

- Insects are a mesh of the application before the glass (`rsz-app`, `stage/effects/glass.rs`), not a part of the shader: the grease of one does
  not blur what is behind it. Materials with `bugs_windscreen` get the water like the others.
- Only one cab at a time has water that runs.
- Water doesn't go from one pane to the next, and a bent pane is as flat as its plane for the weight and the air.
- Drops show the opaque things behind them, not wires, smoke or rain.
- `shelter`, `dirt`, `frost` and `breath` are for the application to work out.
- The wind of a train at 120 km/h moves little water on upright glass, such as that of the EN57.
