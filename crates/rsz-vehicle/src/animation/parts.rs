// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/mmd.cpp (models:), vehicle/dynamic/animations.cpp, vehicle/dynamic/neighbours.cpp (ABuBogies), vehicle/dynamic/visual.cpp (ABuLittleUpdate), vehicle/dynamic/lifecycle.cpp (Init)
//! The moving parts of a vehicle: which submodels they are, and how they stand for its state.

use rsz_core::glam::Vec3;
use rsz_core::{ByEnd, End};
use rsz_model::{Model, Motion, SubmodelId};
use rsz_physics::cab::wipers;
use rsz_physics::diesel::steam::{RodPlaces, rod_places};
use rsz_physics::types::{BySide, Side};
use rsz_physics::{VehicleDefinition, VehicleState};
use rsz_vehicle_def::fiz::DoorKind;
use rsz_vehicle_def::mmd::{Models, SlottedLever, WheelKind};
use serde::{Deserialize, Serialize};

use super::doors::{WingMotion, WingPose, side_of};
use super::mirrors::{self, Mirror};
use super::pantograph::{Arms, Clip, Elements, Measures};
use super::wheels::{WheelAngles, slotted_lever_angle};

/// The most parts of a kind: a definition may ask for any number.
const MOST_PARTS: i32 = 256;

/// The motion of the parts which the physics has no state for.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Moves {
    /// The wheels.
    pub wheels: WheelAngles,
    /// The mirrors of each side.
    pub mirrors: BySide<Mirror>,
    /// The arms of each pantograph.
    pub pantographs: Vec<Arms>,
    /// How far each bogie is turned under the body \[deg\].
    pub bogies: ByEnd<f32>,
}

/// Which leaf of a door a part is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Piece {
    /// The wing, or the smaller one of a folding door.
    Wing,
    /// The larger wing of a folding door, which hangs on the smaller one.
    Larger,
    /// The step of a folding door, which hangs on its larger wing.
    FoldingStep,
    /// The step of its own under a door.
    Step,
}

/// A rod of a steam engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rod {
    Piston,
    Connecting,
    Link,
    Eccentric,
    Coupling,
}

/// What moves a part.
#[derive(Clone, Debug, PartialEq)]
enum Mover {
    Wheel(WheelKind),
    Lever(Box<SlottedLever>, WheelKind),
    Rod {
        side: Side,
        rod: Rod,
    },
    Pendulum(f64),
    Wing {
        number: usize,
        motion: WingMotion,
        piece: Piece,
    },
    Step {
        number: usize,
    },
    Mirror {
        side: Side,
        end: End,
    },
    Wiper {
        number: usize,
        blade: bool,
    },
    Arm {
        pantograph: usize,
        element: usize,
    },
    Bogie(End),
    Buffer(End),
}

/// A submodel which moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// Its name in the model of the vehicle.
    pub name: String,
    /// Which one it is, if the model was at hand.
    pub submodel: Option<SubmodelId>,
    mover: Mover,
}

impl Part {
    /// The door the part belongs to, by its number from 1 on, the odd ones on the left; and which leaf of it this is.
    pub fn door(&self) -> Option<(usize, Side, Piece)> {
        match self.mover {
            Mover::Wing { number, piece, .. } => Some((number, side_of(number), piece)),
            Mover::Step { number } => Some((number, side_of(number), Piece::Step)),
            _ => None,
        }
    }

    /// Whether a submodel of the same name in the simple interior moves with it: the inside of the door wings.
    pub fn moves_interior(&self) -> bool {
        matches!(self.mover, Mover::Wing { .. })
    }
}

/// The moving parts of a vehicle.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parts {
    parts: Vec<Part>,
    /// The measures of each pantograph.
    pub pantographs: Vec<Measures>,
    /// Where the rods of a steam engine are in the model, with the right crank ahead. None without any which move.
    rods: Option<Box<[RodPlaces; 2]>>,
    /// The wipers the model has, for [`rsz_physics::cab::state::WiperState::fit`].
    pub wipers: usize,
    /// Names the definition gives and the model doesn't have; reported once. Those of a series which ends early are left out,
    /// many definitions count more doors than a model has.
    pub missing: Vec<String>,
}

/// Finds the parts; without a model at hand every name the definition gives is taken to be there.
struct Finder<'m> {
    model: Option<&'m Model>,
    found: Parts,
}

impl Finder<'_> {
    fn find(&self, name: &str) -> Option<Option<SubmodelId>> {
        match self.model {
            Some(model) => model.find(name).map(Some),
            None => Some(None),
        }
    }

    fn add(&mut self, name: String, mover: Mover) -> Option<SubmodelId> {
        let submodel = self.find(&name)?;
        self.found.parts.push(Part {
            name,
            submodel,
            mover,
        });
        submodel
    }

    /// A part which hangs on another one: the first below it. It is known only from the model.
    fn add_child(&mut self, parent: Option<SubmodelId>, mover: Mover) -> Option<SubmodelId> {
        let model = self.model?;
        let child = *model.get(parent?)?.children().first()?;
        let name = model.get(child)?.name.clone();
        self.found.parts.push(Part {
            name,
            submodel: Some(child),
            mover,
        });
        Some(child)
    }

    /// The parts of a series: `<prefix>1` and on.
    fn series(&mut self, prefix: Option<&String>, count: i32, mover: impl Fn(usize) -> Mover) {
        let Some(prefix) = prefix else { return };
        for number in 1..=numbers(count) {
            self.add(format!("{prefix}{number}"), mover(number));
        }
    }
}

fn numbers(count: i32) -> usize {
    count.clamp(0, MOST_PARTS) as usize
}

impl Parts {
    /// Finds the parts of a vehicle: from the `models:` of its `.mmd`, its definition, and the model if there is one.
    pub fn find(models: &Models, definition: &VehicleDefinition, model: Option<&Model>) -> Self {
        let count = &models.animations;
        let mut finder = Finder {
            model,
            found: Self::default(),
        };
        let kind = |axle: usize| {
            models
                .wheel_kinds
                .get(axle)
                .copied()
                .unwrap_or(WheelKind::Driving)
        };
        finder.series(models.wheels.as_ref(), count.wheels, |number| {
            Mover::Wheel(kind(number - 1))
        });
        for lever in &models.slotted_levers {
            let axle = usize::try_from(lever.axle).unwrap_or(0);
            if finder.find(&lever.name).is_none() {
                finder.found.missing.push(lever.name.clone());
            }
            finder.add(
                lever.name.clone(),
                Mover::Lever(Box::new(lever.clone()), kind(axle)),
            );
        }
        if count.levers != 0 {
            finder.series(models.pendulums.as_ref(), 4, |_| {
                Mover::Pendulum(models.pendulum_amplitude)
            });
        }
        finder.rods(models, definition);
        finder.doors(models, definition);
        finder.mirrors(models);
        finder.wipers(models);
        finder.pantographs(models, definition);
        // these have fixed names
        finder.bogies();
        for end in End::BOTH {
            for side in ["left", "right"] {
                finder.add(format!("buffer_{side}0{}", end.index() + 1), Mover::Buffer(end));
            }
        }
        finder.found
    }

    /// All parts.
    pub fn all(&self) -> &[Part] {
        &self.parts
    }

    /// The parts at rest, the pantographs folded.
    pub fn at_rest(&self) -> Moves {
        Moves {
            pantographs: self.pantographs.iter().map(Measures::folded).collect(),
            ..Moves::default()
        }
    }

    /// How each part stands, on top of its place in the model.
    pub fn motions<'s>(
        &'s self,
        definition: &'s VehicleDefinition,
        state: &'s VehicleState,
        moves: &'s Moves,
    ) -> impl Iterator<Item = (&'s Part, Motion)> {
        // a pantograph shown by a clip has no arms to turn
        let arms: Vec<Option<[Motion; 5]>> = self
            .pantographs
            .iter()
            .zip(&moves.pantographs)
            .map(|(measures, arms)| measures.clip.is_none().then(|| arms.motions(measures)))
            .collect();
        let rods = self.rods.as_deref().and_then(|rest| {
            let now = rod_places(definition, state.traction.crank_angle)?;
            Some([0, 1].map(|side| (rest[side], now[side])))
        });
        self.parts.iter().map(move |part| {
            let motion = motion(part, definition, state, moves, &arms, rods.as_ref());
            (part, motion)
        })
    }

    /// Only the clips the model has show pantographs: one whose clip isn't there keeps its arms.
    pub fn keep_clips(&mut self, is_there: impl Fn(&str) -> bool) {
        for measures in &mut self.pantographs {
            measures.clip.take_if(|clip| !is_there(&clip.name));
        }
    }

    /// The clips of the model which show pantographs, and how far along each is, 0 to 1.
    pub fn clips<'s>(&'s self, moves: &'s Moves) -> impl Iterator<Item = (&'s str, f32)> {
        self.pantographs
            .iter()
            .zip(&moves.pantographs)
            .filter_map(|(measures, arms)| {
                Some((measures.clip.as_ref()?.name.as_str(), arms.clip_share(measures)?))
            })
    }
}

impl Finder<'_> {
    /// The rods of a steam engine whose figures are known: without them nobody knows how they move.
    fn rods(&mut self, models: &Models, definition: &VehicleDefinition) {
        let Some(rest) = rod_places(definition, 0.0) else {
            return;
        };
        let names = &models.steam_rods;
        let before = self.found.parts.len();
        for (prefix, rod) in [
            (&names.pistons, Rod::Piston),
            (&names.connecting, Rod::Connecting),
            (&names.links, Rod::Link),
            (&names.eccentric, Rod::Eccentric),
            (&names.coupling, Rod::Coupling),
        ] {
            self.series(prefix.as_ref(), 2, |number| Mover::Rod {
                side: side_of(number),
                rod,
            });
        }
        if self.found.parts.len() > before {
            self.found.rods = Some(Box::new(rest));
        }
    }

    fn doors(&mut self, models: &Models, definition: &VehicleDefinition) {
        if let Some(prefix) = &models.doors {
            for number in 1..=numbers(models.animations.doors) {
                let motion = WingMotion::of(number, &definition.fiz.doors, &models.door_wings);
                let of = |piece| Mover::Wing {
                    number,
                    motion,
                    piece,
                };
                let wing = self.add(format!("{prefix}{number}"), of(Piece::Wing));
                if motion.kind == DoorKind::Fold {
                    let larger = self.add_child(wing, of(Piece::Larger));
                    self.add_child(larger, of(Piece::FoldingStep));
                }
            }
        }
        self.series(
            models.door_steps.as_ref(),
            models.animations.door_steps,
            |number| Mover::Step { number },
        );
    }

    fn mirrors(&mut self, models: &Models) {
        let Some(prefix) = &models.mirrors else { return };
        let places = self.model.map(Model::rest_transforms).unwrap_or_default();
        for number in 1..=numbers(models.animations.mirrors) {
            let name = format!("{prefix}{number}");
            let side = mirrors::side_of(number);
            // those of the first cab come first, where no model tells
            let mut end = if number <= 2 { End::Front } else { End::Rear };
            if let Some(Some(submodel)) = self.find(&name) {
                let ahead = places
                    .get(submodel.index())
                    .is_some_and(|place| place.w_axis.z > 0.0);
                end = if ahead { End::Front } else { End::Rear };
            }
            self.add(name, Mover::Mirror { side, end });
        }
    }

    fn wipers(&mut self, models: &Models) {
        self.found.wipers = models.wipers.len().min(MOST_PARTS as usize);
        for (number, wiper) in models.wipers.iter().take(MOST_PARTS as usize).enumerate() {
            for (name, blade) in [
                (&wiper.arm, false),
                (&wiper.second_arm, false),
                (&wiper.blade, true),
            ] {
                if let Some(name) = name {
                    self.add(name.clone(), Mover::Wiper { number, blade });
                }
            }
        }
    }

    fn pantographs(&mut self, models: &Models, definition: &VehicleDefinition) {
        let Some(collector) = definition.fiz.power.engine.collector() else {
            return;
        };
        let given = &models.pantographs;
        for index in 0..numbers(models.animations.pantographs) {
            let name =
                |prefix: &Option<String>| prefix.as_ref().map(|prefix| format!("{prefix}{}", index + 1));
            let names = [
                name(&given.lower_arms[0]),
                name(&given.lower_arms[1]),
                name(&given.upper_arms[0]),
                name(&given.upper_arms[1]),
                name(&given.shoes),
            ];
            let mut found = [None; 5];
            for (element, name) in names.into_iter().enumerate() {
                if let Some(name) = name {
                    found[element] = self.add(
                        name,
                        Mover::Arm {
                            pantograph: index,
                            element,
                        },
                    );
                }
            }
            let mut measures = Measures::of(collector.kind);
            if let Some(model) = self.model {
                let [first, second, upper, upper_second, shoe] = found;
                let elements = Elements {
                    lower: [first, second],
                    upper: [upper, upper_second],
                    shoe,
                };
                if given.lower_arms.iter().any(Option::is_some) {
                    measures.measure(model, &elements);
                }
            }
            if let Some(factors) = &given.factors {
                let body = &definition.fiz.body;
                measures.complete(factors, index, collector.contact_width, body.height);
            }
            if collector.max_height > collector.min_height {
                measures.clip = name(&given.clips).map(|name| Clip {
                    name,
                    heights: [collector.min_height, collector.max_height],
                });
            }
            self.found.pantographs.push(measures);
        }
    }

    fn bogies(&mut self) {
        for (end, names) in End::BOTH
            .into_iter()
            .zip([["bogie1", "boogie01"], ["bogie2", "boogie02"]])
        {
            for name in names {
                if self.find(name).is_some() {
                    self.add(name.to_owned(), Mover::Bogie(end));
                    break;
                }
            }
        }
        // the original turns them only when it has both
        let is_bogie = |part: &Part| matches!(part.mover, Mover::Bogie(_));
        if self.found.parts.iter().filter(|part| is_bogie(part)).count() != 2 {
            self.found.parts.retain(|part| !is_bogie(part));
        }
    }
}

/// Ease-in-out between the ends of a sweep.
fn eased(angle: f64, position: f64) -> f32 {
    (angle * (position * position * (3.0 - 2.0 * position))) as f32
}

/// How a rod stands against its place in the model, in axes as those of the vehicle: to the left, up, ahead. The connecting rod goes
/// along with the piston it is below, and the eccentric rod with its link.
fn rod_motion(rod: Rod, rest: &RodPlaces, now: &RodPlaces) -> Motion {
    // a turn up from straight ahead is one against the way the wheels roll
    let turned = |angle: f64| Motion::Rotate {
        axis: Vec3::X,
        degrees: -angle.to_degrees() as f32,
    };
    match rod {
        Rod::Piston => Motion::Translate(Vec3::Z * (now.crosshead - rest.crosshead) as f32),
        Rod::Connecting => turned(now.connecting_rod - rest.connecting_rod),
        Rod::Link => turned(now.link - rest.link),
        Rod::Eccentric => turned((now.eccentric_rod - rest.eccentric_rod) - (now.link - rest.link)),
        Rod::Coupling => {
            let [ahead, up] = [0, 1].map(|axis| (now.crank_pin[axis] - rest.crank_pin[axis]) as f32);
            Motion::Translate(Vec3::new(0.0, up, ahead))
        }
    }
}

fn motion(
    part: &Part,
    definition: &VehicleDefinition,
    state: &VehicleState,
    moves: &Moves,
    arms: &[Option<[Motion; 5]>],
    rods: Option<&[(RodPlaces, RodPlaces); 2]>,
) -> Motion {
    let about = |axis: Vec3, degrees: f32| Motion::Rotate { axis, degrees };
    let fiz = &definition.fiz;
    match &part.mover {
        Mover::Wheel(kind) => about(Vec3::X, moves.wheels.of(*kind) as f32),
        Mover::Lever(lever, kind) => {
            about(Vec3::X, slotted_lever_angle(lever, moves.wheels.of(*kind)) as f32)
        }
        Mover::Rod { side, rod } => rods.map_or(Motion::None, |rods| {
            let (rest, now) = &rods[if *side == Side::Right { 0 } else { 1 }];
            rod_motion(*rod, rest, now)
        }),
        Mover::Pendulum(amplitude) => about(
            Vec3::X,
            (amplitude * rsz_core::math::cos(state.traction.crank_angle)) as f32,
        ),
        Mover::Wing {
            number,
            motion,
            piece,
        } => {
            let door = &state.doors.sides[side_of(*number)];
            match (motion.pose(door.position, door.fold.rock, fiz.doors.range), piece) {
                (WingPose::Shifted(shift), _) => Motion::Translate(shift),
                (WingPose::Turned(angle), _) => about(Vec3::X, angle),
                (WingPose::Folded(angles), Piece::Larger) => about(Vec3::Z, angles.larger),
                (WingPose::Folded(angles), Piece::FoldingStep) => about(Vec3::Y, angles.step),
                (WingPose::Folded(angles), _) => about(Vec3::Z, angles.smaller),
            }
        }
        Mover::Step { number } => {
            let out = fiz.doors.step_range * state.doors.sides[side_of(*number)].step_position;
            if fiz.doors.step_shifts {
                Motion::Translate(Vec3::X * out)
            } else {
                Motion::turn(out)
            }
        }
        Mover::Mirror { side, end } => {
            let shift = fiz.mirrors.max_shift;
            Motion::turn(mirrors::angle(
                &moves.mirrors,
                *side,
                *end,
                state.cab.occupied,
                shift,
            ))
        }
        Mover::Wiper { number, blade } => {
            let angle = wipers::angle(&fiz.wipers, *number);
            let position = state.cab.wipers.position(*number);
            Motion::turn(eased(if *blade { -angle } else { angle }, position))
        }
        Mover::Arm { pantograph, element } => {
            let arms = arms.get(*pantograph).copied().flatten();
            arms.map_or(Motion::None, |arms| arms[*element])
        }
        Mover::Bogie(end) => Motion::RotateXyz {
            degrees: Vec3::new(0.0, 0.0, moves.bogies[*end]),
            offset: Vec3::ZERO,
        },
        Mover::Buffer(end) => {
            let coupler = &state.couplers[*end];
            let travel = fiz.couplers[*end].buffer_travel;
            // an adapter keeps the vehicles too far apart for the buffers to meet
            let pressed = (coupler.deflection / 2.0).clamp(-travel.abs(), 0.0);
            if coupler.adapter.is_some() || pressed >= 0.0 {
                Motion::None
            } else {
                Motion::Translate(Vec3::X * pressed as f32)
            }
        }
    }
}

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
