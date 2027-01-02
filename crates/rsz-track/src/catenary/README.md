# Overhead lines made by types, their current, and power lines

Newer sceneries don't give every wire of the overhead line. They say where the brackets hold the wires, which of them make a chain, and
of which type the line is; the rest follows: how the messenger hangs, the droppers, the weights which tension it, and the current. This is
that part of the original (`world/catenary_*.cpp`, `powerline_*.cpp`), without its editor. Tomaszewo is built of it: 11697
suspensions, 1041 portals, 915 anchors.
**Older wires (`node ... traction`) work as before**, in the same `Wires`.

- `entry`, `read`: the nodes `suspension`, `chain`, `gantry`, `anchor`, `earthing`, `disconnector`, `substation`, inline or in the file of a
  `catenary` directive. An entry with a fault is told and left out.
- `types`: the types of lines, their wires and tensions, and how the droppers are spread: `data/traction_tables.txt` and
  `traction_<symbol>.txt`. No installation has them yet, so RuSzyna knows nine by itself (`types.txt`: C95-C, C95-2C, C120-2C, YC120-2C,
  YwsC120-2C, YC150-2C150, 2C120-2C, KB70-C, SKB70-C). `support` has the sizes of poles, portals and brackets, from
  `traction_supports.txt` and `traction_cantilevers.txt` or by the number of the type.
- `cable`, `span`, `crossing`: how a span hangs: the messenger under the droppers, stitch wires joined over a support, two messengers,
  spacers, and the wire which keeps crossing wires together over a switch.
- `plans`, `scene`, `places`, `moor`, `strung`, `overlap`, `tension`: the chains put together: brackets which turn with the temperature, pull-offs, second nets, section
  insulators, insulated overlaps, weights by the temperature and with some of them gone, and which spans run beside each other.
- `circuit`, `factors`, `wiring`, `supply`: the direct current. `joint`: the cables between chains and to a feeder (0642, 0648, 0650, 0652).
- `shape`: the wire a pantograph follows.
- `dust`: how dust and snow lie on the poles and the fittings: the settings of `data/traction_dust.txt` (`Dust`), what a shader is given in a
  frame (`Dust::frame`), and the rails each part goes by (`Catenary::dust_rails`).
- `cantilever`, `tensioner`: the brackets and the tensioning devices put together from the parts of an installation, by its tables
  `traction_cantilevers.txt`, `traction_supports.txt` and `traction_tensioners.txt` (`Supports::read_parts`). `fitted` has them in the
  scenery: `Catenary::{fitted, fitted_gantry, fitted_anchor}` give models with their places and textures, and the cords between them.
- `solid`, `poles`, `bracket`, `look`, `ropes`: what is drawn without those tables, from afar, and where a bracket or a device can't be put
  together: shapes made in code.
- `digits`, `plates`: the plates with the numbers of the poles (`Catenary::number_plates`).
- `bypass`: the cables of disconnectors which lead to another disconnector (`to cable <disconnector>`): a line without a feeder of its own
  takes its current from the one beside it.
- `powerline`: poles with lamps, lattice towers of high voltage (`pole_lattice` of the catalogue, `family lattice` of a `powerpole`), and
  conductors, beside the railway. A span over 100 m has more points, and `span_reach` tells how much farther from its middle it is to be seen.

## How to use it

```rust
// `entries` are those of the scenery, `files` the virtual file system
let plans = Plans::read(&entries, &files, &diagnostics);
let mut faults = Vec::new();
let types = Types::read(&files, "data/", plans.types(), &mut faults);
let traction = entries.iter().filter(|entry| matches!(entry.item, Item::Traction(_))).count();
let line = Catenary::new(plans, types, Supports::read(&files, "data/"), traction, temperature, &diagnostics);

// the new wires come after the old ones, and both are found by the pantographs
let mut wires = Wires::new(entries.iter().chain(line.entries()), &diagnostics);
let resistances = Resistances::read(&files, "data/traction_power.txt");
let mut supply = Supply::new(&line, entries.iter().chain(line.entries()), resistances, &diagnostics);

// a step of the physics
wires.update(dt, &mut opened);
supply.update(dt);
let touch = wires.touch(&slide, held, true, &|wire, along| wind(wire, along) + shape.offset(wire, along));
let volts = match supply.voltage(wire, along, amperes) {
    Some(volts) => volts,                             // of a line made by types
    None => wires.voltage(wire, volts_before, amperes), // of an older one
};
supply.switch("od1", Switch::Open);                   // the event `disconnector`

// when the weather has changed
let shape = WireShape::new(&line, &Weather { temperature, ice, ice_density: 900.0 });

// what is drawn, against an origin of your choice
let poles = line.poles();                             // models with three levels, and instances
let near = line.span_shape(span, &shape, origin, Detail::Near); // tubes and clamps, to some 60 m
let afar = line.span_lines(span, &shape, origin);     // lines
let rest = line.span_rest(span, &shape, origin, Detail::Near); // what isn't in the lines: clamps, cables, insulators
// also bracket, guy_shape, fixtures (of a suspension), device_shape (of an anchor), gantry_shape, ropes

let catalog = Catalog::open(&files, "data/powerline_catalog.txt").unwrap_or_default();
let power_lines = PowerLines::new(&entries, &catalog, &diagnostics);
let stresses = power_lines.lines[0].what.stresses(temperature, 1.0);
```

`traction` nodes of older sceneries may name a type too (`type YC120-2C`): `Net { types, span, next }.hang(span)` gives their shape, with
`Wire::links` for `next`.

Shapes are triangles, counter-clockwise from outside, one `Shape` for each `Material`; `Material::look` gives colour, metalness and
gloss. A wire is copper, aluminium or bronze, and new, worn, black or tarnished.

### The current

A chain names what feeds it: a `substation`, or a `tractionpowersource` of the scenery. A line nobody feeds, nor anything joined to it, has its
nominal voltage, and nothing switches it. Otherwise the spans are resistances (contact wires and messengers side by side, and the track), and:

- the cable of an outlet goes in at its `disconnector ... to cable -`, or else at the nearest end of a span which names the substation; a
  `cabin` joins all parts which name it;
- a `tractionpowersource` feeds every part of the line which names it. One at 0 0 0 has no place: it feeds each chain of those parts where that
  is. The original feeds such a part at its end nearest to 0 0 0, so in Tomaszewo an engine 17 km away got 2100 of 3480 V and opened its main
  switch;
- chains are joined by overlaps which aren't insulated, by connectors (0642, 0648; 0650, 0652 by a feeder) and by disconnectors; a section
  insulator parts a chain;
- substations have an inner resistance and a rectifier: energy goes back only into one with `recuperation`. What the line can't take is cut
  down so that it stays under 3900 V. Where braking trains feed all the others, the original cut all of it and its substation opened its breaker;
- outlets have fast breakers. They try to close after testing the line, some times, and then stay open for longer; a partner opens with
  them. An earthed disconnector joins its second place to the rails.

A load counts in the step after it is told, as in the original. `Supply::save` and `restore` have what differs from the start.

### The wire a pantograph follows

With weights the tension is always the same, so only ice (or missing weights) lets the wire down; between two fixed anchors it gets slack in
the heat and tight in the cold, by the change of state equation. What is over the load the droppers were cut for is carried by the messenger
and the contact wires together: `drop = (q' - q H/H0) a^2 / 8 (H + Hc)`, which for missing weights is the formula of the original. `lift` tells
how far a pantograph lifts it. 10 mm of glaze let 60 m of YC120-2C down by 0.30 m.

## Compared with the original

Tests with its own cases and numbers:

- 4000 circuits drawn at random come out the same, node by node (one hash of all of them), and five runs with rectifiers, breakers and
  energy given back have the same trace of voltages, currents and states to a thousandth;
- the pieces and clamps of 10 spans, 14 files of types with everything wrong with them, and the crossings of wires agree to a tenth of a
  millimetre, as do the entries and the messages of four files of nodes;
- the change of state equation, the curves, the fixings, the lamps and the entries of power lines by its cases.

The spans of the original's own trial scene, and the width of the gaps at its supports, come out the same too (this needs `RSZ_CPP_DIR`).
With an installation: every one of the 137 poles of its `powerline_catalog.txt` which stands bare is made without a remark (131 with a
bracket, 133 with a crossarm).

100 km of double track, YC120-2C, in release on the owner's computer (`tests/measure.rs`: 3864 supports, 4048 spans, 368 anchors, 0.6 MB of
text):

| What | Time | Size |
|---|---|---|
| read and put together | 22 ms | |
| circuit made: 3692 nodes, 4060 branches | 2 ms | |
| a step of the current with 40 trains | 0.043 ms (the older way, one step: 0.009 ms) | |
| shape of the wires for a weather | 0.4 ms | |
| all wires as lines | 35 ms | 250600 lines, 8.0 MB |
| 0.12 km of the line, `Near` | 3 ms | 12552 triangles, 0.5 MB |
| 0.5 km, `Middle` | 3 ms | 20432 triangles, 0.8 MB |
| 4 km, `Far` | 5 ms | 35224 triangles, 1.8 MB |
| all 100 km, `Far` | 69 ms | 855520 triangles, 44.6 MB |

Poles are instances of one model of 0.08 MB; their triangles are counted, their memory isn't in the sizes. Looks were checked with pictures
drawn by `rsz-render` without a window: a line with overlaps and weights, and a yard with a portal, drops and power lines.

## Differences from the original

- From some 250 m on, and without the tables of an installation, brackets and devices are simpler shapes made in code: then the weights are
  as many of 27 kg as the tensions need, every device has the same measures, and the second net of a bracket is 0.4 m from the first one.
- A section behind an open disconnector has no voltage. The original goes back to its older way there, which gives it the full one.
- The wires are put together at the temperature of the start, as the simulation needs one line for all players. The brackets turn and the
  weights move with the temperature asked for (`Asked::temperature`); the wires are lengthened to the clamps of a device in the heat.
- The contact wire sags with ice and in the span to an anchor. In the original a pantograph follows straight lines.
- A lamp of a power line is drawn as a box of its size with its light; where the catalogue names a model, `power_lines::LampModels` gives that
  model and its place, and takes the box away. The window does not use it yet.

## Missing

- The models of what holds a chain in its middle, of earthings, arresters, disconnectors, insulators in the wires and the clamps of cords:
  shapes made in code stand for them.
- Low-voltage limiters and jumpers of the earthing: they hang on its holders of parts.
- Of a line taken down: the rope of the middle on the ground, and brackets which sway.
- The texture of the bars of a lattice tower (`material`), as that of the other poles; the tools which string a line from tower to tower are of
  the editor.
- The catalogue of constructions, the lengths of spans on curves and the cards of overlaps: they are of the editor. Whether a power line
  keeps clear of the ground and its poles bear it is told by `power_lines::findings`.
- The sway of brackets. The dust and the snow are numbers here; `rsz_render::dust` draws them.
- Lines on a curved body (`world.planet`).
