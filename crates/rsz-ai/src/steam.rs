// SPDX-License-Identifier: MPL-2.0
//! The two who work a steam locomotive with the figures of its engine (`SteamLocomotive:`): the fireman, who keeps the pressure and
//! the water whoever drives, and the hands of the computer on the regulator and the reverser. The original has neither.
//!
//! Neither of them remembers anything: what they do follows from the gauges and from where the levers stand, so a saved drive and
//! another machine go on alike.

use rsz_physics::VehicleCommand as C;
use rsz_physics::body::adhesion::adhesive;
use rsz_physics::diesel::steam::{MOST_BLOWN_DOWN, MOST_SHOVELLED, SteamLever};
use rsz_steam::{BAR, BoilerParameters, BoilerState, Controls, Parameters};

use crate::driver::Driver;
use crate::math::lerp;
use crate::scene::Scene;
use crate::state::NO_MOVEMENT;

/// The depth of the fire in all the states of the document \[m\].
const USUAL_BED: f64 = 0.12;
/// He aims this much under the pressure at which the safety valves shut again \[bar\]. His levers hold it up to 0.4 bar over what he
/// aims at (see `DAMPED`), and valves which have opened have to shut there too.
const UNDER_THE_VALVES: f64 = 0.6;
/// So much over his aim he starts to shut the ashpan, and here he has done all he can \[bar\].
const DAMPED: (f64, f64) = (0.1, 0.4);
/// How long the fireman takes to bring the bed to its depth, and the water to its level \[s\].
const BED_TIME: f64 = 60.0;
const WATER_TIME: f64 = 120.0;
/// Exhaust steam under which its injector doesn't work, and under which there is no blast to speak of \[kg/s\].
const LEAST_EXHAUST: f64 = 0.5;
/// More clinker than this is raked out at a stop, so much at once \[kg, kg/s\].
const MUCH_CLINKER: f64 = 5.0;
const RAKED: f64 = 0.5;

/// What the fireman sees.
#[derive(Clone, Copy, Debug)]
pub struct FireView<'a> {
    /// The figures of the locomotive.
    pub figures: &'a Parameters,
    /// Its boiler with the fire.
    pub boiler: &'a BoilerState,
    /// The pressure over the air \[bar\].
    pub pressure: f64,
    /// The steam used by the engine and by everything else \[kg/s\].
    pub steam_used: f64,
    /// The steam out of the blast pipe \[kg/s\].
    pub exhaust: f64,
    /// The train stands.
    pub stands: bool,
}

/// How much of the way a number has gone between two others, 0 to 1.
fn share(value: f64, from: f64, to: f64) -> f64 {
    ((value - from) / (to - from)).clamp(0.0, 1.0)
}

/// What the fireman makes of it: the levers which are his, where `now` has them. He holds the pressure just under that at which the
/// safety valves shut again, by the depth of the fire, the draught and the cold water; and the water at its normal level.
pub fn tend(view: &FireView<'_>, now: &Controls) -> Controls {
    let figures: &BoilerParameters = &view.figures.boiler;
    let (boiler, fire) = (view.boiler, &view.boiler.last.fire);
    let target = (figures.working_pressure - figures.safety_valve_blowdown) / BAR - UNDER_THE_VALVES;
    let lacks = target - view.pressure;
    let mut levers = *now;

    // a deeper bed for more steam, a thinner one to let the pressure fall
    let depth = USUAL_BED * (1.0 + (0.5 * lacks).clamp(-0.5, 0.5));
    let bed = depth * view.figures.fuel.bulk_density * figures.grate_area;
    levers.firing = (fire.burnt + (bed - boiler.fuel_mass) / BED_TIME).clamp(0.0, MOST_SHOVELLED);
    // ajar the door gives the smoke the air it lacks: from under a tenth more than the coal needs up to a third more
    let air = fire.excess_air * (1.0 - fire.unburnt_loss);
    let is_black = fire.burnt > 0.0 && air < if now.firehole_door > 0.0 { 1.33 } else { 1.1 };
    levers.firehole_door = if is_black { 0.3 } else { 0.0 };
    // the exhaust draws the fire; the blower does it while there is none. Over the target the ashpan shuts: on the way never whole, but
    // a locomotive which stands uses no steam, and any draught at all lifts its valves in the end
    let has_blast = view.exhaust > LEAST_EXHAUST;
    levers.blower = if has_blast { 0.0 } else { share(lacks, 0.0, 1.0) };
    let least = if view.stands { 0.0 } else { 0.1 };
    levers.ashpan_dampers = lerp(1.0, least, share(-lacks, DAMPED.0, DAMPED.1));

    // water for the steam which goes out, and for the level
    let density = 1.0 / boiler.line.liquid_volume;
    let missing = (figures.water_volume_normal - boiler.water_volume) * density;
    let mut wanted = view.steam_used + missing / WATER_TIME;
    let least = 0.5 * (figures.water_volume_min + figures.water_volume_normal);
    if boiler.water_volume > least {
        // cold water costs pressure: it can wait a while, up to where the level gets low
        wanted *= lerp(1.0, 0.3, share(lacks, 0.5, 2.0));
    }
    let full = 0.5 * (figures.water_volume_normal + figures.water_volume_max);
    if boiler.water_volume < full {
        // and it takes what is too much of it, before the valves throw it away
        wanted += 3.0 * share(-lacks, DAMPED.0, DAMPED.1);
    }
    let [live, exhaust] = view.figures.auxiliaries.injector_flow;
    let part = |flow: f64, most: f64| {
        if most > 0.0 {
            (flow / most).clamp(0.0, 1.0)
        } else {
            0.0
        }
    };
    levers.exhaust_steam_injector = if has_blast { part(wanted, exhaust) } else { 0.0 };
    levers.live_steam_injector = part(wanted - levers.exhaust_steam_injector * exhaust, live);
    // over the top of the glass it goes down again, half way
    let is_too_full = boiler.water_volume
        > if now.blowdown > 0.0 {
            full
        } else {
            figures.water_volume_max
        };
    levers.blowdown = if is_too_full { 0.5 * MOST_BLOWN_DOWN } else { 0.0 };
    let rakes = view.stands && boiler.clinker_mass > if now.clinkering > 0.0 { 0.0 } else { MUCH_CLINKER };
    levers.clinkering = if rakes { RAKED } else { 0.0 };
    levers
}

/// The levers of the fireman.
const OF_FIREMAN: [SteamLever; 8] = [
    SteamLever::Firing,
    SteamLever::FireDoor,
    SteamLever::Blower,
    SteamLever::Dampers,
    SteamLever::LiveInjector,
    SteamLever::ExhaustInjector,
    SteamLever::Blowdown,
    SteamLever::Clinkering,
];
/// A lever off by less than this share of its way is left alone.
const FINE: f64 = 0.01;

/// How far the nut of the reverser is out for a cut-off \[per cent of the stroke\]: that of the valve gear of the Pt31.
const NUT: [(f64, f64); 6] = [
    (20.0, 0.192),
    (25.0, 0.236),
    (30.0, 0.278),
    (40.0, 0.360),
    (50.0, 0.450),
    (80.0, 0.975),
];
/// The longest cut-off by the speed \[km/h, per cent\] at which the boiler of the document makes the steam the engine uses.
const LONGEST_CUTOFF: [(f64, f64); 6] = [
    (15.0, 80.0),
    (20.0, 60.0),
    (40.0, 50.0),
    (60.0, 40.0),
    (80.0, 33.0),
    (110.0, 28.0),
];
/// The shortest one worth running with \[per cent\]: from there on he throttles.
const SHORTEST_CUTOFF: f64 = 20.0;
/// How much shorter he runs with the pressure 2 bar and more under the usual one \[per cent of the stroke\].
const SAVED_CUTOFF: f64 = 10.0;
/// A step of the regulator, and one of the nut.
const REGULATOR_STEP: f64 = 0.05;
const NUT_STEP: f64 = 0.03;
/// The share of the grip of the wheels he counts on, as with series motors.
const GRIP_SHARE: f64 = 0.85;
/// The cylinder cocks are open under this speed \[km/h\].
const COCKS_SPEED: f64 = 10.0;
/// Under this speed \[km/h\] he works with the regulator alone.
const NUT_SPEED: f64 = 30.0;

/// The value of a line through points at a place, held at its ends.
fn along(line: &[(f64, f64)], at: f64) -> f64 {
    let after = line.iter().position(|(x, _)| *x >= at);
    match after {
        Some(0) => line[0].1,
        Some(next) => {
            let ((x0, y0), (x1, y1)) = (line[next - 1], line[next]);
            lerp(y0, y1, (at - x0) / (x1 - x0))
        }
        None => line.last().map_or(0.0, |(_, y)| *y),
    }
}

/// How far out the nut may be at a speed \[km/h\] with so much of the pressure missing \[bar\].
fn longest_nut(speed: f64, lacks: f64) -> f64 {
    let saved = if speed > NUT_SPEED {
        SAVED_CUTOFF * share(lacks, 0.7, 2.7)
    } else {
        0.0
    };
    along(&NUT, (along(&LONGEST_CUTOFF, speed) - saved).max(SHORTEST_CUTOFF))
}

impl Driver {
    /// The levers of the locomotive he controls, of one with the figures of its engine.
    fn steam_levers(&self, scene: &Scene<'_, '_>) -> Option<Controls> {
        let motors = scene.body(self.controlling)?;
        motors.definition.steam.as_ref()?;
        Some(motors.state.diesel.steam_controls)
    }

    fn move_lever(&self, scene: &mut Scene<'_, '_>, lever: SteamLever, value: f64) -> bool {
        scene.command(self.controlling, C::SteamLever { lever, value })
    }

    /// The fireman of the locomotive, whoever drives it, unless he was sent away.
    pub(crate) fn tend_fire(&self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let (Some(engine), Some(steam)) = (&motors.definition.steam, &motors.state.diesel.steam) else {
            return;
        };
        let Some(locomotive) = steam.locomotive.as_ref().filter(|_| steam.fireman) else {
            return;
        };
        let now = motors.state.diesel.steam_controls;
        let view = FireView {
            figures: engine.parameters(),
            boiler: &locomotive.boiler,
            pressure: steam.readings.boiler_pressure,
            steam_used: steam.readings.steam_used,
            exhaust: steam.readings.chimney_steam - steam.readings.blower,
            stands: motors.speed() < NO_MOVEMENT,
        };
        let wanted = tend(&view, &now);
        for lever in OF_FIREMAN {
            let (from, to) = (lever.of(&now), lever.of(&wanted));
            let (_, most) = lever.range();
            // shut is shut: the last of a way is always gone
            if from != to && ((from - to).abs() > FINE * most || to == 0.0 || to == most) {
                self.move_lever(scene, lever, to);
            }
        }
    }

    /// The pressure missing to the usual one \[bar\].
    fn lacking_pressure(&self, scene: &Scene<'_, '_>) -> f64 {
        scene
            .body(self.controlling)
            .and_then(|motors| {
                let working = motors
                    .definition
                    .steam
                    .as_ref()?
                    .parameters()
                    .boiler
                    .working_pressure
                    / BAR;
                Some(working - motors.state.diesel.steam.as_ref()?.readings.boiler_pressure)
            })
            .unwrap_or(0.0)
    }

    /// The wheels take no more than the force they give now.
    fn is_at_grip(&self, scene: &Scene<'_, '_>) -> bool {
        scene.body(self.controlling).is_some_and(|motors| {
            let (definition, state) = (motors.definition, motors.state);
            let settings = scene.around.vehicles.fleet().settings();
            let grip = adhesive(definition, state, settings, state.body.track.friction);
            state.traction.force.abs() > state.body.mass.weight * grip * GRIP_SHARE
        })
    }

    /// More steam: the regulator first, and with that open the reverser as far out as the boiler can follow. Whether there was more.
    pub(crate) fn inc_steam(&mut self, scene: &mut Scene<'_, '_>) -> bool {
        let Some(levers) = self.steam_levers(scene) else {
            return false;
        };
        let speed = scene.body(self.controlling).map_or(0.0, |motors| motors.speed());
        if !(self.train.ready || self.flags.press) || self.is_at_grip(scene) {
            return false;
        }
        if levers.regulator < 1.0 {
            let value = levers.regulator + REGULATOR_STEP;
            return self.move_lever(scene, SteamLever::Regulator, value);
        }
        let most = longest_nut(speed, self.lacking_pressure(scene));
        let nut = (levers.reverser.abs() + NUT_STEP).min(most);
        nut > levers.reverser.abs()
            && self.move_lever(scene, SteamLever::Reverser, nut.copysign(levers.reverser))
    }

    /// Less steam: at speed the reverser towards the middle first, for that saves some, then the regulator. `force` for at once.
    /// Whether there was any.
    pub(crate) fn dec_steam(&mut self, scene: &mut Scene<'_, '_>, force: bool) -> bool {
        let Some(levers) = self.steam_levers(scene) else {
            return false;
        };
        if levers.regulator <= 0.0 {
            return false;
        }
        if force {
            self.move_lever(scene, SteamLever::Regulator, 0.0);
            return false;
        }
        let (speed, slips) = scene.body(self.controlling).map_or((0.0, false), |motors| {
            (motors.speed(), motors.state.body.wheels.slipping)
        });
        let shortest = along(&NUT, SHORTEST_CUTOFF);
        let out = levers.reverser.abs();
        if speed > NUT_SPEED && !slips && out > shortest {
            let nut = (out - 2.0 * NUT_STEP).max(shortest);
            return self.move_lever(scene, SteamLever::Reverser, nut.copysign(levers.reverser));
        }
        let value = (levers.regulator - 2.0 * REGULATOR_STEP).max(0.0);
        self.move_lever(scene, SteamLever::Regulator, value)
    }

    /// What he sees to at every look, whether he wants more or less: the grip of the wheels, the cut-off by the speed, the cocks.
    pub(crate) fn mind_steam(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(levers) = self.steam_levers(scene) else {
            return;
        };
        let speed = scene.body(self.controlling).map_or(0.0, |motors| motors.speed());
        if levers.regulator > 0.0 && self.is_at_grip(scene) {
            // the chests fill behind any opening, however small: he shuts it before the wheels slip
            let value = (levers.regulator - REGULATOR_STEP).max(0.0);
            self.move_lever(scene, SteamLever::Regulator, value);
        }
        let out = levers.reverser.abs();
        let most = longest_nut(speed, self.lacking_pressure(scene));
        // all the way out for the next start as soon as the train is slow
        let nut = if speed < COCKS_SPEED { 1.0 } else { out.min(most) };
        if out > 0.0 && (nut - out).abs() > 1e-6 {
            self.move_lever(scene, SteamLever::Reverser, nut.copysign(levers.reverser));
        }
        let open = speed < COCKS_SPEED && levers.regulator > 0.0;
        if open != levers.cylinder_cocks {
            self.move_lever(scene, SteamLever::CylinderCocks, f64::from(u8::from(open)));
        }
    }
}

#[cfg(test)]
mod tests;
