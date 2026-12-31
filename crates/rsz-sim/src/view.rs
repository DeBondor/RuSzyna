// SPDX-License-Identifier: MPL-2.0
//! The world as a renderer wants it: what is where, how it stands and what shines, borrowed from the running simulation.
//!
//! Every pose comes with the one before the last frame, so that a picture is drawn between the two at any rate
//! ([`crate::pace::blend`]).

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{ByEnd, End, Frame, Pose, TrackId, VehicleId, WalkerId};
use rsz_model::Motion;
use rsz_physics::types::{BySide, LampSet, Side};
use rsz_track::{Blades, Network};
use rsz_vehicle::animation::Part;
use rsz_vehicle::animation::look::Shown;
use rsz_vehicle::world::{DoorsOpen, VehicleWorld, WorldVehicle};
use rsz_vehicle_def::fiz::Couplings;
use rsz_walk::{Avatar, WalkState};

use crate::load::ground::{GroundPiece, Square, square_of};
use crate::load::kind::Kind;
use crate::objects::States;
use crate::people::walker_of;
use crate::planet::Planet;
use crate::sim::Simulation;
use crate::sim::sky::Sky;

/// A look at a simulation between two frames.
#[derive(Clone, Copy)]
pub struct WorldView<'s> {
    simulation: &'s Simulation,
}

/// How much the head of somebody inside a vehicle is shaken from its rest place at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShakePose {
    /// Offset in the frame of the vehicle \[m\] (`x` left, `y` up, `z` front), before camera scaling.
    pub offset: DVec3,
    /// Roll angle \[rad\], as in `TDynamicObject::shake_angles`.
    pub roll: f64,
    /// Pitch angle \[rad\], as in `TDynamicObject::shake_angles`.
    pub pitch: f64,
}

/// A vehicle, to be drawn.
#[derive(Clone, Copy)]
pub struct VehicleView<'s> {
    world: &'s VehicleWorld,
    vehicle: &'s WorldVehicle,
    /// Where it is.
    pub pose: Pose,
    /// Where it was before the last frame. The same for one which was put down since.
    pub before: Pose,
}

/// A person, to be drawn.
#[derive(Clone, Debug)]
pub struct PersonView<'s> {
    /// Their number.
    pub id: WalkerId,
    /// Their name.
    pub name: &'s str,
    /// What they wear, by a number.
    pub outfit: u32,
    /// Where they are, and how they stand. The place is in the frame of what they stand on.
    pub state: WalkState,
    /// How their figure moves.
    pub avatar: Avatar,
    /// How dark it is before their eyes after an accident, 0 to 1.
    pub darkness: f32,
}

impl Simulation {
    /// The world as it is now, for who draws it and plays its sounds.
    pub fn view(&self) -> WorldView<'_> {
        WorldView { simulation: self }
    }
}

impl<'s> WorldView<'s> {
    /// The time since the start \[s\].
    pub fn time(&self) -> f64 {
        self.simulation.time()
    }

    /// All vehicles which are to be seen: those which wait for their turn at a spawn point aren't.
    pub fn vehicles(&self) -> impl Iterator<Item = VehicleView<'s>> + 's {
        let simulation = self.simulation;
        let seen = simulation.vehicles().vehicles();
        seen.filter(|vehicle| !vehicle.state.waiting)
            .map(move |vehicle| VehicleView::of(simulation, vehicle))
    }

    /// A vehicle by its number.
    pub fn vehicle(&self, id: VehicleId) -> Option<VehicleView<'s>> {
        let vehicle = self.simulation.vehicles().vehicle(id)?;
        Some(VehicleView::of(self.simulation, vehicle))
    }

    /// The kind of a vehicle: its files, its cabs and the form people walk in.
    pub fn kind(&self, id: VehicleId) -> Option<Arc<Kind>> {
        let vehicle = self.simulation.vehicles().vehicle(id)?;
        self.simulation.content().depot.of_stock(&vehicle.stock)
    }

    /// All people.
    pub fn people(&self) -> impl Iterator<Item = PersonView<'s>> + 's {
        let folk = self.simulation.folk();
        folk.players().filter_map(move |player| {
            let id = walker_of(player.id);
            Some(PersonView {
                id,
                name: &player.name,
                outfit: player.outfit,
                state: folk.walker(id)?.state(),
                avatar: folk.avatar(id)?,
                darkness: folk.darkness(id),
            })
        })
    }

    /// The pose of a frame in the world, now and before the last frame.
    pub fn frame(&self, frame: Frame) -> Option<(Pose, Pose)> {
        match frame {
            Frame::World => Some((Pose::IDENTITY, Pose::IDENTITY)),
            Frame::Vehicle(id) => self.vehicle(id).map(|vehicle| (vehicle.pose, vehicle.before)),
        }
    }

    /// The models of the scenery which aren't as the scenery has them. The same `Arc` as before means that nothing changed.
    pub fn objects(&self) -> &'s Arc<States> {
        self.simulation.objects().states()
    }

    /// The tracks, with the state of the switches.
    pub fn network(&self) -> &'s Network {
        self.simulation.network()
    }

    /// How the blades of a switch stand.
    pub fn blades(&self, track: TrackId) -> Blades {
        self.simulation.network().blades(track)
    }

    /// The weather, the light and the clock.
    pub fn sky(&self) -> &'s Sky {
        self.simulation.sky()
    }

    /// The globe the scenery lies on. `None` when it stays on its plane, as it does unless the player wants a globe: then the places of this
    /// view are those of the picture.
    pub fn planet(&self) -> Option<&'s Planet> {
        self.simulation.content().planet.as_ref()
    }

    /// The animals beside the line.
    pub fn animals(&self) -> Vec<rsz_wildlife::Instance> {
        let mut all = Vec::new();
        self.simulation.wildlife().show(self.time(), &mut all);
        all
    }

    /// The pieces of the ground within a distance of a place, by the squares they belong to. A scenery loaded with
    /// [`GroundDetail::Draw`](crate::load::ground::GroundDetail::Draw) has how they look.
    pub fn ground(
        &self,
        place: DVec3,
        distance: f64,
    ) -> impl Iterator<Item = (Square, &'s [Arc<GroundPiece>])> + use<'s> {
        let reach = DVec3::new(distance, 0.0, distance);
        let (first, last) = (square_of(place - reach), square_of(place + reach));
        let store = &self.simulation.content().ground;
        (first.0..=last.0)
            .flat_map(move |x| (first.1..=last.1).map(move |z| (x, z)))
            .map(|square| (square, store.pieces(square)))
            .filter(|(_, pieces)| !pieces.is_empty())
    }
}

impl<'s> VehicleView<'s> {
    fn of(simulation: &'s Simulation, vehicle: &'s WorldVehicle) -> Self {
        let pose = vehicle.state.frame.pose();
        Self {
            world: simulation.vehicles(),
            vehicle,
            before: simulation
                .before
                .get(vehicle.id().index())
                .copied()
                .flatten()
                .unwrap_or(pose),
            pose,
        }
    }

    /// Its number.
    pub fn id(&self) -> VehicleId {
        self.vehicle.id()
    }

    /// Its name in the scenery.
    pub fn name(&self) -> &'s str {
        self.vehicle.name()
    }

    /// The vehicle itself: its kind, its skin and its state.
    pub fn vehicle(&self) -> &'s WorldVehicle {
        self.vehicle
    }

    /// How fast it goes, towards its front \[m/s\].
    pub fn velocity(&self) -> f64 {
        let body = self.world.fleet().vehicle(self.id());
        body.map_or(0.0, |body| body.state.body.velocity)
    }

    /// The submodels which move, and how each stands.
    pub fn parts(&self) -> impl Iterator<Item = (&'s Part, Motion)> + use<'s> {
        self.world.parts(self.id())
    }

    /// The clips of its model which show its pantographs, and how far along each is, 0 to 1.
    pub fn clips(&self) -> impl Iterator<Item = (&'s str, f32)> {
        self.world.clips(self.id())
    }

    /// The submodels which are shown or hidden: couplers, hoses, lamps, boards. `from_cab`: somebody looks from its cab.
    pub fn shown(&self, from_cab: bool) -> Vec<Shown> {
        self.world.shown(self.id(), from_cab)
    }

    /// The doors of each side.
    pub fn doors(&self) -> BySide<DoorsOpen> {
        BySide(Side::BOTH.map(|side| self.world.doors(self.id(), side)))
    }

    /// The lamps lit at each end.
    pub fn lamps(&self) -> ByEnd<LampSet> {
        let body = self.world.fleet().vehicle(self.id());
        body.map(|body| body.state.electrics.lights.lit)
            .unwrap_or_default()
    }

    /// How bright its headlights are, 0 to 1.
    pub fn headlights(&self) -> f64 {
        self.world.headlight_brightness(self.id())
    }

    /// How bright each of its compartments is, 0 to 1.
    pub fn compartments(&self) -> Vec<f32> {
        self.world.section_levels(self.id())
    }

    /// How much of the sky it sees, 1 in the open; the original has 0 there.
    pub fn shade(&self) -> f32 {
        let shade = self.vehicle.state.shade;
        if shade == 0.0 { 1.0 } else { shade }
    }

    /// The vehicle at an end, and its end there.
    pub fn coupled(&self, end: End) -> Option<(VehicleId, End)> {
        let joint = self.world.joined(self.id(), end, Couplings::COUPLER)?;
        Some((joint.vehicle, joint.end))
    }

    /// How much the head of somebody inside the vehicle is shaken at `share` of the way from the frame before to this one.
    pub fn shake(&self, share: f64) -> ShakePose {
        let motion = self.vehicle.state.shake.between(share);
        let [roll, pitch] = motion.angles(&self.vehicle.stock.mmd.internal.shaking);
        ShakePose {
            offset: motion.offset,
            roll,
            pitch,
        }
    }
}
