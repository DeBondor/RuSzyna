// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/fiz.cpp, tests/unit/drive.cpp
//! Vehicles for the tests of the diesel engines, and their driver: the definitions of the tests of the original, read by
//! the parser of the game with some keys changed, and the actions its driver starts and drives them with.

use std::io;
use std::sync::Arc;

use rsz_brakes::HandlePosition;
use rsz_core::VehicleId;
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, FizDef, Start, read_fiz};

use crate::commands::VehicleCommand;
use crate::controllers::{positions, rows};
use crate::definition::VehicleDefinition;
use crate::fleet::{FrameTime, Turn};
use crate::rig::Rig;
use crate::settings::Settings;
use crate::state::VehicleState;
use crate::types::{HAND_BRAKE_NOTCHES, Relays, Scope};
use crate::vehicle::Placement;

pub const SM31_BOOK: &str = include_str!("../fixtures/sm31_book.fiz");
pub const DIESEL_ELECTRIC: &str = include_str!("../fixtures/diesel_electric.fiz");
pub const DIESEL_SHUNTER: &str = include_str!("../fixtures/diesel_shunter.fiz");
pub const CAB_VEHICLE: &str = include_str!("../fixtures/cab_vehicle.fiz");
pub const WAGON: &str = include_str!("../fixtures/wagon.fiz");
const GENERATOR: &str = include_str!("../fixtures/sm31_generator.txt");
const BALANCE: &str = include_str!("../fixtures/sm31_balance.txt");

/// How the vehicles of a train are joined.
const TRAIN: Couplings = Couplings::COUPLER
    .with(Couplings::BRAKE_HOSE)
    .with(Couplings::MAIN_HOSE);

/// The step of the tests \[s\].
pub const STEP: f64 = 0.01;

/// The lines of numbers of a file of the tests.
fn numbers(text: &str) -> impl Iterator<Item = Vec<f64>> + '_ {
    text.lines()
        .filter(|line| !line.starts_with("//") && !line.is_empty())
        .map(|line| line.split(' ').map(|word| word.parse().unwrap()).collect())
}

/// The voltage of the generator of the SM31 by its current: position, current, voltage.
pub fn generator_points() -> Vec<(i32, f64, f64)> {
    numbers(GENERATOR)
        .map(|row| (row[0] as i32, row[1], row[2]))
        .collect()
}

/// The table of one position of it.
pub fn generator_table(position: i32) -> Vec<(f64, f64)> {
    generator_points()
        .into_iter()
        .filter(|point| point.0 == position)
        .map(|point| (point.1, point.2))
        .collect()
}

/// The balance of the circuit of the SM31 by the solver of its model: position, speed \[km/h\], stage of the field
/// shunting, current \[A\], force \[N\].
pub fn balance_points() -> Vec<Vec<f64>> {
    numbers(BALANCE).collect()
}

/// A definition as text, to change its keys.
#[derive(Clone)]
pub struct Fiz(Vec<String>);

struct OneFile(Vec<u8>);

impl Files for OneFile {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        if path.ends_with("test.fiz") {
            Ok(FileBytes::new(self.0.clone()))
        } else {
            Err(io::ErrorKind::NotFound.into())
        }
    }
}

impl Fiz {
    pub fn of(text: &str) -> Self {
        Self(text.lines().map(str::to_owned).collect())
    }

    /// A definition the original proposes for one of its locomotives, below `docs` of its sources in `RSZ_CPP_DIR`; none
    /// without them.
    pub fn proposed(path: &str) -> Option<Self> {
        let sources = crate::sources::sources()?;
        let text = std::fs::read(sources.join("docs").join(path)).ok()?;
        Some(Self::of(&String::from_utf8_lossy(&text)))
    }

    fn section(&self, name: &str) -> Option<usize> {
        self.0.iter().position(|line| {
            line.strip_prefix(name)
                .is_some_and(|rest| rest.starts_with([':', '.']))
        })
    }

    /// Sets a key of a section, which the definition needs to have.
    pub fn set(mut self, section: &str, key: &str, value: impl std::fmt::Display) -> Self {
        let line = self.section(section).unwrap();
        let line = &mut self.0[line];
        let start = format!(" {key}=");
        let entry = format!("{start}{value}");
        *line = match line.find(&start) {
            Some(at) => {
                let end = line[at + 1..]
                    .find(' ')
                    .map_or(line.len(), |length| at + 1 + length);
                format!("{}{entry}{}", &line[..at], &line[end..])
            }
            None => format!("{line}{entry}"),
        };
        self
    }

    /// The same with several keys of `Engine:`.
    pub fn engine(self, keys: &[(&str, &str)]) -> Self {
        keys.iter()
            .fold(self, |fiz, (key, value)| fiz.set("Engine", key, value))
    }

    /// Puts a table at the end, in place of one with its name.
    pub fn table(mut self, name: &str, closing: &str, rows: &[&str]) -> Self {
        if let Some(first) = self.section(name) {
            let last = self.0[first..].iter().position(|line| line == closing).unwrap();
            self.0.drain(first..=first + last);
        }
        self.0.push(format!("{name}:"));
        self.0.extend(rows.iter().map(|row| (*row).to_owned()));
        self.0.push(closing.to_owned());
        self
    }

    /// A line more at the end.
    pub fn push(&mut self, line: &str) {
        self.0.push(line.to_owned());
    }

    pub fn build(&self) -> Arc<VehicleDefinition> {
        self.build_with(|_| {})
    }

    /// With something changed the text can't say in short.
    pub fn build_with(&self, change: impl FnOnce(&mut FizDef)) -> Arc<VehicleDefinition> {
        let files = OneFile(self.0.join("\r\n").into_bytes());
        let mut fiz = read_fiz(&files, "", "test.fiz", &Diagnostics::default()).unwrap();
        change(&mut fiz);
        VehicleDefinition::new("test", fiz).unwrap()
    }
}

/// The book's definition with the characteristic of the generator: the excitation at once, no load regulator.
pub fn sm31_generator() -> Fiz {
    let rows: Vec<String> = generator_points()
        .iter()
        .map(|point| format!("{} {} {}", point.0, point.1, point.2))
        .collect();
    let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
    Fiz::of(SM31_BOOK).table("DEGenUI", "END-DGU", &rows)
}

/// And with the exciter and the load regulator of the book.
pub fn sm31_regulated() -> Fiz {
    sm31_generator().engine(&[("GenExcitationTime", "0.35"), ("LoadRegulatorTime", "9")])
}

/// The relays of `RelayType=3` with the generator, its exciter and its load regulator.
pub fn sm31_driven() -> Fiz {
    sm31_regulated().engine(&[
        ("RelayType", "3"),
        ("ShuntCurrentBlock", "272.5"),
        ("ShuntCurrentRelease", "180"),
        ("ShuntDelay", "3"),
        ("ShuntSpeedHysteresis", "2"),
    ])
}

/// A train on a level track with its first vehicle driven.
pub struct Bench {
    pub rig: Rig,
    /// The one with the driver.
    pub id: VehicleId,
    /// Its brake pipe is kept at this pressure \[bar\], as another locomotive would.
    pub brake_pipe: Option<f64>,
}

impl Bench {
    /// One vehicle at a speed \[km/h\], with its crew in the front cab.
    pub fn new(fiz: &Fiz, speed: f64) -> Self {
        Self::with(Settings::default(), fiz, speed)
    }

    pub fn with(settings: Settings, fiz: &Fiz, speed: f64) -> Self {
        Self::put(settings, fiz.build(), speed)
    }

    pub fn put(settings: Settings, definition: Arc<VehicleDefinition>, speed: f64) -> Self {
        Self::place(settings, definition, speed, speed != 0.0)
    }

    /// Standing, with its air in and its brakes released.
    pub fn ready(fiz: &Fiz) -> Self {
        Self::place(Settings::default(), fiz.build(), 0.0, true)
    }

    fn place(settings: Settings, definition: Arc<VehicleDefinition>, speed: f64, ready: bool) -> Self {
        let mut rig = Rig::with(settings, 1);
        rig.track.friction = 0.15;
        let id = rig.add(
            "engine",
            definition,
            &Placement {
                velocity: speed / 3.6,
                cab: 1,
                ready,
                ..Placement::default()
            },
            0.0,
            false,
        );
        Self {
            rig,
            id,
            brake_pipe: None,
        }
    }

    /// Puts wagons down behind it, joined and with their brakes released.
    pub fn add_wagons(&mut self, fiz: &Fiz, count: usize) {
        let definition = fiz.build();
        for number in 0..count {
            self.rig.add(
                &format!("wagon {number}"),
                Arc::clone(&definition),
                &Placement::default(),
                0.0,
                false,
            );
            assert!(self.rig.join_last(TRAIN));
        }
    }

    pub fn state(&self) -> &VehicleState {
        self.rig.state(self.id)
    }

    pub fn state_mut(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.id).state
    }

    pub fn definition(&self) -> &VehicleDefinition {
        self.rig.fleet.vehicle(self.id).unwrap().definition()
    }

    /// The revolutions of the engine \[1/min\].
    pub fn rpm(&self) -> f64 {
        60.0 * self.state().traction.revolutions
    }

    /// The speed \[km/h\].
    pub fn speed(&self) -> f64 {
        self.state().body.velocity * 3.6
    }

    pub fn is_running(&self) -> bool {
        self.state().traction.main.line_breaker.closed
    }

    pub fn is_max_power(&self) -> bool {
        positions::is_max_power(self.definition(), self.state())
    }

    pub fn turn<R>(&mut self, work: impl FnOnce(&mut Turn<'_, '_>) -> R) -> R {
        self.rig.fleet.with_turn(self.id, work).unwrap()
    }

    /// Whether the command changed anything; one refused didn't.
    pub fn command(&mut self, command: VehicleCommand) -> bool {
        self.rig.fleet.command(self.id, command).unwrap()
    }

    pub fn attend(&mut self) {
        if self.state().security.protection.security.is_blinking() {
            self.command(VehicleCommand::SecuritySystemReset);
        }
    }

    pub fn step(&mut self) {
        if let Some(pressure) = self.brake_pipe {
            self.state_mut().air.brake_pipe.reservoir.fill(pressure);
        }
        self.rig.step(FrameTime::of_steps(1));
    }

    /// Goes on for whole seconds, the driver answering the vigilance.
    pub fn drive(&mut self, seconds: u32) {
        for _ in 0..seconds {
            self.attend();
            self.rig.run(1.0);
        }
    }

    /// Goes on with the speed \[km/h\] held, as on a roller rig; `each` sees the vehicle after every step.
    pub fn hold_with(&mut self, speed: f64, seconds: f64, mut each: impl FnMut(&mut Self, f64)) {
        let steps = (seconds / STEP).round() as u32;
        for step in 0..steps {
            if step % 100 == 0 {
                self.attend();
            }
            self.set_speed(speed);
            self.step();
            each(self, f64::from(step + 1) * STEP);
        }
    }

    pub fn hold(&mut self, speed: f64, seconds: f64) {
        self.hold_with(speed, seconds, |_, _| {});
    }

    pub fn set_speed(&mut self, speed: f64) {
        let diameter = self.definition().wheel_diameter();
        let body = &mut self.state_mut().body;
        body.velocity = speed / 3.6;
        body.speed = speed.abs();
        body.wheels.revolutions = body.velocity / (std::f64::consts::PI * diameter);
    }

    pub fn release_brakes(&mut self) {
        let position = self.state().air.brakes.handle.position(HandlePosition::Running);
        self.command(VehicleCommand::BrakeLevelSet { position });
        self.command(VehicleCommand::DecLocalBrakeLevel { speed: 10.0 });
        self.command(VehicleCommand::SpringBrakeActivate { on: false });
        for id in self.rig.fleet.ids() {
            let _ = self.rig.fleet.command(
                id,
                VehicleCommand::DecManualBrakeLevel {
                    speed: HAND_BRAKE_NOTCHES,
                },
            );
        }
    }

    pub fn forward(&mut self) {
        for _ in 0..3 {
            if self.state().controllers.direction > 0 {
                break;
            }
            self.command(VehicleCommand::DirectionForward);
        }
    }

    /// The battery, the pumps and the heater.
    pub fn prepare(&mut self) {
        let scope = Scope::Consist;
        for command in [
            VehicleCommand::BatterySwitch { on: true, scope },
            VehicleCommand::CabActivisation { enforce: false },
            VehicleCommand::OilPumpSwitch { on: true, scope },
            VehicleCommand::WaterPumpBreakerSwitch { on: true, scope },
            VehicleCommand::WaterPumpSwitch { on: true, scope },
            VehicleCommand::FuelPumpSwitch { on: true, scope },
        ] {
            self.command(command);
        }
    }

    pub fn water_heater(&mut self) {
        let scope = Scope::Consist;
        self.command(VehicleCommand::WaterHeaterBreakerSwitch { on: true, scope });
        self.command(VehicleCommand::WaterHeaterSwitch { on: true, scope });
    }

    pub fn main_switch(&mut self, on: bool) -> bool {
        self.command(VehicleCommand::MainSwitch {
            on,
            scope: Scope::Consist,
        })
    }

    /// The engine started, which it does only with the controller at zero, a mechanical one at its first position with
    /// fuel.
    fn close_line_breaker(&mut self) {
        while self.command(VehicleCommand::DecMainCtrl { speed: 2 }) {}
        self.command(VehicleCommand::DecScndCtrl { speed: 2 });
        self.command(VehicleCommand::RelayReset {
            relays: Relays::MAIN_GROUND
                .with(Relays::MOTOR_OVERLOAD)
                .with(Relays::CONVERTER_PRIMARY),
            scope: Scope::Consist,
        });
        if self.definition().engine() == EngineKind::DieselEngine {
            while rows::resistors(self.definition(), self.state().controllers.main).motors == 0
                && self.command(VehicleCommand::IncMainCtrl { speed: 1 })
            {}
        }
        self.main_switch(true);
    }

    fn auxiliaries(&mut self) {
        let scope = Scope::Consist;
        self.command(VehicleCommand::ConverterSwitch { on: true, scope });
        self.command(VehicleCommand::CompressorSwitch { on: true, scope });
    }

    fn is_ready(&self) -> bool {
        let state = self.state();
        let reservoir = self.definition().fiz.air.main_reservoir_volume;
        let air = reservoir <= 0.0 || state.air.main_pipe.pressure >= 4.5;
        let converter = self.definition().fiz.control.starts.converter != Start::Manual
            || state.electrics.converter.running;
        self.is_running() && air && converter
    }

    /// Starts the engine and gets the air, an action of the driver a second. Returns whether it got ready in time.
    pub fn start_up(&mut self, seconds: u32) -> bool {
        let mut auxiliaries = false;
        for _ in 0..seconds {
            self.prepare();
            self.water_heater();
            self.forward();
            if self.is_running() {
                self.auxiliaries();
                auxiliaries = true;
            } else {
                self.close_line_breaker();
            }
            self.drive(1);
            if auxiliaries && self.is_ready() {
                return true;
            }
        }
        false
    }

    /// Started, the brakes off, the direction forward.
    pub fn started(fiz: &Fiz, speed: f64) -> Self {
        let mut bench = Self::new(fiz, speed);
        assert!(bench.start_up(300), "the vehicle didn't get ready");
        bench.release_brakes();
        bench.forward();
        bench
    }

    pub fn notch(&mut self, up: i32) -> bool {
        if up >= 0 {
            self.command(VehicleCommand::IncMainCtrl { speed: up })
        } else {
            self.command(VehicleCommand::DecMainCtrl { speed: -up })
        }
    }

    fn contactors(&self) -> bool {
        self.state().traction.main.contactors.closed
    }

    /// The controller to its first position, waiting there for the line contactors, then a notch a second to full power.
    pub fn notch_up(&mut self) {
        self.notch(1);
        for _ in 0..90 {
            if self.contactors() {
                break;
            }
            self.drive(1);
        }
        for _ in 0..60 {
            if self.is_max_power() {
                break;
            }
            self.notch(1);
            self.drive(1);
        }
    }

    /// The same with the speed held.
    pub fn notch_up_held(&mut self, speed: f64) {
        self.notch(1);
        for _ in 0..90 {
            if self.contactors() {
                break;
            }
            self.hold(speed, 1.0);
        }
        for _ in 0..60 {
            if self.is_max_power() {
                break;
            }
            self.notch(1);
            self.hold(speed, 1.0);
        }
    }
}

/// Whether two numbers are within a share of each other.
#[track_caller]
pub fn near(value: f64, wanted: f64, share: f64) {
    assert!(
        (value - wanted).abs() <= share * (1.0 + value.abs().max(wanted.abs())),
        "{value} isn't near {wanted}"
    );
}
