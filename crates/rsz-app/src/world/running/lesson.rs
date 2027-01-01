// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/drivinglessonoverlay.cpp
//! The lesson of a scenery in the running world: what the train says of each step, and what is to be seen of it.

use std::sync::Arc;

use rsz_ai::Hint;
use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{PlayerId, VehicleId};
use rsz_input::Command;
use rsz_sim::Simulation;
use rsz_vehicle_def::cab::Control;

use super::facts::steps::{Mark, mark_on};
use crate::content::Content;
use crate::lesson::{self, Condition, Lesson, Progress, Step};
use crate::world::scene::LessonScene;

/// The end is told for so long, seconds: without and with words of the author.
const END: f64 = 6.0;
const ENDING: f64 = 20.0;
/// A flap is open from this value on.
const OPEN: f32 = 0.5;

/// What a step can wait for, in the units of the gauges: kV, bar, km/h, and the positions of the controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Measure {
    Voltage,
    BrakePipe,
    BrakeCylinder,
    MainReservoir,
    Pantographs,
    Speed,
    MasterController,
}

impl Measure {
    fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "voltage" => Self::Voltage,
            "brakepipe" => Self::BrakePipe,
            "brakecylinder" => Self::BrakeCylinder,
            "mainreservoir" => Self::MainReservoir,
            "pantographs" => Self::Pantographs,
            "speed" => Self::Speed,
            "mastercontroller" => Self::MasterController,
            _ => return None,
        })
    }

    fn of(self, simulation: &mut Simulation, vehicle: VehicleId) -> Option<f32> {
        if self == Self::Voltage {
            return Some((simulation.high_voltage(vehicle)? * 0.001) as f32);
        }
        let state = &simulation.vehicles().fleet().vehicle(vehicle)?.state;
        let air = &state.air;
        Some(match self {
            Self::Voltage | Self::BrakePipe => air.brake_pipe.pressure,
            Self::BrakeCylinder => air.brakes.cylinder_pressure,
            Self::MainReservoir => air.supply.main_reservoir_pressure,
            Self::Pantographs => state.electrics.pantograph_air.pressure,
            Self::Speed => state.body.speed,
            Self::MasterController => f64::from(state.controllers.main),
        } as f32)
    }
}

/// When a step is done, with what its names stand for.
#[derive(Clone, Copy, Debug)]
enum Done {
    Hint(Hint, f32),
    Within(Measure, Option<f32>, Option<f32>),
}

impl Done {
    fn of(step: &Step) -> Result<Self, String> {
        match &step.done {
            Condition::Hint(name, parameter) => Hint::from_original(name)
                .map(|hint| Self::Hint(hint, *parameter))
                .ok_or_else(|| format!("unknown hint \"{name}\"")),
            Condition::Measure { name, least, most } => Measure::from_name(name)
                .map(|measure| Self::Within(measure, *least, *most))
                .ok_or_else(|| format!("unknown measure \"{name}\"")),
        }
    }

    fn is_met(self, simulation: &mut Simulation, vehicle: VehicleId) -> bool {
        match self {
            Self::Hint(hint, parameter) => simulation.is_step_done(vehicle, hint, parameter),
            Self::Within(measure, least, most) => measure.of(simulation, vehicle).is_some_and(|value| {
                least.is_none_or(|least| value >= least) && most.is_none_or(|most| value <= most)
            }),
        }
    }
}

fn known_command(name: &str) -> Result<Command, String> {
    Command::from_name(name).ok_or_else(|| format!("unknown command \"{name}\""))
}

/// The lesson which runs.
pub(super) struct Running {
    lesson: Lesson,
    done: Vec<Done>,
    progress: Progress,
    over_for: f64,
    scene: Option<Arc<LessonScene>>,
}

impl Running {
    /// The lesson beside the scenery. One with a mistake in it goes to the log, and there is none.
    pub fn of(content: &Content) -> Option<Self> {
        let name = lesson::file_name(&format!("scenery/{}", content.scenery));
        let file = content.files.find(&name)?;
        let read = file.read().map_err(|error| error.to_string());
        match read.and_then(|bytes| Self::from_text(&String::from_utf8_lossy(&bytes))) {
            Ok(lesson) => {
                tracing::info!("a lesson of {} steps: {name}", lesson.done.len());
                Some(lesson)
            }
            Err(why) => {
                tracing::error!("bad lesson: {why} in the file {name}");
                None
            }
        }
    }

    fn from_text(text: &str) -> Result<Self, String> {
        let lesson = lesson::parse(text)?;
        let known = |step: &Step| {
            if !step.command.is_empty() {
                known_command(&step.command)?;
            }
            Done::of(step)
        };
        let numbered = lesson.steps.iter().enumerate();
        let done = numbered.map(|(at, step)| known(step).map_err(|why| format!("step {}: {why}", at + 1)));
        let done = done.collect::<Result<Vec<_>, _>>()?;
        for text in lesson.ending.values() {
            let mut fault = None;
            lesson::with_keys(text, |name| {
                fault = known_command(name).err().or(fault.take());
                String::new()
            });
            if let Some(fault) = fault {
                return Err(fault);
            }
        }
        Ok(Self {
            progress: Progress::new(lesson.steps.iter().map(|step| step.once).collect()),
            lesson,
            done,
            over_for: 0.0,
            scene: None,
        })
    }

    /// Goes on by `dt` seconds. Nothing happens while the player has no cab. False when it is over.
    pub fn go_on(&mut self, simulation: &mut Simulation, me: PlayerId, dt: f64) -> bool {
        let Some(vehicle) = simulation.desks().of_player(me) else {
            self.scene = None;
            return true;
        };
        let met: Vec<bool> = self
            .done
            .iter()
            .map(|done| done.is_met(simulation, vehicle))
            .collect();
        self.progress.update(&met, dt);
        if self.progress.is_finished() {
            self.over_for += dt;
            let longest = if self.lesson.ending.is_empty() {
                END
            } else {
                ENDING
            };
            if self.over_for > longest {
                return false;
            }
        }
        let scene = self.seen(simulation, vehicle);
        if self.scene.as_deref() != Some(&scene) {
            self.scene = Some(Arc::new(scene));
        }
        true
    }

    /// What is to be seen of it.
    pub fn scene(&self) -> Option<Arc<LessonScene>> {
        self.scene.clone()
    }

    fn seen(&self, simulation: &Simulation, vehicle: VehicleId) -> LessonScene {
        let now = self.progress.current();
        let count = [now, self.lesson.steps.len()];
        let Some(step) = self.lesson.steps.get(now) else {
            return LessonScene {
                step: count,
                words: lesson::message(&self.lesson.ending),
                ..LessonScene::default()
            };
        };
        let is_done = self.progress.is_ticked();
        let own = mark_of(simulation, vehicle, &step.control);
        let side = simulation
            .desks()
            .get(vehicle)
            .map_or(1, |desk| desk.cab.place().number());
        LessonScene {
            step: count,
            words: lesson::message(&step.texts),
            command: Command::from_name(&step.command),
            mark: if is_done {
                None
            } else {
                marked(simulation, vehicle, step).or(own)
            },
            view: own
                .zip(step.view)
                .map(|(mark, way)| (mark.place.as_dvec3(), vehicle_way(way, side))),
            is_done,
        }
    }
}

/// A way in the axes of the driver (to the right, up, ahead) in those of the vehicle: `x` to its left, `z` to its front.
fn vehicle_way(way: DVec3, cab: i32) -> DVec3 {
    let ahead = if cab < 0 { -1.0 } else { 1.0 };
    DVec3::new(-ahead * way.x, way.y, ahead * way.z)
}

fn control_of(key: &str) -> Option<Control> {
    Control::from_key(&key.to_ascii_lowercase())
}

fn mark_of(simulation: &Simulation, vehicle: VehicleId, key: &str) -> Option<Mark> {
    mark_on(simulation, vehicle, control_of(key)?)
}

/// What is marked before the control itself: the flap over it until it is open, for nothing under it is seen nor clicked, and then the
/// parts the lesson names.
fn marked(simulation: &Simulation, vehicle: VehicleId, step: &Step) -> Option<Mark> {
    let cab = &simulation.desks().get(vehicle)?.cab;
    let flap = control_of(&step.cover).and_then(|flap| Some((flap, cab.panel().gauge(flap)?)));
    if let Some((flap, gauge)) = flap
        && gauge.target() < OPEN
    {
        return mark_on(simulation, vehicle, flap);
    }
    let kind = simulation.view().kind(vehicle)?;
    let parts = kind.cabs().parts(cab.place());
    let places = step.parts.iter().filter_map(|name| parts.place_of_lamp(name));
    let around = places.fold(None, |around: Option<[Vec3; 2]>, place| {
        let [least, most] = around.unwrap_or([place; 2]);
        Some([least.min(place), most.max(place)])
    });
    around.map(|[least, most]| Mark {
        vehicle,
        place: (least + most) * 0.5,
    })
}

#[cfg(test)]
mod tests {
    use rsz_input::Phase;
    use rsz_sim::Action;
    use rsz_vfs::Vfs;

    use super::super::seen_tests::Trial;
    use super::*;
    use crate::content::files::{mount, own_world};

    fn own_files() -> Vfs {
        mount(&own_world().expect("our own world"), None, None, false).expect("its files")
    }

    #[test]
    fn names_nobody_knows_are_told_to_the_author() {
        let fault = |text: &str| Running::from_text(text).err();
        let step = |inside: &str| {
            fault(&format!(
                r#"{{ "steps": [ {{ "text": {{ "en": "A" }}, {inside} }} ] }}"#
            ))
        };
        let hint = step(r#""done": { "hint": "nonsense" }"#);
        assert_eq!(hint.as_deref(), Some("step 1: unknown hint \"nonsense\""));
        let measure = step(r#""done": { "measure": "nonsense", "min": 1 }"#);
        assert_eq!(measure.as_deref(), Some("step 1: unknown measure \"nonsense\""));
        let command = step(r#""command": "nonsense", "done": { "hint": "batteryon" }"#);
        assert_eq!(command.as_deref(), Some("step 1: unknown command \"nonsense\""));
        let good = r#""steps": [ { "text": { "en": "A" }, "command": "batterytoggle", "done": { "hint": "batteryon" } } ]"#;
        assert_eq!(fault(&format!("{{ {good} }}")), None);
        let end = fault(&format!(r#"{{ {good}, "end": {{ "en": "{{nonsense}}" }} }}"#));
        assert_eq!(end.as_deref(), Some("unknown command \"nonsense\""));
    }

    #[test]
    fn the_way_of_the_eye_goes_with_the_cab() {
        let way = DVec3::new(1.0, 2.0, 3.0);
        assert_eq!(vehicle_way(way, 1), DVec3::new(-1.0, 2.0, 3.0));
        assert_eq!(vehicle_way(way, -1), DVec3::new(1.0, 2.0, -3.0));
    }

    #[test]
    fn a_lesson_follows_what_is_done_in_the_cab() {
        let files = own_files();
        let mut trial = Trial::begin(&files, "testowo_jazda.scn", "TEK4-007", 1).expect("the world");
        assert_eq!(trial.sits, Ok(()));
        let text = r#"{ "steps": [
            { "text": { "en": "Battery" }, "command": "batterytoggle", "control": "battery_sw:", "view": [0, 0.1, 0.2],
              "done": { "hint": "batteryon" } },
            { "text": { "en": "Speed" }, "done": { "measure": "speed", "min": 500 } } ] }"#;
        let mut lesson = Running::from_text(text).expect("a lesson");
        let me = trial.world.me;
        let battery = |trial: &mut Trial, command: Command| {
            for phase in [Phase::Press, Phase::Release] {
                let _ = trial.world.simulation.act(me, &Action::cab(command, phase));
                trial.go(0.2);
            }
        };
        battery(&mut trial, Command::BatteryDisable);
        let mut go = |trial: &mut Trial, seconds: f64| {
            for _ in 0..(seconds / 0.05) as u32 {
                assert!(lesson.go_on(&mut trial.world.simulation, me, 0.05));
            }
            lesson.scene().expect("somebody drives")
        };
        let first = go(&mut trial, 2.0);
        assert_eq!((first.step, first.is_done), ([0, 2], false));
        assert_eq!(first.command, Some(Command::BatteryToggle));
        assert_eq!(first.view.is_some(), first.mark.is_some());
        battery(&mut trial, Command::BatteryEnable);
        let ticked = go(&mut trial, 0.5);
        assert!(ticked.is_done && ticked.step == [0, 2] && ticked.mark.is_none());
        assert_eq!(go(&mut trial, 1.0).step, [1, 2]);
        // switched off again: the lesson goes back
        battery(&mut trial, Command::BatteryDisable);
        assert_eq!(go(&mut trial, 1.0).step, [0, 2]);
    }
}
