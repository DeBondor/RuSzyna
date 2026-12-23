// SPDX-License-Identifier: MPL-2.0
//! A cab on a straight line for the tests: that of the locomotive of our own content, which a test may change.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use rsz_core::VehicleId;
use rsz_input::{Command, Phase};
use rsz_physics::rig::Rig;
use rsz_physics::state::Driver;
use rsz_physics::{FrameTime, Placement, VehicleDefinition, VehicleState};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::cab::{CabPlace, Control, ControlDef, ControlType, Shows};
use rsz_vehicle_def::fiz::{Couplings, FizDef};
use rsz_vehicle_def::mmd::Mmd;
use rsz_vehicle_def::{VehicleDef, VehicleSource, read_vehicle};

use crate::cab::{Cab, CabInput, CabSettings, Crew};
use crate::kit::CabKit;
use crate::parts::CabParts;
use crate::update::Surroundings;

struct Disk(PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The locomotive TEK-4 of our own content.
pub fn locomotive() -> VehicleDef {
    let files = Disk(PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../content/testowo"
    )));
    let source = VehicleSource {
        folder: "dynamic/testowo/",
        type_name: "tek4",
        name: "tek4",
        skin: "none",
    };
    read_vehicle(&files, source, None, &Diagnostics::default()).expect("our own locomotive can be read")
}

/// Adds a control to both cabs.
pub fn add(mmd: &mut Mmd, control: Control, kind: Option<ControlType>) {
    for (place, cab) in [
        (CabPlace::Front, &mut mmd.cabs.front),
        (CabPlace::Rear, &mut mmd.cabs.rear),
    ] {
        let mut def = ControlDef {
            shows: Shows::Control(control),
            cab: place,
            ..ControlDef::default()
        };
        def.gauge.submodel = format!("extra_{}", control.key().trim_end_matches(':'));
        def.gauge.control_type = kind;
        cab.as_mut().expect("a cab").controls.push(def);
    }
}

/// Takes a control out of both cabs.
pub fn remove(mmd: &mut Mmd, control: Control) {
    for cab in [&mut mmd.cabs.front, &mut mmd.cabs.rear].into_iter().flatten() {
        cab.controls
            .retain(|known| known.shows != Shows::Control(control));
    }
}

/// How a control is made in both cabs.
pub fn retype(mmd: &mut Mmd, control: Control, kind: Option<ControlType>) {
    remove(mmd, control);
    add(mmd, control, kind);
}

/// Vehicles in a row with a cab in the first.
pub struct Bench {
    pub rig: Rig,
    pub cab: Cab,
    pub vehicles: Vec<VehicleId>,
    time: f64,
}

impl Bench {
    /// The locomotive alone.
    pub fn new() -> Self {
        Self::changed(|_, _| {})
    }

    /// The same with a change.
    pub fn changed(change: impl Fn(&mut FizDef, &mut Mmd)) -> Self {
        Self::train(1, Couplings(255), change)
    }

    /// Several of them.
    pub fn train(count: usize, couplings: Couplings, change: impl Fn(&mut FizDef, &mut Mmd)) -> Self {
        let mut def = locomotive();
        change(&mut def.fiz, &mut def.mmd);
        for coupler in &mut def.fiz.couplers.0 {
            coupler.allowed = Couplings(255);
        }
        let kit = CabKit::new(&def.mmd, |_, _| CabParts::everything());
        let definition = VehicleDefinition::new("tek4", def.fiz).expect("a vehicle comes of it");
        Self::of(&vec![definition; count], kit, couplings)
    }

    /// Of any vehicles.
    pub fn of(definitions: &[Arc<VehicleDefinition>], kit: Arc<CabKit>, couplings: Couplings) -> Self {
        let mut rig = Rig::new();
        rig.voltage = 3300.0;
        let vehicles: Vec<_> = (definitions.iter().enumerate())
            .map(|(at, definition)| {
                let placement = Placement {
                    cab: i32::from(at == 0),
                    ..Placement::default()
                };
                rig.add(
                    &format!("vehicle {at}"),
                    Arc::clone(definition),
                    &placement,
                    0.0,
                    false,
                )
            })
            .collect();
        if vehicles.len() > 1 {
            rig.join_all(couplings);
        }
        // as the crew of the world does it for whoever drives
        rig.vehicle_mut(vehicles[0]).state.driver = Some(Driver {
            person: true,
            primary: true,
        });
        let settings = CabSettings::default();
        let cab = Cab::enter(&mut rig.fleet, vehicles[0], kit, Crew::Person, settings);
        Self {
            cab: cab.expect("the vehicle is there"),
            rig,
            vehicles,
            time: 0.0,
        }
    }

    /// Gives the cab a command.
    pub fn send(&mut self, input: CabInput) {
        self.cab.receive(&input, &mut self.rig.fleet);
    }

    pub fn press(&mut self, command: Command) {
        self.send(CabInput::new(command, Phase::Press));
    }

    pub fn release(&mut self, command: Command) {
        self.send(CabInput::new(command, Phase::Release));
    }

    /// Pressed and let go.
    pub fn click(&mut self, command: Command) {
        self.press(command);
        self.run(0.05);
        self.release(command);
    }

    /// Pressed, held for a time \[s\] and let go.
    pub fn hold(&mut self, command: Command, seconds: f64) {
        self.press(command);
        self.run(seconds);
        self.release(command);
    }

    /// The time goes on \[s\].
    pub fn run(&mut self, seconds: f64) {
        let frame = FrameTime::of_steps(1);
        for _ in 0..(seconds / frame.total()).round() as usize {
            let around = Surroundings {
                second: (self.time % 60.0) as u8,
                ..Surroundings::default()
            };
            self.cab.update(&mut self.rig.fleet, &around, frame.total());
            self.time += frame.total();
            self.rig.step(frame);
        }
    }

    /// The vehicle the cab is in.
    pub fn state(&self) -> &VehicleState {
        self.rig.state(self.vehicles[0])
    }

    pub fn state_mut(&mut self) -> &mut VehicleState {
        &mut self.rig.vehicle_mut(self.vehicles[0]).state
    }

    /// Where a control is to go.
    pub fn target(&self, control: Control) -> f32 {
        self.cab.panel().gauge(control).expect("the cab has it").target()
    }

    /// The battery on, a pantograph up with its voltage: all that the line breaker needs.
    pub fn powered(mut self) -> Self {
        self.press(Command::BatteryEnable);
        self.release(Command::BatteryEnable);
        let state = self.state_mut();
        state.electrics.pantograph_air.pressure = 5.0;
        self.click(Command::PantographToggleRear);
        self.run(12.0);
        self.reset_relays();
        self
    }

    /// The ground relay fell with the battery off, and the signal of the cab is lit since that came on.
    pub fn reset_relays(&mut self) {
        self.click(Command::ReverserIncrease);
        self.click(Command::MotorOverloadRelayReset);
        self.click(Command::AlerterAcknowledge);
        self.click(Command::ReverserDecrease);
    }
}
