// SPDX-License-Identifier: MPL-2.0
//! Vehicles on small layouts of tracks, for the tests of the world.

use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_core::glam::{DVec2, DVec3};
use rsz_physics::offtrack::ground::Triangle;
use rsz_physics::rig::wagon;
use rsz_physics::{FrameTime, VehicleState};
use rsz_text::Diagnostics;
use rsz_track::wayside::TrackPoints;
use rsz_track::{Network, Wires};
use rsz_vehicle_def::VehicleDef;
use rsz_vehicle_def::fiz::{Couplings, FizDef};

use super::placing::Placing;
use super::{Report, Settings, Stock, Surroundings, Terrain, VehicleWorld, WeatherAround};
use crate::layout::{Layout, at};

/// A world on its tracks.
pub(crate) struct Scene {
    pub world: VehicleWorld,
    pub network: Network,
    pub wires: Wires,
    pub weather: WeatherAround,
    /// One in the middle of the scene, unless a test moves everybody away.
    pub observers: Vec<DVec3>,
    pub points: TrackPoints,
    pub ground: Field,
    /// The steps of a frame.
    pub steps: u32,
}

/// The ground of a scene, none at first.
#[derive(Default)]
pub(crate) struct Field(Vec<Triangle>);

impl Field {
    /// A level one, a kilometre to each side.
    pub fn level(height: f64) -> Self {
        let corner = |x: f64, z: f64| DVec3::new(1000.0 * x, height, 1000.0 * z);
        let (a, b, c, d) = (
            corner(-1.0, -1.0),
            corner(-1.0, 1.0),
            corner(1.0, 1.0),
            corner(1.0, -1.0),
        );
        Self(vec![[a, b, c], [a, c, d]])
    }
}

impl Terrain for Field {
    fn triangles(&self, _low: DVec2, _high: DVec2, into: &mut Vec<Triangle>) {
        into.extend(&self.0);
    }
}

/// The type of [`wagon`], with changes to it.
pub(crate) fn stock_with(change: impl FnOnce(&mut FizDef)) -> Arc<Stock> {
    let mut fiz = wagon();
    fiz.brakes.pipe_section = 0.507;
    fiz.doors.range = 0.6;
    change(&mut fiz);
    let definition = VehicleDef {
        folder: "test/".into(),
        type_name: "wagon".into(),
        fiz,
        mmd: Default::default(),
    };
    Stock::new(definition, None).expect("it can be built")
}

pub(crate) fn stock() -> Arc<Stock> {
    stock_with(|_| {})
}

impl Scene {
    pub fn new(layout: &Layout) -> Self {
        Self::with(layout, rsz_physics::Settings::default(), Settings::default())
    }

    pub fn with(layout: &Layout, physics: rsz_physics::Settings, settings: Settings) -> Self {
        let network = layout.build();
        Self {
            world: VehicleWorld::new(&network, physics, settings, 1),
            wires: Wires::new(&layout.entries, &Diagnostics::default()),
            network,
            weather: WeatherAround::default(),
            observers: vec![DVec3::ZERO],
            points: TrackPoints::default(),
            ground: Field::default(),
            steps: 2,
        }
    }

    /// One straight track along +z of a length, called `line`.
    pub fn line(length: f64) -> Self {
        let mut layout = Layout::default();
        layout.plain("line", at(0.0, 0.0), at(0.0, length));
        Self::new(&layout)
    }

    /// Puts a vehicle of [`wagon`] on a track, its end ahead at an offset.
    pub fn put(&mut self, name: &str, track: &str, offset: f64) -> VehicleId {
        self.put_with(name, track, offset, |_| {})
    }

    pub fn put_with(
        &mut self,
        name: &str,
        track: &str,
        offset: f64,
        change: impl FnOnce(&mut Placing),
    ) -> VehicleId {
        let track = self.network.find(track).expect("the layout has it");
        let mut placing = Placing::new(name, stock(), track, offset);
        change(&mut placing);
        self.world
            .place(&mut self.network, &placing)
            .expect("there is a place")
    }

    /// Puts a train of so many wagons on a track, coupled, the head at an offset.
    pub fn train(&mut self, name: &str, track: &str, offset: f64, count: usize) -> Vec<VehicleId> {
        let mut offset = offset;
        let mut train = Vec::new();
        for number in 0..count {
            let id = self.put(&format!("{name}{number}"), track, offset);
            offset -= self.world.vehicle(id).expect("there").stock.definition.length();
            if let Some(last) = train.last() {
                self.world.attach_next(
                    *last,
                    id,
                    Couplings::COUPLER.with(Couplings::BRAKE_HOSE),
                    &mut self.network,
                );
            }
            train.push(id);
        }
        train
    }

    /// Everything in a train moves so fast \[m/s\], and lets its brakes go.
    pub fn push(&mut self, train: &[VehicleId], velocity: f64) {
        for id in train {
            let along = self.world.vehicle(*id).expect("there").axle().direction();
            let body = self.world.fleet.vehicle_mut(*id).expect("there");
            body.state.body.velocity = velocity * along;
            body.state.body.speed = velocity.abs() * 3.6;
        }
    }

    pub fn frame(&mut self) -> Report {
        self.wires
            .update(FrameTime::of_steps(self.steps).total(), &mut Vec::new());
        let mut around = Surroundings {
            weather: self.weather,
            observers: &self.observers,
            points: Some(&self.points),
            terrain: &self.ground,
            ..Surroundings::of(&mut self.network, &mut self.wires)
        };
        self.world.step(&mut around, FrameTime::of_steps(self.steps))
    }

    /// Goes on for so long \[s\], and gathers what is reported.
    pub fn run(&mut self, time: f64) -> Report {
        let frames = (time / FrameTime::of_steps(self.steps).total()).round() as usize;
        let mut all = Report::default();
        for _ in 0..frames {
            let report = self.frame();
            all.effects.extend(report.effects);
            all.events.extend(report.events);
            all.notices.extend(report.notices);
            all.signs.extend(report.signs);
            all.tidings.extend(report.tidings);
            all.removed.extend(report.removed);
            all.trains_changed |= report.trains_changed;
        }
        all
    }

    pub fn state(&self, id: VehicleId) -> &VehicleState {
        &self.world.fleet.vehicle(id).expect("there").state
    }

    pub fn place(&self, id: VehicleId) -> DVec3 {
        self.world.vehicle(id).expect("there").state.frame.position
    }
}
