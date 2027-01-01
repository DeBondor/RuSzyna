// SPDX-License-Identifier: MPL-2.0
//! What only the bridge to a session does with a simulation.

use rsz_ai::service::Duty;
use rsz_ai::{Driver, Orders};
use rsz_cab::CabInput;
use rsz_core::{End, MemCellId, PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_vehicle::world::Strike;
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

    /// Who leads a train another machine moves from a vehicle, and by which timetable: see [`rsz_ai::Drivers::show`].
    pub(crate) fn show_leader(&mut self, vehicle: VehicleId, leader: Option<(bool, Duty)>) {
        let known = self.rail.vehicles.vehicle(vehicle);
        if known.is_some_and(|vehicle| vehicle.is_replica()) {
            self.rail.with_drivers(&mut self.events, |drivers, around| {
                drivers.show(around, vehicle, leader);
            });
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

    /// The trains of this machine which ran into trains of others since this was asked last. Nothing is done to them yet: tell the host,
    /// and give [`Self::take_strike`] what counts.
    pub fn take_strikes(&mut self) -> Vec<Strike> {
        std::mem::take(&mut self.rail.strikes)
    }

    /// How two ends hit each other which close in so fast \[m/s\], for the machine which decides, and for one which is told of a hit it
    /// didn't notice. The own end comes first.
    pub fn strike_between(
        &self,
        own: (VehicleId, End),
        other: (VehicleId, End),
        closing: f64,
    ) -> Option<Strike> {
        self.rail.vehicles.strike_between(own, other, closing)
    }

    /// Does a hit to the train of this machine, or what is left of it \[N s\]. False: it is moved elsewhere.
    pub fn take_strike(&mut self, strike: &Strike, impulse: f64) -> bool {
        self.rail.vehicles.take_strike(strike, impulse)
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
    use crate::{Action, FRAME, Leaving, Rules, Simulation, walker_of};
    use rsz_core::{End, PlayerId, VehicleId};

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
    fn every_notch_of_the_wheel_moves_the_controller() {
        let (mut simulation, engine) = driven();
        let me = PlayerId(0);
        let press = |simulation: &mut Simulation, command| {
            simulation
                .act(me, &Action::cab(command, Phase::Press))
                .expect("they sit there");
            simulation.step();
        };
        let position = |simulation: &Simulation| {
            let body = simulation.vehicles().fleet().vehicle(engine).expect("there");
            body.state.controllers.main
        };
        press(&mut simulation, Command::ReverserForward);
        // a notch is a press without a release
        for notch in 1..=3 {
            press(&mut simulation, Command::MasterControllerIncrease);
            assert_eq!(position(&simulation), notch);
        }
        for notch in (0..3).rev() {
            press(&mut simulation, Command::MasterControllerDecrease);
            assert_eq!(position(&simulation), notch);
        }
    }

    #[test]
    fn the_driver_knows_the_channel_the_radio_is_tuned_to() {
        let (mut simulation, engine) = driven();
        let me = PlayerId(0);
        let channel = |simulation: &Simulation| {
            let driver = simulation.driver(engine).expect("somebody drives");
            driver.service.radio_channel
        };
        let tune = Action::Cab {
            command: Command::RadioChannelSet,
            phase: Phase::Press,
            value: [5.0, 0.0],
        };
        simulation.act(me, &tune).expect("they sit there");
        simulation.step();
        assert_eq!(channel(&simulation), 5);
        // the next one there finds it so
        simulation
            .act(me, &Action::LeaveCab(Leaving::ToComputer))
            .expect("they sit there");
        simulation.step();
        assert_eq!(channel(&simulation), 5);
        let take = Action::TakeCab {
            vehicle: engine,
            cab: 1,
        };
        simulation.act(me, &take).expect("the cab is free");
        simulation.step();
        assert_eq!(channel(&simulation), 5);
        assert_eq!(
            simulation
                .desks()
                .get(engine)
                .expect("theirs")
                .cab
                .radio_channel(),
            5
        );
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
    fn a_train_keeps_its_timetable_while_its_driver_walks_about() {
        let (mut simulation, engine) = driven();
        let me = PlayerId(0);
        let train = |simulation: &Simulation| {
            let driver = simulation.driver(engine)?;
            Some((driver.service.run.name().to_owned(), driver.service.run.count()))
        };
        for _ in 0..50 {
            simulation.step();
        }
        let begun = train(&simulation).expect("somebody drives");
        assert_eq!(begun.0, "101");
        assert!(begun.1 > 1, "{begun:?}");
        let get_up = Action::LeaveCab(crate::action::Leaving::Braked);
        let sit_down = Action::TakeCab {
            vehicle: engine,
            cab: 1,
        };
        let active = |simulation: &Simulation| {
            let body = simulation.vehicles().fleet().vehicle(engine).expect("there");
            body.state.cab.active
        };
        let on = rsz_physics::VehicleCommand::CabActivisation { enforce: false };
        simulation.rail.vehicles.command(engine, on).expect("it is there");
        simulation.step();
        assert_eq!(active(&simulation), 1);
        simulation.act(me, &get_up).expect("nobody holds them");
        simulation.step();
        assert_eq!((train(&simulation), active(&simulation)), (None, 0));
        // a drive saved now has it too
        let content = simulation.content().clone();
        let bytes = simulation.save().expect("saved").to_bytes().expect("written");
        let saved = crate::save::Saved::from_bytes(&bytes).expect("read");
        let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
        for simulation in [&mut simulation, &mut again] {
            simulation.act(me, &sit_down).expect("the cab is free");
            simulation.step();
            assert_eq!(train(simulation), Some(begun.clone()));
            assert_eq!(active(simulation), 1, "its screens are on again");
        }
    }

    /// The vehicles have more values since the versions 8 and 9, in the middle of a state: read as one of now, an older one would give
    /// them those of others.
    #[test]
    fn drives_saved_by_versions_before_are_refused() {
        let (simulation, engine) = driven();
        let bytes = simulation.save().expect("saved").to_bytes().expect("written");
        assert_eq!(bytes[8..12], 9_u32.to_le_bytes(), "another version");
        let saved = crate::save::Saved::from_bytes(&bytes).expect("read");
        let content = simulation.content().clone();
        let again = Simulation::restore(&content, &saved).expect("and gone on from");
        assert!(again.driver(engine).is_some_and(|driver| driver.person));
        for version in 0..9_u32 {
            let mut older = bytes.clone();
            older[8..12].copy_from_slice(&version.to_le_bytes());
            let refused = crate::save::Saved::from_bytes(&older);
            assert!(
                matches!(refused, Err(crate::save::RestoreError::Version { found }) if found == version),
                "{version}"
            );
        }
    }

    #[test]
    fn doors_about_to_shut_are_saved() {
        let (mut simulation, engine) = driven();
        simulation.closing.push(crate::sim::conducting::Closing {
            vehicle: engine,
            left: 2.5,
        });
        let bytes = simulation.save().expect("saved").to_bytes().expect("written");
        let saved = crate::save::Saved::from_bytes(&bytes).expect("read");
        let content = simulation.content().clone();
        let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
        assert_eq!(again.closing, simulation.closing);
        for _ in 0..200 {
            again.step();
        }
        assert_eq!(again.closing, [], "they are shut");
    }

    #[test]
    fn the_state_for_who_joins_is_without_conductors() {
        let (mut simulation, engine) = driven();
        let conductor = rsz_ai::service::Conductor {
            player: rsz_core::PlayerId(7),
            vehicle: engine,
            signal: None,
        };
        simulation.rail.drivers.set_conductors(vec![conductor]);
        let state = simulation.state(false).expect("saved");
        let bytes = state.to_bytes().expect("written");
        // whoever has the game of another version doesn't get as far: the channels have another one too (`net::parcel::VERSION`)
        assert_eq!(bytes[8..12], 9_u32.to_le_bytes());
        let read = crate::save::Saved::from_bytes(&bytes).expect("read");
        assert!(
            read.conductors.is_empty(),
            "they are told of them beside the state"
        );
        assert!(read.to_bytes().expect("written") == bytes);
    }

    #[test]
    fn a_hit_with_a_train_of_another_machine_waits_for_the_session() {
        let (mut simulation, engine) = driven();
        // the freight train on the same track of the other station stands for one of another player; here it is put before the engine
        let place = simulation
            .vehicles()
            .vehicle(engine)
            .expect("there")
            .state
            .frame
            .position;
        let mut others: Vec<(f64, VehicleId)> = simulation
            .vehicles()
            .vehicles()
            .filter(|vehicle| !simulation.vehicles().same_train(engine, vehicle.id()))
            .map(|vehicle| (vehicle.state.frame.position.distance(place), vehicle.id()))
            .collect();
        others.sort_by(|one, other| one.0.total_cmp(&other.0));
        let other = others.first().expect("there are more trains").1;
        assert!(simulation.take_strikes().is_empty());
        let strike = simulation
            .strike_between((engine, End::Front), (other, End::Rear), 8.0)
            .expect("both are there");
        assert!(strike.impulse > 0.0 && strike.mass > strike.other_mass * 0.01);
        let speed = |simulation: &Simulation| {
            let body = simulation.vehicles().fleet().vehicle(engine).expect("there");
            body.state.body.velocity
        };
        let before = speed(&simulation);
        assert!(simulation.take_strike(&strike, strike.impulse));
        let change = speed(&simulation) - before;
        assert!((change + strike.impulse / strike.mass).abs() < 1e-9, "{change}");
        // a train another machine moves isn't pushed here
        simulation.rail.vehicles.set_replica(engine, true);
        assert!(!simulation.take_strike(&strike, 1.0));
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
