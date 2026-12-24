// SPDX-License-Identifier: MPL-2.0
//! What the tests of the cab on a real installation share: vehicles with their cabs, and a newcomer who does what the assistant says.
#![allow(dead_code)] // each test takes its part

use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_cab::guide::{Act, Advice, Goal, Step};
use rsz_cab::{Cab, CabInput, CabKit, CabParts, CabSettings, Crew, Standing, Surroundings};
use rsz_core::{End, VehicleId};
use rsz_input::{Command, Language, Phase};
use rsz_model::{LoadOptions, Model};
use rsz_physics::rig::Rig;
use rsz_physics::state::Driver;
use rsz_physics::{FrameTime, Placement, VehicleDefinition};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::cab::{CabDef, CabModel};
use rsz_vehicle_def::fiz::Couplings;
use rsz_vehicle_def::{VehicleDef, VehicleSource, read_vehicle};

/// The files of a folder.
pub struct Disk(pub PathBuf);

impl Files for Disk {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        std::fs::read(self.0.join(path)).map(FileBytes::new)
    }
}

/// The installation, if there is one.
pub fn installation() -> Option<PathBuf> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from);
    let found = folder.filter(|path| path.is_dir());
    if found.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set: nothing to test");
    }
    found
}

/// The vehicles below a folder which have both of their files, by their folders.
pub fn definitions(root: &Path) -> BTreeMap<String, Vec<String>> {
    let mut folders: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("mmd"))
        {
            continue;
        }
        let has_physics = path.with_extension("fiz").is_file();
        let below = path.strip_prefix(root).ok().map(|below| below.with_extension(""));
        if let Some(below) = below.as_deref().and_then(Path::to_str).filter(|_| has_physics) {
            let below = below.replace('\\', "/");
            let folder = below.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned();
            folders.entry(folder).or_default().push(below);
        }
    }
    folders
}

/// Reads a vehicle by its path below `dynamic`, without an ending.
pub fn vehicle(disk: &Disk, path: &str) -> io::Result<VehicleDef> {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folder = format!("dynamic/{folder}/");
    let source = VehicleSource {
        folder: &folder,
        type_name: name,
        name,
        skin: "none",
    };
    read_vehicle(disk, source, None, &Diagnostics::default())
}

/// The models read already, or the reason there is none.
pub type Models = BTreeMap<String, Option<Arc<Model>>>;

fn model(
    disk: &Disk,
    folder: &str,
    name: &str,
    moved: &HashSet<String>,
    models: &mut Models,
) -> Option<Arc<Model>> {
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let path = format!("{folder}{stem}").to_ascii_lowercase();
    let load = || {
        let moves = |submodel: &str| moved.contains(&submodel.to_ascii_lowercase());
        let options = LoadOptions::vehicle(&moves);
        Model::load(disk, &path, &options, &Diagnostics::default())
            .ok()
            .map(Arc::new)
    };
    models.entry(path.clone()).or_insert_with(load).clone()
}

/// The cabs of a vehicle with the submodels of their models.
pub fn kit(disk: &Disk, def: &VehicleDef, models: &mut Models) -> Arc<CabKit> {
    let mut parts = Vec::new();
    for place in rsz_vehicle_def::cab::CabPlace::ALL {
        let Some(cab) = def.mmd.cabs.get(place) else {
            continue;
        };
        parts.push((place, parts_of(disk, def, cab, models)));
    }
    CabKit::new(&def.mmd, |wanted, _| {
        let found = parts.iter().find(|(place, _)| *place == wanted);
        found.map(|(_, parts)| parts.clone()).unwrap_or_default()
    })
}

fn parts_of(disk: &Disk, def: &VehicleDef, cab: &CabDef, models: &mut Models) -> CabParts {
    let moved = cab
        .controls
        .iter()
        .map(|control| control.gauge.submodel.to_ascii_lowercase())
        .collect();
    let outside = model(disk, &def.folder, &def.mmd.models.main, &moved, models);
    let own = match &cab.model {
        CabModel::File(name) => model(disk, &def.folder, name, &moved, models),
        CabModel::Vehicle => outside.clone(),
        CabModel::Unchanged => None,
    };
    CabParts::of_models(own.as_deref(), outside.as_deref())
}

/// Vehicles joined, the first of them with somebody in its front cab, cold.
pub struct Trip {
    pub rig: Rig,
    pub vehicles: Vec<VehicleId>,
    pub cab: Cab,
    pub time: f64,
    /// What was done, with the time.
    pub log: Vec<(f64, String)>,
    held: Option<Command>,
    pressed: Option<Command>,
}

/// How long a frame lasts, in steps of the physics.
const STEPS: u32 = 2;

impl Trip {
    /// Of definitions and the cabs of the first.
    pub fn new(
        definitions: &[Arc<VehicleDefinition>],
        kit: Arc<CabKit>,
        couplings: Couplings,
        voltage: f64,
    ) -> Self {
        let mut rig = Rig::new();
        rig.voltage = voltage;
        let vehicles: Vec<_> = (definitions.iter().enumerate())
            .map(|(at, definition)| {
                let placement = Placement {
                    cab: i32::from(at == 0),
                    ready: false,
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
        rig.step(FrameTime::of_steps(1));
        // as the crew of the world does it for whoever drives
        rig.vehicle_mut(vehicles[0]).state.driver = Some(Driver {
            person: true,
            primary: true,
        });
        let settings = CabSettings::default();
        let cab = Cab::enter(&mut rig.fleet, vehicles[0], kit, Crew::Person, settings)
            .expect("the vehicle is there");
        Self {
            rig,
            vehicles,
            cab,
            time: 0.0,
            log: Vec::new(),
            held: None,
            pressed: None,
        }
    }

    fn send(&mut self, command: Command, phase: Phase) {
        self.cab
            .receive(&CabInput::new(command, phase), &mut self.rig.fleet);
    }

    /// One frame with nothing else than the hands which hold.
    pub fn frame(&mut self) {
        if let Some(command) = self.held {
            self.send(command, Phase::Repeat);
        }
        let frame = FrameTime::of_steps(STEPS);
        let around = Surroundings {
            second: (self.time % 60.0) as u8,
            ..Surroundings::default()
        };
        self.cab.update(&mut self.rig.fleet, &around, frame.total());
        self.rig.step(frame);
        self.time += frame.total();
        if let Some(command) = self.pressed.take() {
            self.send(command, Phase::Release);
        }
        drop(self.cab.take_orders());
        drop(self.cab.take_requests());
        drop(self.cab.noise_mut().take_cues());
    }

    /// Presses a key.
    pub fn press(&mut self, command: Command) {
        self.send(command, Phase::Press);
    }

    /// Lets it go.
    pub fn release(&mut self, command: Command) {
        self.send(command, Phase::Release);
    }

    /// Lets some time go by \[s\].
    pub fn wait(&mut self, seconds: f64) {
        let end = self.time + seconds;
        while self.time < end {
            self.frame();
        }
    }

    /// The speed \[km/h\].
    pub fn speed(&self) -> f64 {
        self.rig.state(self.vehicles[0]).body.speed
    }

    /// Does what the assistant says, looking at it a few times a second, until `done` or the time is over. Returns the last advice.
    pub fn follow(&mut self, goal: Goal, most: f64, done: impl Fn(&Self, &Advice) -> bool) -> Option<Advice> {
        let end = self.time + most;
        let mut last = None;
        let mut frames = 0_u32;
        while self.time < end {
            if frames.is_multiple_of(12) {
                let advice = self.cab.advise(goal, &mut self.rig.fleet)?;
                self.note(&advice, last.as_ref());
                if done(self, &advice) {
                    self.let_go();
                    return Some(advice);
                }
                self.act(&advice);
                last = Some(advice);
            }
            frames += 1;
            self.frame();
        }
        self.let_go();
        last
    }

    fn act(&mut self, advice: &Advice) {
        let held = match advice.act {
            Act::Hold(command) => Some(command),
            _ => None,
        };
        if self.held != held {
            self.let_go();
            if let Some(command) = held {
                self.send(command, Phase::Press);
                self.held = held;
            }
        }
        match (advice.act, advice.beside) {
            (Act::Press(command), None) => {
                self.send(command, Phase::Press);
                self.pressed = Some(command);
            }
            // he walks there and back in no time
            (Act::Press(command), Some(vehicle)) => {
                for phase in [Phase::Press, Phase::Release] {
                    let standing = Standing::Outside(Some((vehicle, End::Front)));
                    let input = CabInput {
                        standing,
                        ..CabInput::new(command, phase)
                    };
                    self.cab.receive(&input, &mut self.rig.fleet);
                }
            }
            _ => {}
        }
    }

    fn let_go(&mut self) {
        if let Some(command) = self.held.take() {
            self.send(command, Phase::Release);
        }
    }

    fn note(&mut self, advice: &Advice, last: Option<&Advice>) {
        let is_known = last.is_some_and(|last| last.step == advice.step && last.act == advice.act);
        if is_known && last.is_some_and(|last| last.obstacles == advice.obstacles) {
            return;
        }
        let control = advice.control.map_or("-", |control| {
            { rsz_cab::guide::control_name(control, Language::English) }.leak()
        });
        let line = format!(
            "{:?} {:?} [{control}] {:?}",
            advice.step, advice.act, advice.obstacles
        );
        self.log.push((self.time, line));
    }

    /// The log as text, with its beginning and its end, and the brakes of every vehicle.
    pub fn story(&self) -> String {
        const MOST: usize = 45;
        let skipped = self.log.len().saturating_sub(2 * MOST);
        let shown = self
            .log
            .iter()
            .enumerate()
            .filter(|(at, _)| *at < MOST || *at >= MOST + skipped);
        let lines: String = shown
            .map(|(_, (time, line))| format!("{time:7.1} {line}\n"))
            .collect();
        lines + &self.brakes()
    }

    /// The brakes and the motors of every vehicle.
    pub fn brakes(&self) -> String {
        let vehicles = self.vehicles.iter().map(|id| {
            let air = &self.rig.state(*id).air;
            let (brakes, levers) = (&air.brakes, &air.brakes.levers);
            let (cylinder, pipe, main) = (
                brakes.cylinder_pressure,
                air.brake_pipe.pressure,
                air.main_pipe.pressure,
            );
            let (hand, handle) = (levers.hand_brake, levers.handle_smooth);
            let state = self.rig.state(*id);
            let (body, traction) = (&state.body, &state.traction);
            let (speed, pull, main) = (body.speed, body.smooth_acceleration, main);
            let (current, most, force) = (traction.motor_current, traction.max_current, traction.force);
            format!(
                "    0.0 cylinder {cylinder:.2} pipe {pipe:.2} main {main:.2} hand {hand} handle {handle} \
                 speed {speed:.2} acceleration {pull:.2} current {current:.0} of {most} force {force:.0} \
                 controller {}\n",
                state.controllers.main
            )
        });
        vehicles.collect()
    }
}

/// From cold to moving, by the assistant alone. Gives the time it was ready at and the one it moved at, with the story.
pub fn from_cold_to_moving(trip: &mut Trip) -> Result<(f64, f64), String> {
    let most = 900.0;
    trip.follow(Goal::Ready, most, |_, advice| {
        matches!(advice.step, Step::Ready | Step::Stuck)
    });
    let ready = trip.time;
    let last = trip.follow(Goal::Moving, 180.0, |trip, advice| {
        trip.speed() > 5.0 || advice.step == Step::Stuck
    });
    if trip.speed() > 5.0 {
        Ok((ready, trip.time))
    } else {
        Err(format!(
            "it doesn't move, the last advice is {last:?}:\n{}",
            trip.story()
        ))
    }
}
