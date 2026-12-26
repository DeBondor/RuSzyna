# rsz-walk

People on foot. Somebody walks over a platform, steps through an open door into a coach which leans in a curve at 160 km/h,
goes through the gangway into the next one, sits down, gets up, and jumps off. This crate knows nothing of windows, keys or
networks: it takes keys as numbers and gives back where people are.

- **The step.** `step(walker, input, dt, world, crowd, id, body)` is a pure function in `f64`: the same input gives the same
  bits. A person always lives in the frame of what they stand on (`rsz_core::Frame`), so a coach at 160 km/h is as steady as
  one at a stop. Slopes, steps of 0.35 m, ceilings to duck under, tight places passed sideways, edges up to 1.15 m and ladders
  to climb, doors which push whoever stands in them out of the way, vehicles which push or strike.
- **The world.** `WalkWorld` holds the ground as chunks of triangles which come and go, and the vehicles with their motion,
  doors and couplings.
- **The builder.** `build_vehicle` makes a `VehicleWalk` out of the raw triangles of the models of a vehicle, which were never
  meant for walking: floors, walls, doors, gangways, seats, ladders, what can be reached, and invisible walls where the models
  have holes. A `*.walk.toml` corrects it.
- **The others.** `People` moves everybody and keeps them from walking through each other, `Crowd` is where they are.
- **The network.** `WalkState` is 11 to 26 bytes. `Predictor` runs the player's own person ahead of the host, `Checker` is what
  the host believes a player, `Remote` shows the others smoothly, and `Animator` turns their states into what a figure needs to
  walk instead of glide.

## Use

```
use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId, WalkerId};
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::Surface;
use rsz_walk::*;
use std::collections::BTreeMap;
use std::sync::Arc;

// the ground: a square of 40 m, and a wagon which stands on it
let points = [[-20.0, 0.0, -20.0], [20.0, 0.0, -20.0], [20.0, 0.0, 20.0], [-20.0, 0.0, 20.0]];
let mut world = WalkWorld::new();
let chunk = GroundChunk::from_indexed(DVec3::ZERO, &points, &[0, 1, 2, 0, 2, 3], Surface::Floor);
world.add_chunk(1, Arc::new(chunk));

let config = WalkConfig::parse("wagon.walk.toml", "version = 1").unwrap();
let deck = [[-1.4, 0.3, -6.0], [1.4, 0.3, -6.0], [1.4, 0.3, 6.0], [-1.4, 0.3, 6.0]];
let parts = [RawPart {
    name: "deck",
    role: PartRole::Exterior,
    points: &deck,
    indices: &[0, 1, 2, 0, 2, 3],
}];
let (wagon, report) = build_vehicle(&parts, &VehicleHints::default(), &config);
assert!(report.notes.is_empty());
world.add_vehicle(VehicleId(1), Arc::new(wagon), VehicleMotion::at(rsz_core::Pose::IDENTITY));

// somebody walks up to it and onto it
let me = WalkerId(1);
let mut people = People::new(Body::default());
people.insert(me, Walker::new(Frame::World, DVec3::new(0.0, 0.0, -9.0), 0.0, &Body::default()));
let keys = BTreeMap::from([(me, WalkInput { forward: 1.0, ..WalkInput::default() })]);
for _ in 0..300 {
    // every tick: world.set_motion(..), world.set_side_doors(..), then
    for (_who, _event) in people.step(&keys, 1.0 / 60.0, &world) {}
}
let walker = people.get(me).unwrap();
assert_eq!(walker.frame, Frame::Vehicle(VehicleId(1)));
let camera = walker.eyes_in_world(&world).unwrap();
assert!((camera.position.y - 1.93).abs() < 0.01);
```

The frame of a vehicle has `x` to its left, `y` up and `z` to its front, in metres.

## `<name>.walk.toml`

It lies beside the `.mmd` it is for. Whatever stands in it wins over every guess, and only `version` must be there. Lengths are
in metres and places are in the frame of the vehicle. `RSZ_WALK_VEHICLE=folder/name` with the test `real` shows what the
builder made of a vehicle, with `RSZ_WALK_BOX=x,y,z,x,y,z` which submodels are in a box.

A pattern is the name of a submodel; `*` stands for anything and case doesn't matter. Without `/` it matches a submodel and
all below it, with `/` the whole path of names from the root.

```toml
version = 1
# "manual" guesses no doors, gangways, passages, seats or ladders. "auto" is what is used without this line.
mode = "auto"

# single guesses can be turned off; all are on
[guess]
doors = true
gangways = true
passages = false     # doors made where a thin wall parts two rooms
seats = true         # the benches of passengers, and that of the assistant opposite the driver
ladders = true
barriers = true      # invisible walls where the floor of a room ends

# what submodels are: `ignore` wins over `walls`, `walls` over `floors`
[surfaces]
floors = ["podloga*"]
walls = ["szafa*"]
ignore = ["kwiatek", "zaslonka*"]

# a floor the model lacks: 3 or 4 corners
[[floor]]
corners = [[-1, 1.2, 10.5], [1, 1.2, 10.5], [1, 1.2, 11.5], [-1, 1.2, 11.5]]

# an invisible wall; `height` is 2 when it isn't given
[[wall]]
from = [-1.4, 1.2, 3]
to = [-0.4, 1.2, 3]
height = 2

# a box in which everything of the models is cut away
[[hole]]
min = [-0.4, 1.25, 9.3]
max = [0.4, 3.2, 9.5]

# A door needs `submodels`, its leaves, or `position`, the middle of the threshold.
# `kind`: "side" moves with the doors of the vehicle, "manual" is opened by hand, "interior" is between rooms.
# `facing`: "left", "right", "front" or "rear", guessed when missing. `leaf`: "both", "forward" or "backward".
[[door]]
name = "front left"
kind = "side"
submodels = ["door01", "door02"]
leaf = "both"

[[door]]
kind = "interior"
position = [0, 1.2, 8]
facing = "front"
width = 0.7
height = 2

# the way into the next vehicle; an end which is listed isn't guessed
[[gangway]]
end = "rear"
position = [0, 1.2, -12]
width = 0.8
height = 2

# A seat at `position`, the place on the floor under the person, or one for each of `submodels`.
# `facing` in degrees: 0 to the front, 90 to the left. `eye` and `cushion` are above the floor.
[[seat]]
name = "driver"
position = [-0.6, 1.3, 11]
facing = 0
eye = 1.35
cushion = 0.55
driver = 1           # the number of the cab

# from the feet on the lowest rung to where one stands above it; closed while its door is, when it has one
[[ladder]]
name = "steps"
bottom = [1.7, 0.2, 11]
top = [1, 1.2, 11]
door = "front left"
```

## Checked on real vehicles

`cargo test --release -p rsz-walk --test real -- --ignored --nocapture` with `RSZ_MASZYNA_DIR` set builds the first three
vehicles of the plan, and one or two of every folder whose `.mmd` names an interior. Then somebody is sent on foot from one
end of the longest room to the other while the vehicle does 160 km/h and leans. On 2026-12-23, without any `*.walk.toml`:

| Vehicle | Triangles, before and after | Built in | Floor of the rooms | In one piece | Walked |
|---|---|---|---|---|---|
| coach 111A | 68 207, 36 871 | 0.8 s | 40.2 m2 | 100 % | 100 % of 23.8 m |
| multiple unit 31WE, first car | 249 882, 112 473 | 1.4 s | 18.7 m2 | 89 % | 100 % of 18.1 m |
| locomotive 303E | 292 971, 150 713 | 1.6 s | 15.1 m2 | 100 % | 100 % of 11.6 m |

Of 111 vehicles 103 could be read by the small reader of the test: 89 with rooms, 12 with only a cab, 2 to stand on from outside.
Of the 89, 83 were walked from end to end, 67 have more than 90 % of their floor in one piece, and 63 have both. The slowest
took 1.8 s to build, 0.9 s on average, with all processors busy. The result can be kept: `VehicleWalk` goes through serde.

A step of 200 people in and beside a train takes 4.3 to 4.8 ms on average and 6 to 9.5 ms at worst, on one thread, with
everybody walking all the time and mostly against something.

## Missing

- **Vehicles which need a hand.** Six of the 89 above aren't walked to the end by a person who follows the grid blindly, and 22
  have parts of their floor which nobody reaches: compartments behind furniture, engine rooms full of pipes, upper floors. The
  guesses can also be wrong the other way: a thin wall before a cupboard with machines gets a door. All of that is what
  `*.walk.toml` is for, and none has been written yet.
- **Eight vehicles** of the survey weren't read, because their `.mmd` uses parameters like `(p1)` or names a missing file. That is
  the business of `rsz-vehicle-def`; the test has only a small reader of its own.
- **Doors between rooms never stop anybody.** They swing out of the way (`Crowd::interior_door`), and can't be shut or locked.
- **The body is a stack of two upright cylinders with a ball below**, not a capsule: it slides along walls the same way, but
  a shoulder doesn't glide under a slanted ceiling, the person ducks. Without the climbing key a step may be 0.37 m, where the
  plan has 0.45 m; whatever is higher, up to 1.15 m, is climbed.
- **Falling hurts nobody.** `WalkEvent::Landed` and `Struck` tell the speed, and what comes of it is for the caller.
- **The host believes** a person on a ladder, sitting down or getting over an edge without looking for walls, and one in the
  reach of a door which is half open. Speed and reach are always checked.
- **Nobody finds a way by themselves.** `WalkGrid` has all that is needed to look for one, but passengers who walk to a seat or
  out of a train are for a later part.
- **Vehicles are rigid**: the joints of an articulated one, a turning seat, or a floor which tilts don't move here.
- **No sound, no pictures**: `Avatar` says how a figure stands and steps, and the figures themselves don't exist yet.
