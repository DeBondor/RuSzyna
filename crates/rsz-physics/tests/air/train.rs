// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/vehicle.cpp, tests/unit/consist.cpp, tests/unit/drive.cpp
//! The trains of the original's tests: vehicles of a definition written as text, one behind another, with the pipe or the main
//! reservoir of some of them held at a pressure.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;

use rsz_brakes::{BrakeDelays, HandlePosition};
use rsz_core::{End, VehicleId};
use rsz_physics::air::state::{AirState, BrakeState};
use rsz_physics::rig::Rig;
use rsz_physics::{
    Driver, FrameTime, Placement, Settings, Turn, Vehicle, VehicleCommand, VehicleDefinition, VehicleState,
};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{Couplings, LocalBrakeKind, read_fiz};

use crate::support;

/// The strength of the independent brake which puts it on or off fully (`LocalBrakePosNo`).
pub const FULL_LEVER: f32 = 10.0;
/// All notches of the hand brake (`ManualBrakePosNo`).
pub const ALL_NOTCHES: i32 = 20;
/// The hook and the brake hose alone, as with coupling 3 of a scenery.
pub const HOOK_AND_BRAKE_HOSE: Couplings = Couplings::COUPLER.with(Couplings::BRAKE_HOSE);
/// Everything there is, as within a unit.
pub const FULL_COUPLING: Couplings = HOOK_AND_BRAKE_HOSE
    .with(Couplings::MAIN_HOSE)
    .with(Couplings::CONTROL)
    .with(Couplings::GANGWAY)
    .with(Couplings::HEATING)
    .with(Couplings::PERMANENT)
    .with(Couplings::POWER_110V)
    .with(Couplings::POWER_24V)
    .with(Couplings::HIGH_VOLTAGE);

/// The definition of a vehicle as text, which a test changes key by key.
#[derive(Clone)]
pub struct Text(Vec<(String, Vec<(String, String)>)>);

impl Text {
    /// The passenger wagon of the original's tests (tests/unit/data/wagon.json): 42.2 t, a KE distributor, disc brakes.
    pub fn wagon() -> Self {
        let lines = [
            "Param. Category=train M=42200 Vmax=120",
            "Dimensions: L=26.8 H=4.7 W=2.88 Cx=0.15",
            "Wheels: D=0.96 Tw=1.435 Axle=2'2' Ad=2.5 Bd=19.5 Rmin=80 BearingType=Roll",
            "Brake: BrakeValve=KE NBpA=6 MBF=15 MaxBP=3.8 TareMaxBP=2.3 BCN=12 BCR=0.127 BCD=0.04 BCM=1.5 BCS=1.2 BSA=0 BM=Disk1 \
             BVV=125",
            "BuffCoupl. CType=Screw kB=9200 DmaxB=0.11 FmaxB=320 kC=4500 DmaxC=0.1 FmaxC=850 beta=0.58 AllowedFlag=115",
            "Cntrl. BrakeSystem=Pneumatic LocalBrake=ManualBrake BrakeDelays=P MaxBPMass=63",
        ];
        Self::of(&lines)
    }

    /// Of the lines of a definition: a section each, its name with its dot or colon, then its keys.
    pub fn of(lines: &[&str]) -> Self {
        let section = |line: &&str| {
            let mut words = line.split_whitespace();
            let name = words.next().unwrap_or_default().to_owned();
            let keys = words.filter_map(|word| word.split_once('='));
            (
                name,
                keys.map(|(key, value)| (key.to_owned(), value.to_owned()))
                    .collect(),
            )
        };
        Self(lines.iter().map(section).collect())
    }

    /// Sets a key of a section, given with its dot or colon.
    pub fn set(mut self, section: &str, key: &str, value: impl ToString) -> Self {
        let value = value.to_string();
        let at = self.0.iter().position(|(name, _)| name == section);
        let at = at.unwrap_or_else(|| {
            self.0.push((section.to_owned(), Vec::new()));
            self.0.len() - 1
        });
        let keys = &mut self.0[at].1;
        match keys.iter_mut().find(|(name, _)| name == key) {
            Some((_, there)) => *there = value,
            None => keys.push((key.to_owned(), value)),
        }
        self
    }

    /// Drops a key.
    pub fn without(mut self, section: &str, key: &str) -> Self {
        for (name, keys) in &mut self.0 {
            if name == section {
                keys.retain(|(name, _)| name != key);
            }
        }
        self
    }

    /// Reads it as the game reads a file.
    pub fn read(&self) -> Arc<VehicleDefinition> {
        struct One(String);
        impl Files for One {
            fn open(&self, _path: &str) -> io::Result<FileBytes> {
                Ok(FileBytes::new(self.0.clone().into_bytes()))
            }
        }
        let mut text = String::new();
        for (section, keys) in &self.0 {
            text += section;
            for (key, value) in keys {
                text += &format!(" {key}={value}");
            }
            text += "\n";
        }
        let fiz = read_fiz(&One(text), "test/", "test.fiz", &Diagnostics::default()).unwrap();
        VehicleDefinition::new("test", fiz).unwrap()
    }
}

/// The files of the installation with keys of some sections changed, as (section with its dot or colon, key, value). With an
/// empty key the value is the whole of a section the file doesn't have.
struct Changed<'a> {
    disk: support::Disk,
    changes: &'a [(&'a str, &'a str, &'a str)],
    /// The file the new sections go to, not one it includes.
    root: &'a str,
    done: Cell<usize>,
}

impl Files for Changed<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let bytes = self.disk.open(path)?;
        // a byte is a character here, whatever it means, so that nothing else changes
        let text: String = bytes.as_slice().iter().map(|&byte| char::from(byte)).collect();
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        for line in &mut lines {
            for (section, key, value) in self.changes.iter().filter(|(_, key, _)| !key.is_empty()) {
                if line.trim_start().starts_with(section) {
                    let words = line
                        .split_whitespace()
                        .filter(|word| !word.starts_with(&format!("{key}=")));
                    *line = words
                        .chain([format!("{key}={value}").as_str()])
                        .collect::<Vec<_>>()
                        .join(" ");
                    self.done.set(self.done.get() + 1);
                }
            }
        }
        if path.ends_with(self.root) {
            for (section, _, value) in self.changes.iter().filter(|(_, key, _)| key.is_empty()) {
                lines.push(format!("{section} {value}"));
                self.done.set(self.done.get() + 1);
            }
        }
        let bytes = lines
            .join("\n")
            .chars()
            .map(|letter| letter as u8)
            .collect::<Vec<u8>>();
        Ok(FileBytes::new(bytes))
    }
}

/// The definition of a vehicle of the installation with some keys changed.
pub fn changed(path: &str, changes: &[(&str, &str, &str)]) -> Option<Arc<VehicleDefinition>> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folder = format!("dynamic/{folder}/");
    let file = format!("{name}.fiz");
    let files = Changed {
        disk: support::Disk(support::folder("RSZ_MASZYNA_DIR")?),
        changes,
        root: &file,
        done: Cell::new(0),
    };
    let fiz = read_fiz(&files, &folder, &file, &Diagnostics::default()).unwrap();
    assert!(files.done.get() >= changes.len(), "{path} has no such sections");
    Some(VehicleDefinition::new(name, fiz).unwrap())
}

/// The definition of a Polish vehicle of the installation as it is.
pub fn real(path: &str) -> Option<Arc<VehicleDefinition>> {
    changed(&format!("pkp/{path}"), &[])
}

/// Vehicles in a line, stepped as those of the original's tests are.
pub struct Train {
    pub rig: Rig,
    pub ids: Vec<VehicleId>,
    /// The length of a step \[s\].
    pub dt: f64,
    pipes: BTreeMap<usize, f64>,
    reservoirs: BTreeMap<usize, f64>,
}

/// The settings of a game whose vehicles don't fall asleep held by their brakes. The tests of the original step a vehicle whether
/// it sleeps or not, which the rig, as the game, doesn't.
pub fn always_stepped() -> Settings {
    Settings {
        rest_when_held: false,
        ..Settings::default()
    }
}

impl Train {
    pub fn new() -> Self {
        Self::with(always_stepped())
    }

    pub fn with(settings: Settings) -> Self {
        Self {
            rig: Rig::with(settings, 1),
            ids: Vec::new(),
            dt: 0.01,
            pipes: BTreeMap::new(),
            reservoirs: BTreeMap::new(),
        }
    }

    /// One vehicle standing, braked.
    pub fn of(definition: Arc<VehicleDefinition>) -> Self {
        Self::running(definition, 0.0)
    }

    /// One vehicle at a speed \[km/h\], ready to depart unless that is 0.
    pub fn running(definition: Arc<VehicleDefinition>, speed: f64) -> Self {
        let mut train = Self::new();
        train.add(definition, 0, Couplings::default(), speed);
        train
    }

    /// Puts a vehicle down behind the last one and joins it, with a driver in a cab (1 the front one) or nobody (0). One with a
    /// speed is ready to depart, and a driver keeps one on standby on its independent brake.
    pub fn add(
        &mut self,
        definition: Arc<VehicleDefinition>,
        cab: i32,
        couplings: Couplings,
        speed: f64,
    ) -> usize {
        self.add_apart(definition, cab, couplings, speed, 0.0)
    }

    /// The same so many metres behind the last one.
    pub fn add_apart(
        &mut self,
        definition: Arc<VehicleDefinition>,
        cab: i32,
        couplings: Couplings,
        speed: f64,
        gap: f64,
    ) -> usize {
        let index = self.ids.len();
        let ready = speed != 0.0;
        let placement = Placement {
            velocity: speed / 3.6,
            cab,
            ready,
            ..Placement::default()
        };
        let id = self
            .rig
            .add(&format!("test{index}"), definition, &placement, gap, false);
        self.ids.push(id);
        if cab != 0 {
            let driver = Driver {
                person: false,
                primary: true,
            };
            self.rig.fleet.set_driver(id, Some(driver));
        }
        if index > 0 && couplings != Couplings::default() {
            assert!(self.rig.join_last(couplings));
        }
        // what comes after the vehicle is put down in the original (TDynamicObject::Init)
        let position = if ready && cab != 0 {
            HandlePosition::Running
        } else {
            HandlePosition::CutOff
        };
        let position = self.position(index, position).floor();
        let driven = ready && cab != 0 && speed < 1.0;
        let local = self.vehicle(index).definition().fiz.brakes.local;
        self.vehicle_mut(index).state.air.brakes.levers.handle = position as i32;
        self.handle(index, position);
        if driven && local != LocalBrakeKind::Manual {
            self.command(index, VehicleCommand::IncLocalBrakeLevel { speed: FULL_LEVER });
            if self.vehicle(index).definition().fiz.control.eim_emergency {
                self.command(index, VehicleCommand::DecLocalBrakeLevel { speed: 1.0 });
            }
        }
        index
    }

    /// Keeps the brake pipe of a vehicle at a pressure, as a locomotive coupled with it would.
    pub fn hold_pipe(&mut self, index: usize, pressure: f64) {
        self.pipes.insert(index, pressure);
    }

    /// Leaves the brake pipe of a vehicle alone again.
    pub fn let_pipe_go(&mut self, index: usize) {
        self.pipes.remove(&index);
    }

    /// Keeps the main reservoir of a vehicle at a pressure, as its compressor would.
    pub fn hold_reservoir(&mut self, index: usize, pressure: f64) {
        self.reservoirs.insert(index, pressure);
    }

    pub fn step(&mut self) {
        self.fill_held();
        self.rig.step(FrameTime {
            dt: self.dt,
            steps: 1,
        });
    }

    /// The pressures which are held, before a step.
    pub fn fill_held(&mut self) {
        for (&index, &pressure) in &self.pipes {
            self.rig
                .vehicle_mut(self.ids[index])
                .state
                .air
                .brake_pipe
                .reservoir
                .fill(pressure);
        }
        for (&index, &pressure) in &self.reservoirs {
            let vehicle = self.rig.vehicle_mut(self.ids[index]);
            let volume = vehicle.definition().fiz.air.main_reservoir_volume;
            if volume > 0.0 {
                vehicle.state.air.supply.compressed_volume = pressure * volume;
            }
        }
    }

    pub fn run(&mut self, seconds: f64) {
        for _ in 0..(seconds / self.dt).round() as u64 {
            self.step();
        }
    }

    pub fn vehicle(&self, index: usize) -> &Vehicle {
        self.rig.fleet.vehicle(self.ids[index]).unwrap()
    }

    pub fn vehicle_mut(&mut self, index: usize) -> &mut Vehicle {
        self.rig.vehicle_mut(self.ids[index])
    }

    pub fn state(&self, index: usize) -> &VehicleState {
        &self.vehicle(index).state
    }

    pub fn air(&self, index: usize) -> &AirState {
        &self.state(index).air
    }

    pub fn brakes(&self, index: usize) -> &BrakeState {
        &self.air(index).brakes
    }

    /// The pressure in the cylinders \[bar\].
    pub fn cylinder(&self, index: usize) -> f64 {
        self.brakes(index).cylinder_pressure
    }

    /// The pressure in the brake pipe \[bar\].
    pub fn pipe(&self, index: usize) -> f64 {
        self.air(index).brake_pipe.pressure
    }

    /// The speed \[km/h\], less than 0 backwards.
    pub fn speed(&self, index: usize) -> f64 {
        self.state(index).body.velocity * 3.6
    }

    /// The force of all shoes of a vehicle \[N\] (`Fb`).
    pub fn force(&self, index: usize) -> f64 {
        self.state(index).body.forces.braking
    }

    /// Sends a command to a vehicle. Returns whether it did something.
    pub fn command(&mut self, index: usize, command: VehicleCommand) -> bool {
        self.rig.fleet.command(self.ids[index], command).unwrap()
    }

    /// Works on a vehicle as in its turn of a step.
    pub fn turn<R>(&mut self, index: usize, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> R {
        self.rig.fleet.with_turn(self.ids[index], work).unwrap()
    }

    /// Where the driver's valve of a vehicle has a position.
    pub fn position(&self, index: usize, position: HandlePosition) -> f64 {
        self.brakes(index).handle.position(position)
    }

    /// Moves the driver's valve.
    pub fn handle(&mut self, index: usize, position: f64) {
        self.command(index, VehicleCommand::BrakeLevelSet { position });
    }

    /// Moves the driver's valve to where it does this.
    pub fn handle_to(&mut self, index: usize, position: HandlePosition) {
        let position = self.position(index, position);
        self.handle(index, position);
    }

    /// Lets the hand brake go.
    pub fn release_hand_brake(&mut self, index: usize) {
        self.command(index, VehicleCommand::DecManualBrakeLevel { speed: ALL_NOTCHES });
    }

    /// Sets the delay of the brake, unless it is set so.
    pub fn delay(&mut self, index: usize, setting: BrakeDelays) {
        if self.brakes(index).delay_setting != setting {
            assert!(self.command(index, VehicleCommand::BrakeDelaySwitch { setting }));
        }
    }

    /// No air in the pipes, the reservoirs and the distributor, as after standing for weeks.
    pub fn empty(&mut self, index: usize) {
        let air = &mut self.vehicle_mut(index).state.air;
        air.brakes.distributor.empty();
        air.brake_pipe.reservoir.fill(0.0);
        air.brake_pipe.reservoir.act();
        self.empty_main(index);
    }

    /// No air in the main reservoir and its pipe, as after standing dead for some hours.
    pub fn empty_main(&mut self, index: usize) {
        let air = &mut self.vehicle_mut(index).state.air;
        air.main_pipe.reservoir.fill(0.0);
        air.main_pipe.reservoir.act();
        air.supply.compressed_volume = 0.0;
    }

    pub fn detach(&mut self, index: usize, end: End) -> bool {
        self.command(index, VehicleCommand::Dettach { end })
    }
}

/// Whether two numbers are the same but for a share of them, as doctest's `Approx` takes it.
#[track_caller]
pub fn assert_near(value: f64, wanted: f64, share: f64) {
    let room = share * (1.0 + value.abs().max(wanted.abs()));
    assert!((value - wanted).abs() < room, "{value} instead of {wanted}");
}
