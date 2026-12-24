// SPDX-License-Identifier: MPL-2.0
//! What only the bridge to a session does with a simulation.

use rsz_ai::{Driver, Orders};
use rsz_cab::CabInput;
use rsz_core::{MemCellId, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_vehicle::world::placing::Seat;

use super::{STEPS, Simulation, desks};
use crate::action::{Action, Leaving, Refusal};
use crate::people::walker_of;

impl Simulation {
    /// From now on another machine leads: it has the events, and all vehicles move there.
    pub(crate) fn play_along(&mut self, me: PlayerId) {
        self.rail.leads = false;
        self.rail.told = None;
        self.scripts = None;
        self.wildlife.follow_another();
        for id in self.rail.vehicles.ids() {
            self.rail.vehicles.set_replica(id, true);
        }
        let ids: Vec<PlayerId> = self.folk.players().map(|player| player.id).collect();
        for id in ids {
            self.folk.set_remote(id, id != me);
        }
    }

    /// The frames up to this one are left out: the trains and the weather are told anew anyway.
    pub(crate) fn leap_to(&mut self, frame: u64) {
        self.frame = self.frame.max(frame);
        self.sky.advance_to(self.frame * u64::from(STEPS));
    }

    /// The driver of a vehicle as another machine had him.
    pub(crate) fn put_driver(&mut self, vehicle: VehicleId, driver: Driver) {
        if self.rail.vehicles.vehicle(vehicle).is_none() {
            return;
        }
        if self.rail.drivers.get(vehicle).is_none() {
            let seat = if driver.flags.primary {
                Seat::HeadCab
            } else {
                Seat::Rider
            };
            let person = driver.person;
            self.rail.with_drivers(&mut self.events, |drivers, around| {
                drivers.seat(around, vehicle, seat, person)
            });
        }
        if let Some(own) = self.rail.drivers.get_mut(vehicle) {
            *own = driver;
        }
    }

    /// The person who drove a train is gone: the program has it, or it is braked.
    pub(crate) fn release_train(&mut self, vehicle: VehicleId, leaving: Leaving) {
        self.desks.drop_desk(vehicle);
        let rail = &mut self.rail;
        match leaving {
            Leaving::ToComputer => {
                rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.take_control(around, vehicle, true, true)
                });
            }
            Leaving::Braked => {
                rail.with_drivers(&mut self.events, |drivers, around| {
                    drivers.remove_driver(around, vehicle);
                });
            }
        }
        self.settle_events();
    }

    /// The driver of another machine took the command of a memory cell.
    pub(crate) fn take_cell(&mut self, cell: MemCellId) {
        self.events.take_command(&mut self.rail, cell);
        self.settle_events();
    }

    /// Who is at a desk, the driver first.
    pub(crate) fn set_crew(&mut self, vehicle: VehicleId, crew: Vec<PlayerId>) {
        self.desks.set_crew(vehicle, crew, &mut self.rail);
    }

    /// Somebody of the crew works the desk, wherever their machine is. The machine which leads has let them: if it isn't known here yet
    /// that they sit there, it is done as soon as it is.
    pub(crate) fn work_desk(&mut self, by: PlayerId, action: &Action) -> Result<(), Refusal> {
        if let (
            Action::Cab {
                command,
                phase,
                value,
            },
            None,
        ) = (action, self.desks.of_player(by))
        {
            let input = CabInput {
                value: *value,
                ..CabInput::new(*command, *phase)
            };
            self.desks.keep_early(by, input);
            return Ok(());
        }
        self.carry_out(by, action)
    }

    /// Does what somebody else was allowed by the machine which leads.
    pub(crate) fn act_as_asked(&mut self, action: &Action) -> Result<(), Refusal> {
        self.carry_out(PlayerId(0), action)
    }

    /// What a key for a cab means for a player who has no desk: something done to the vehicle they stand beside.
    pub(crate) fn meant_on_foot(&self, player: PlayerId, command: Command, phase: Phase) -> Option<Action> {
        if phase != Phase::Press || self.desks.of_player(player).is_some() {
            return None;
        }
        let (vehicle, end) = self.beside(walker_of(player))?;
        super::acts::on_foot(command, vehicle, end)
    }

    /// Whether a vehicle has a cab of a number.
    pub(crate) fn has_cab(&self, vehicle: VehicleId, cab: u8) -> bool {
        let known = self.rail.vehicles.vehicle(vehicle);
        let kind = known.and_then(|vehicle| self.content.depot.of_stock(&vehicle.stock));
        kind.is_some_and(|kind| desks::has_cab(&kind, cab))
    }

    /// A player sits beside a driver whose machine moves the train: the desk here shows what is done there.
    pub(crate) fn look_on(&mut self, player: PlayerId, vehicle: VehicleId, cab: u8) {
        let Some(own) = self.rail.vehicles.vehicle(vehicle) else {
            return;
        };
        if let Some(kind) = self.content.depot.of_stock(&own.stock)
            && desks::has_cab(&kind, cab)
        {
            self.desks.look_on(player, vehicle, cab, &kind, &mut self.rail);
        }
    }

    /// The driver looks his train over after it was joined with another one.
    pub(crate) fn recount_train(&mut self, vehicle: VehicleId) {
        let leader = self.rail.leader_near(vehicle);
        if let Some(leader) = leader {
            self.rail.with_drivers(&mut self.events, |drivers, around| {
                drivers.look_over(around, leader, Orders::CONNECT);
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::Arc;

    use rsz_core::glam::DVec3;
    use rsz_input::{Command, Phase};
    use rsz_vfs::{Layer, LayerSource, Vfs};

    use crate::load::ground::GroundDetail;
    use crate::load::{Content, Watch, Wish};
    use crate::{Action, FRAME, Rules, Simulation, walker_of};
    use rsz_core::{PlayerId, VehicleId};

    fn driven() -> (Simulation, VehicleId) {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
        let layer = Layer::scan(LayerSource::installation(folder)).expect("the content is there");
        let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
        let wish = Wish {
            scenery: "testowo_jazda.scn".into(),
            ground: GroundDetail::None,
            vehicle_models: false,
            ..Wish::default()
        };
        let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
        let mut simulation = Simulation::new(&content, Rules::default());
        let me = simulation.enter_alone("Driver", DVec3::ZERO, 0.0);
        let engine = simulation
            .vehicles()
            .vehicles()
            .find(|vehicle| vehicle.name().eq_ignore_ascii_case("TEK4-007"))
            .map(|vehicle| vehicle.id())
            .expect("the engine is there");
        assert!(simulation.seat_person(walker_of(me), engine, 1));
        let take = Action::TakeCab {
            vehicle: engine,
            cab: 1,
        };
        simulation.act(me, &take).expect("the cab is free");
        (simulation, engine)
    }

    fn blows(simulation: &Simulation, engine: VehicleId) -> bool {
        let body = simulation.vehicles().fleet().vehicle(engine).expect("there");
        body.state.cab.horns.0 != 0
    }

    #[test]
    fn a_key_pressed_before_it_is_known_who_sits_there_is_pressed_then() {
        let (mut simulation, engine) = driven();
        let (driver, mate) = (PlayerId(0), PlayerId(3));
        let horn = |phase| Action::cab(Command::HornLowActivate, phase);
        // the seats of the session come two frames after what the mate does
        simulation
            .work_desk(mate, &horn(Phase::Press))
            .expect("it is kept");
        simulation.step();
        simulation.step();
        assert!(!blows(&simulation, engine));
        simulation.set_crew(engine, vec![driver, mate]);
        simulation.step();
        assert!(blows(&simulation, engine), "the key is held");
        simulation
            .work_desk(mate, &horn(Phase::Release))
            .expect("they sit there");
        simulation.step();
        assert!(!blows(&simulation, engine));
    }

    #[test]
    fn a_saved_session_has_the_trains_of_the_others_back() {
        let (mut simulation, engine) = driven();
        // a player of another machine has the train
        simulation.desks.drop_desk(engine);
        let train: Vec<VehicleId> = crate::sim::placing::train_of(&simulation.rail, engine)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        for id in &train {
            simulation.rail.vehicles.set_replica(*id, true);
        }
        assert!(simulation.driver(engine).is_some_and(|driver| driver.person));
        let is_shown = |simulation: &Simulation| {
            let vehicle = |id: &VehicleId| simulation.vehicles().vehicle(*id).expect("there").is_replica();
            train.iter().map(vehicle).collect::<Vec<_>>()
        };
        // who joins sees it go on where it is
        let content = simulation.content().clone();
        let joining = simulation.state(false).expect("it can be saved");
        let joined = Simulation::restore(&content, &joining).expect("and gone on from");
        assert!(is_shown(&joined).into_iter().all(|shown| shown));
        // a saved drive has it here, without the one who drove it
        let saved = simulation.save().expect("it can be saved");
        let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
        assert!(!is_shown(&again).into_iter().any(|shown| shown));
        assert!(!again.driver(engine).is_some_and(|driver| driver.person));
        again.step();
    }

    #[test]
    fn what_a_stranger_did_is_forgotten_after_a_while() {
        let (mut simulation, engine) = driven();
        let (driver, stranger) = (PlayerId(0), PlayerId(4));
        let press = Action::cab(Command::HornLowActivate, Phase::Press);
        simulation.work_desk(stranger, &press).expect("it is kept");
        for _ in 0..(2.5 / FRAME) as u32 {
            simulation.step();
        }
        simulation.set_crew(engine, vec![driver, stranger]);
        simulation.step();
        assert!(!blows(&simulation, engine));
    }
}
