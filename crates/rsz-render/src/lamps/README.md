# Lamps

What the light of lamps does: glare, shadows of all lamps, dark tunnels and halls, light which goes from wall to wall in a cab, the
torch, and the lamps of old sceneries. Shaders: `src/shaders/lamps`. Tests: `tests/lamps.rs`, `tests.rs` here.

```rust
let meter = LightMeter::default();                         // kept by the application
let frame = Frame {
    lamps: &[Lamp::torch(eye, rotation), cab_lamp],        // `shadows: true` for those which cast them
    lamp_effects: LampEffectInput {
        cab: Some(CabSpace { transform, low, high }),      // the cab the player sits in, in the frame of its model
        still_version,                                     // another number when the scenery changed
        meter: Some(&meter),
    },
    ..frame
};
meter.ask(&[middle_of_a_vehicle]);
let dimmed = 1.0 - meter.light(0).whole();                 // some frames later: headlights in a tunnel by day

LampRules::default().apply(&mut model);                    // to a model of a scenery, before PreparedModel::new
```

The settings are `Settings::lamp_effects`.

| | Low | Medium | High | Ultra |
| --- | --- | --- | --- | --- |
| Lamps with shadows at a time, side of a map | none | 4, 256 | 8, 512 | 16, 512 |
| within, maps drawn in a frame at most | | 60 m, 6 | 100 m, 12 | 150 m, 24 |
| Glare which fades | no | yes | yes | yes |
| Dark places | no | 96 m, by 1 m | 192 m, by 1 m | 192 m, by 0.5 m |
| Light in the cab, side of the picture | no | 64 | 128 | 256 |

## How it works

- **Shadows** (`shadows.rs`). Each of the most important lamps has six maps, one for each side of a cube, or a single one when its cone is
  narrower than 44 degrees to each side. What stands still (the `Scenery`) is drawn once and kept; what moves is drawn over a copy of that every few
  frames, and only when there is something. The maps of a lamp in the cab lie in the frame of the cab, so they stay right however the train
  goes. Lamps are known from frame to frame by their places: one which is in the same place for two frames stands still. Lamps with
  beams get the renderer's own maps first (`Settings::lamp_shadows`); those over that number get one of these.
- **Glare** (`glare.rs`). The card asks the depth at 16 places of the lens of each lamp, and the whole glare is as strong as the share that is
  seen, up within 0.12 s and down within 0.6 s.
- **Dark places** (`darkness.rs`). The scenery around the camera is seen from above in tiles: the highest surface, and the lowest one which
  faces down. From these the card works out the share of the sky a place sees, over and under what stands there. Trees and other things
  with holes let the light through.
- **Cab** (`cab.rs`). Every few frames the cab is drawn from its middle into a cube, lit by its lamps and the sun. That light lights it once more,
  and smooth things mirror the picture.
- **Look** (`look.rs`, `Settings::look`). The eye of who sits in a cab by day (`LampEffectInput::daylight`) opens wider; a covered sky and rain
  leave the picture darker; small things may be left out of the maps of the sun.
- **Pictures** (`pictures.rs`). The face of the moon and the light of the headlights are two layers of one texture. The application gives those
  of an installation (`Renderer::set_light_pictures`), else they come from formulas. `LampShape::Headlights` is all the lamps of an end as one: the
  picture says where each of them shines.
- The air in tunnels and halls gets the light the dark places let in: `sky_volume` takes the pictures and `dark_at.wgsl` (`fog_dark`).
- **Rules** (`rules.rs`) for scenery models: glowing points named `lamp` light the ground, narrow cones of lamps over the ground get 60
  degrees to each side without changing their glare, and painted light goes where a real lamp takes its place. On the installation they
  change 325 of 3874 models: 409 points, 73 lights, 1620 painted sheets.

## Differences from the original

- The dark places are worked out on the card, from what it draws, and everywhere: the original does it by default only around tracks with the
  flag of a tunnel. All 900 texels its test writes down (4 suns, 225 each) have the same heights and shares here. Not taken over: the
  height over the tops from which the sun shines, since the maps of the shadows reach farther than these.
- Under a ceiling a high sun is held back. The original lets it in, as its first step already is over a thin roof; there and here the maps of
  the shadows hide that, but the meter would tell it wrong.
- A place at the foot of a wall goes by the texels beside the wall. The original leaves a row of light dots there.
- The sun in the light of the cab goes by the maps of its shadows, not by where the last picture had windows.
- What is closer to the lamp of a model than 0.6 m casts no shadow: the original leaves out the model of the lamp, which is not known here.

## Changes outside of this folder

- `shadows.rs`: `Casts` and `ShadowMap::casts`, so that a map takes only what stands still, what moves, or what is inside.
- `collect.rs`: heeds it, and keeps the materials of what goes into maps of the inside.
- `lights.rs`, `light.wgsl`: the options of light points of models which were read but not used: no shadows (`cone[2]` is -2), and the soft
  falloff (a negative radius).
- `surface.wgsl`: what lies before the near plane of the map of a lamp casts no shadow; it was pressed onto the plane and hid all.
- `renderer/gather.rs`: lamps this effect has maps for get none of the renderer.

## Cost

Milliseconds of the card at 1920x1080 on a Radeon RX 9070 XT (Vulkan), in a station made in code with 25 lamps, 12 signals, a hall and a cab
around the camera (`what_the_lamps_cost`, three runs):

| | Shadows of lamps | Dark places | Light in the cab | Scene, more by | Frame, more by |
| --- | --- | --- | --- | --- | --- |
| Low | | | | nothing | nothing |
| Medium | 0.02 | 0.03 to 0.06 | 0.04 to 0.10 | 0.05 to 0.08 | 0.15 to 0.26 of 1.2 |
| High | 0.04 | 0.04 to 0.05 | 0.12 to 0.18 | 0.17 to 0.20 | 0.37 to 0.44 of 1.6 |
| Ultra | 0.08 | 0.09 to 0.17 | 0.18 to 0.48 | 0.32 to 0.36 | 0.06 to 0.30 of 2.9 |

Whole frames vary by about 0.3 ms from run to run, for others used the card too; the parts are surer than the last column.

The pipelines of the scene take longer to make with the functions of this effect in them. With DirectX 12 a renderer at Low took 8.0 s, with the
lamps 11.4 s and with the windscreen in place of them 10.5 s, once each, while others were building. With Vulkan the first one took 1.9 s and the one
with the windscreen 2.2 s; after that the driver remembers them.

What the processor spends was not measured.

## Missing

- Contact shadows, and rays for shadows (later by the plan).
- Models of old sceneries whose painted light is all they have get no lamp.
- The dark places know nothing of vehicles: no train darkens the place under it.
- Lamps which move and shine all around (coaches passing by) cast no shadows, but those in the cab do.
- More than 32 places for the meter.
- Flying insects around lamps.
