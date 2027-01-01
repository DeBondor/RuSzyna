// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/vehicleparams.cpp (render_contents, draw_mini)
//! The panel of a vehicle: all its values in groups, and the buttons of an instructor.

use rsz_brakes::{BrakeDelays, BrakeStatus};
use rsz_core::glam::Vec2;
use rsz_core::{End, VehicleId};
use rsz_physics::types::{Damage, Faults, LampSet};
use rsz_sim::inspect::{AirState, Devices, EndState, EngineState, Mark, MotionState, Stores};
use rsz_sim::{Action, Inspection, Tending};
use rsz_vehicle_def::fiz::Couplings;

use crate::screens::Ask;
use crate::screens::aid::number;
use crate::screens::page::{WINDOW, window};
use crate::ui::canvas::{Align, Rect};
use crate::ui::{Id, ROW, Role, Ui, palette};
use crate::world::running::facts::vehicle::{LogFact, VehicleFacts};

/// A train is moved along its track by this much at a press, metres.
const SHIFT: f64 = 500.0;
/// The buttons for it are there only while the train stands, m/s.
const AT_REST: f64 = 0.01;

/// A value with its name and its colour.
struct Row {
    name: String,
    value: String,
    code: u32,
}

/// Values which belong together.
struct Group {
    title: String,
    rows: Vec<Row>,
}

/// Puts a group together.
struct Writer<'u> {
    ui: &'u Ui,
    rows: Vec<Row>,
}

impl Writer<'_> {
    fn coloured(&mut self, key: &str, value: String, code: u32) {
        let name = self.ui.tr(key);
        self.rows.push(Row { name, value, code });
    }

    fn text(&mut self, key: &str, value: String) {
        self.coloured(key, value, palette::INK);
    }

    fn number(&mut self, key: &str, value: f64, digits: usize, unit: &str) {
        let value = number(self.ui.language(), value, digits);
        let gap = if unit.is_empty() { "" } else { " " };
        self.text(key, format!("{value}{gap}{unit}"));
    }

    /// Several numbers of a kind.
    fn numbers(&mut self, key: &str, values: &[f64], digits: usize, unit: &str) {
        let language = self.ui.language();
        let values: Vec<String> = values
            .iter()
            .map(|value| number(language, *value, digits))
            .collect();
        self.text(
            key,
            format!("{} {unit}", values.join(" · ")).trim_end().to_owned(),
        );
    }

    fn word(&mut self, key: &str, word: &str, code: u32) {
        let value = self.ui.tr(word);
        self.coloured(key, value, code);
    }

    fn mark(&mut self, key: &str, mark: Mark) {
        let (word, code) = match mark {
            Mark::Off => ("inspect.off", palette::SOFT),
            Mark::Blocked => ("inspect.blocked", palette::CAUTION),
            Mark::Waiting => ("inspect.waiting", palette::CAUTION),
            Mark::Working => ("inspect.working", palette::CLEAR),
            Mark::Damaged => ("inspect.damaged", palette::STOP),
        };
        self.word(key, word, code);
    }

    fn end(self, title: &str) -> Group {
        Group {
            title: self.ui.tr(title),
            rows: self.rows,
        }
    }
}

fn motion(ui: &Ui, now: &MotionState, along: bool) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    // the arrow of the original between the powers of its two ends
    let word = if along {
        "inspect.front_first"
    } else {
        "inspect.rear_first"
    };
    to.word("inspect.turned", word, palette::INK);
    to.number("inspect.speed", now.speed, 2, "km/h");
    to.number("inspect.acceleration", now.acceleration, 2, "m/s²");
    to.number("inspect.lateral", now.lateral, 2, "m/s²");
    match now.radius {
        Some(radius) => to.number("inspect.radius", radius, 0, "m"),
        None => to.word("inspect.radius", "inspect.straight", palette::INK),
    }
    to.number("inspect.travelled", now.distance, 2, "km");
    to.number("inspect.mass", now.mass / 1000.0, 1, "t");
    let [x, y, z] = now.position;
    to.numbers("inspect.position", &[x, y, z], 1, "");
    to.end("inspect.motion")
}

fn forces(ui: &Ui, now: &MotionState) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    to.number("inspect.traction", now.traction, 1, "kN");
    to.number("inspect.braking", now.braking, 1, "kN");
    to.number("inspect.adhesion", now.adhesion, 2, "");
    if now.slips {
        to.word("inspect.wheels", "inspect.slipping", palette::STOP);
    } else {
        to.word("inspect.wheels", "inspect.rolling", palette::INK);
    }
    to.end("inspect.forces")
}

/// The letters of a setting of the brake.
fn delay(bits: u8) -> String {
    let letters = [
        (BrakeDelays::G, "G"),
        (BrakeDelays::P, "P"),
        (BrakeDelays::R, "R"),
        (BrakeDelays::M, "+Mg"),
    ];
    let set = letters.into_iter().filter(|(flag, _)| bits & flag.bits() != 0);
    let set: String = set.map(|(_, letter)| letter).collect();
    if set.is_empty() { "–".into() } else { set }
}

/// What the distributor does.
fn status(ui: &Ui, bits: u8) -> String {
    let words = [
        (BrakeStatus::HOLD, "inspect.status_hold"),
        (BrakeStatus::APPLY, "inspect.status_apply"),
        (BrakeStatus::REFILL, "inspect.status_refill"),
        (BrakeStatus::RELEASER, "inspect.status_releaser"),
        (BrakeStatus::EP, "inspect.status_ep"),
        (BrakeStatus::ANTI_SLIP_HOLD, "inspect.status_anti_slip"),
        (BrakeStatus::ANTI_SLIP_RELEASE, "inspect.status_anti_slip_release"),
        (BrakeStatus::CUT_OUT, "inspect.status_cut_out"),
    ];
    let on: Vec<String> = words
        .into_iter()
        .filter(|(flag, _)| bits & flag.bits() != 0)
        .map(|(_, key)| ui.tr(key))
        .collect();
    if on.is_empty() {
        ui.tr("inspect.status_released")
    } else {
        on.join(", ")
    }
}

fn brakes(ui: &Ui, now: &AirState) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    to.number("inspect.train_brake", now.handle, 2, "");
    to.number("inspect.independent_brake", now.independent, 2, "");
    to.text("inspect.setting", delay(now.delay));
    to.text("inspect.mode", now.mode.to_string());
    to.text("inspect.load_setting", now.load_setting.to_string());
    let what = status(ui, now.status);
    to.text("inspect.distributor", what);
    if now.alarm_chain {
        to.word("inspect.emergency", "inspect.pulled", palette::STOP);
    } else {
        to.word("inspect.emergency", "inspect.at_rest", palette::INK);
    }
    to.end("inspect.brakes")
}

fn pressures(ui: &Ui, now: &AirState) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    to.number("inspect.brake_pipe", now.brake_pipe, 2, "");
    to.number("inspect.cap", now.cap, 2, "");
    to.number("inspect.main_pipe", now.main_pipe, 2, "");
    to.number("inspect.control_pipe", now.control_pipe, 2, "");
    to.number("inspect.cylinder", now.cylinder, 2, "");
    to.number("inspect.independent_cylinder", now.independent_cylinder, 2, "");
    to.number("inspect.auxiliary", now.auxiliary, 2, "");
    to.number("inspect.control", now.control, 2, "");
    if let Some(pressure) = now.main_reservoir {
        to.number("inspect.main_reservoir", pressure, 2, "");
    }
    if let Some((pressure, joined)) = now.pantograph {
        to.number("inspect.pantograph_air", pressure, 2, "");
        let word = if joined {
            "inspect.from_main"
        } else {
            "inspect.cut_off"
        };
        to.word("inspect.pantograph_supply", word, palette::INK);
    }
    to.end("inspect.pressures")
}

fn devices(ui: &Ui, now: &Devices, engine: Option<&EngineState>) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    let on = |is_on| if is_on { Mark::Working } else { Mark::Off };
    let mut all = vec![
        ("inspect.battery", on(now.battery)),
        ("inspect.line_breaker", on(now.line_breaker)),
        ("inspect.front_pantograph", now.pantographs[End::Front]),
        ("inspect.rear_pantograph", now.pantographs[End::Rear]),
        ("inspect.converter", now.converter),
        ("inspect.compressor", now.compressor),
        ("inspect.fuel_pump", now.fuel_pump),
        ("inspect.oil_pump", now.oil_pump),
        ("inspect.water_pump", now.water_pump),
        ("inspect.water_heater", now.water_heater),
    ];
    // a wagon has none of them, but one of a unit may have some; the last four are of a diesel engine
    let fitted = match engine {
        None => 1,
        Some(engine) if engine.diesel.is_none() => 6,
        Some(_) => all.len(),
    };
    let mut place = 0;
    all.retain(|(_, mark)| {
        place += 1;
        place <= fitted || *mark == Mark::Working
    });
    for (key, mark) in all {
        to.mark(key, mark);
    }
    let relays = [
        (now.fuse, "inspect.motor_overload"),
        (now.converter_overload, "inspect.converter_overload"),
        (now.compressor_governor, "inspect.compressor_governor"),
        (now.pantograph_lock, "inspect.pantograph_lock"),
    ];
    for (_, key) in relays.into_iter().filter(|(tripped, _)| *tripped) {
        to.word(key, "inspect.tripped", palette::CAUTION);
    }
    if now.pantograph_switch {
        to.word("inspect.pantograph_switch", "inspect.armed", palette::INK);
    }
    to.end("inspect.devices")
}

fn engine(ui: &Ui, now: &EngineState) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    let place = |[wanted, real]: [i32; 2]| format!("{wanted} ({real})");
    to.text("inspect.main_controller", place(now.main));
    match now.shunting {
        Some(position) => to.number("inspect.shunting", position, 2, ""),
        None => to.text("inspect.second_controller", place(now.second)),
    }
    to.number("inspect.power", now.power, 1, "kW");
    to.number("inspect.current", now.current, 0, "A");
    to.number("inspect.engine_revolutions", now.revolutions, 0, "/min");
    to.number("inspect.motor_revolutions", now.motors, 0, "/min");
    to.number("inspect.fans", now.fans, 0, "/min");
    to.numbers("inspect.blowers", &now.blowers, 0, "");
    if let Some(diesel) = &now.diesel {
        to.numbers("inspect.coolers", &now.coolers, 0, "");
        to.number("inspect.oil_pressure", diesel.oil_pressure, 2, "MPa");
        to.number("inspect.engine_temperature", diesel.engine, 1, "°C");
        to.number("inspect.oil_temperature", diesel.oil, 1, "°C");
        to.numbers("inspect.water_temperature", &diesel.water, 1, "°C");
        let word = if diesel.water_linked {
            "inspect.linked"
        } else {
            "inspect.apart"
        };
        to.word("inspect.water_circuits", word, palette::INK);
        to.number("inspect.fuel_used", diesel.fuel_used, 1, "l");
    }
    to.end("inspect.engine")
}

/// What an end is joined by, as few words as it takes.
fn joined(ui: &Ui, by: Couplings) -> String {
    let words = [
        (Couplings::COUPLER, "inspect.by_coupler"),
        (Couplings::BRAKE_HOSE, "inspect.by_brake_hose"),
        (Couplings::MAIN_HOSE, "inspect.by_main_hose"),
        (Couplings::CONTROL, "inspect.by_control"),
        (Couplings::HIGH_VOLTAGE, "inspect.by_high_voltage"),
        (Couplings::HEATING, "inspect.by_heating"),
        (Couplings::GANGWAY, "inspect.by_gangway"),
    ];
    let on: Vec<String> = words
        .into_iter()
        .filter(|(flag, _)| by.has(*flag))
        .map(|(_, key)| ui.tr(key))
        .collect();
    if on.is_empty() {
        ui.tr("inspect.free")
    } else {
        on.join(", ")
    }
}

fn end(ui: &Ui, now: &EndState, title: &str) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    let by = joined(ui, now.couplings);
    if now.broken {
        to.word("inspect.joined", "inspect.torn", palette::STOP);
    } else {
        to.text("inspect.joined", by);
    }
    to.number("inspect.coupler_force", now.force / 1000.0, 1, "kN");
    let transfer = &now.transfer;
    if transfer.voltage != 0.0 || transfer.current != 0.0 {
        let language = ui.language();
        let (volts, amperes) = (
            number(language, transfer.voltage, 0),
            number(language, transfer.current, 0),
        );
        // the original marks what is only handed on
        let mark = if transfer.local { "" } else { "→ " };
        to.text("inspect.transfer", format!("{mark}{volts} V · {amperes} A"));
    }
    if now.crush > 0.0 {
        let crush = number(ui.language(), now.crush * 100.0, 1);
        to.coloured("inspect.crushed", format!("{crush} cm"), palette::STOP);
    }
    let count = |lamps: &[LampSet]| lamps.iter().filter(|lamp| now.lamps.has(**lamp)).count();
    let white = count(&[
        LampSet::HEADLIGHT_LEFT,
        LampSet::HEADLIGHT_UPPER,
        LampSet::HEADLIGHT_RIGHT,
        LampSet::AUXILIARY_LEFT,
        LampSet::AUXILIARY_RIGHT,
        LampSet::HIGH_BEAM_LEFT,
        LampSet::HIGH_BEAM_RIGHT,
    ]);
    let red = count(&[LampSet::RED_LEFT, LampSet::RED_RIGHT]);
    to.text("inspect.white_lamps", white.to_string());
    let code = if red > 0 { palette::STOP } else { palette::INK };
    to.coloured("inspect.red_lamps", red.to_string(), code);
    to.end(title)
}

fn stores(ui: &Ui, now: &Stores) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    let language = ui.language();
    let [amount, most] = now.amount.map(|amount| number(language, amount.into(), 1));
    let unit = if now.unit.is_empty() { "t" } else { &now.unit };
    if now.load.is_empty() || now.amount[0] <= 0.0 {
        to.word("inspect.cargo", "inspect.empty", palette::INK);
    } else {
        to.text("inspect.cargo", now.load.clone());
        to.text("inspect.amount", format!("{amount} / {most} {unit}"));
    }
    if let Some(sand) = now.sand {
        to.number("inspect.sand", sand, 0, "kg");
    }
    if let Some([level, tank]) = now.fuel {
        let [level, tank] = [level, tank].map(|litres| number(language, litres, 0));
        to.text("inspect.fuel", format!("{level} / {tank} l"));
    }
    to.end("inspect.stores")
}

fn energy(ui: &Ui, [drawn, returned]: [f64; 2]) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    to.number("inspect.drawn", drawn, 1, "kWh");
    // the meter counts what is given back as less than nothing
    to.number("inspect.returned", -returned, 1, "kWh");
    to.number("inspect.balance", drawn + returned, 1, "kWh");
    to.end("inspect.energy")
}

fn condition(ui: &Ui, now: &Inspection) -> Group {
    let mut to = Writer { ui, rows: Vec::new() };
    let damage = [
        (Damage::THIN_WHEEL, "inspect.thin_wheel"),
        (Damage::WHEEL_WEAR, "inspect.wheel_wear"),
        (Damage::BEARING, "inspect.bearing"),
        (Damage::COUPLING, "inspect.coupling"),
        (Damage::FANS, "inspect.fans_damage"),
        (Damage::ENGINE, "inspect.engine_damage"),
        (Damage::AXLE, "inspect.axle"),
        (Damage::DERAILED, "inspect.derailed"),
        (Damage::PANTOGRAPH, "inspect.pantograph_damage"),
    ];
    let faults = [
        (Faults::DIFFERENTIAL_RELAY, "inspect.differential_relay"),
        (Faults::CONTROL, "inspect.control_fault"),
        (Faults::CONVERTER, "inspect.converter_fault"),
        (Faults::COMPRESSOR, "inspect.compressor_fault"),
        (Faults::CAMSHAFT, "inspect.camshaft"),
        (Faults::EMERGENCY_BRAKE, "inspect.emergency_fault"),
    ];
    let damage = damage.into_iter().filter(|(flag, _)| now.damage.has(*flag));
    let faults = faults.into_iter().filter(|(flag, _)| now.faults.has(*flag));
    let all: Vec<&str> = damage
        .map(|(_, key)| key)
        .chain(faults.map(|(_, key)| key))
        .collect();
    if all.is_empty() {
        to.word("inspect.damage", "inspect.none", palette::CLEAR);
    }
    for key in all {
        to.word(key, "inspect.damaged", palette::STOP);
    }
    if now.horns.is_none() {
        to.word("inspect.horn", "inspect.silent", palette::INK);
    } else {
        to.word("inspect.horn", "inspect.sounds", palette::CAUTION);
    }
    to.end("inspect.condition")
}

fn groups(ui: &Ui, facts: &VehicleFacts, now: &Inspection) -> Vec<Group> {
    let mut all = vec![
        motion(ui, &now.motion, now.along),
        forces(ui, &now.motion),
        condition(ui, now),
        brakes(ui, &now.air),
        pressures(ui, &now.air),
    ];
    all.extend(now.engine.as_ref().map(|state| engine(ui, state)));
    all.push(devices(ui, &now.devices, now.engine.as_ref()));
    all.push(end(ui, &now.ends[End::Front], "inspect.front_end"));
    all.push(end(ui, &now.ends[End::Rear], "inspect.rear_end"));
    all.push(stores(ui, &now.stores));
    all.extend(facts.energy.map(|spent| energy(ui, spent)));
    all
}

/// Draws the groups below each other.
fn values(ui: &mut Ui, room: &mut Rect, groups: &[Group]) {
    let wide = room.width();
    let role = Role::NOTE;
    // the numbers change all the time, and mustn't move the letters beside them
    let value = Role {
        size: role.size,
        line: role.line,
        ..Role::DATA.strong()
    };
    let line = ui.px(role.line + 4.0);
    for group in groups {
        // a long list of words goes over several lines beside its name
        let rows: Vec<(&Row, Vec<String>)> = group
            .rows
            .iter()
            .map(|row| {
                let left = wide - ui.width(role, &row.name) - ui.px(12.0);
                let size = ui.px(value.size);
                (row, ui.canvas.fonts.wrap(&row.value, size, value.face, left))
            })
            .collect();
        let mut inner = *room;
        ui.row(&mut inner, Role::CONTROL.strong(), palette::INK, &group.title);
        inner.cut_top(ui.px(4.0));
        for (row, lines) in &rows {
            for (number, words) in lines.iter().enumerate() {
                let place = inner.cut_top(line);
                if number == 0 {
                    ui.write(place, role, palette::SOFT, Align::Left, &row.name);
                }
                ui.write(place, value, palette::INK, Align::Right, words);
                if number == 0 && row.code != palette::INK {
                    let left = place.max.x - ui.width(value, words) - ui.px(10.0);
                    ui.lamp(Vec2::new(left, place.centre().y), ui.px(3.5), row.code, 1.0);
                }
            }
        }
        room.min.y = inner.min.y + ui.px(18.0);
    }
}

/// What can be done with the vehicle, one below the other.
fn buttons(ui: &mut Ui, room: &mut Rect, facts: &VehicleFacts, asked: &mut Option<Ask>) {
    let vehicle = facts.vehicle;
    let now = facts.seen.as_deref();
    let tend = |what| {
        Some(Ask::Do {
            action: Action::Tend { vehicle, what },
            afar: true,
        })
    };
    let mut all = vec![("inspect.look", Some(Ask::LookAt(vehicle)))];
    if facts.may_stop {
        // not `afar`: the map means all trains of the scenery by it, this one those around the vehicle
        let action = Action::RadioStop(facts.position);
        all.push(("inspect.radio_stop", Some(Ask::Do { action, afar: false })));
    }
    let mut chosen = None;
    if facts.may_tend {
        let action = Action::Repair(vehicle);
        all.push(("inspect.repair", Some(Ask::Do { action, afar: true })));
        if facts.has_start {
            all.push(("inspect.to_start", tend(Tending::ToStart)));
        }
    }
    if let Some(now) = now.filter(|_| facts.may_tend) {
        if now.air.main_reservoir.is_some() {
            all.push(("inspect.fill", tend(Tending::FillReservoir)));
        }
        if now.stores.fuel.is_some() {
            all.push(("inspect.refuel", tend(Tending::Refuel)));
        }
        if !now.air.alarm_chain {
            all.push(("inspect.break_pipe", tend(Tending::BreakPipe)));
        }
        let key = if now.releaser {
            chosen = Some(all.len());
            "inspect.release_end"
        } else {
            "inspect.release"
        };
        all.push((key, tend(Tending::Releasers(!now.releaser))));
        if now.motion.speed / 3.6 < AT_REST {
            all.push(("inspect.back", tend(Tending::Shift(-SHIFT))));
            all.push(("inspect.on", tend(Tending::Shift(SHIFT))));
        }
    }
    let names: Vec<String> = all.iter().map(|(key, _)| ui.tr(key)).collect();
    let rows: Vec<(Id, &str)> = all
        .iter()
        .zip(&names)
        .map(|((key, _), name)| (Id::of(("inspect", *key)), name.as_str()))
        .collect();
    if let Some(pressed) = ui.side_list(room, Id::of("panel ways"), &rows, chosen) {
        *asked = all.swap_remove(pressed).1;
    }
    room.cut_top(ui.px(8.0));
    if !facts.may_tend {
        let words = ui.tr("inspect.not_allowed");
        ui.words(room, Role::NOTE, palette::SOFT, &words);
        room.cut_top(ui.px(8.0));
    }
    if facts.log == LogFact::Elsewhere {
        let words = ui.tr("inspect.log_elsewhere");
        ui.words(room, Role::NOTE, palette::SOFT, &words);
        return;
    }
    let row = room.cut_top(ui.px(ROW));
    let mut on = facts.log != LogFact::Off;
    let words = ui.tr("inspect.log");
    if ui.switch(Id::of("inspect.log"), row, &words, &mut on) {
        *asked = Some(Ask::LogPhysics { vehicle, on });
    }
    if let LogFact::On(file) = &facts.log {
        room.cut_top(ui.px(4.0));
        ui.words(room, Role::NOTE, palette::SOFT, file);
    }
}

/// The panel. Nothing in `facts`: there is no such vehicle, or not any more. `part` is which half of it is in front: the values, or what
/// can be done.
pub fn show(ui: &mut Ui, facts: Option<&VehicleFacts>, part: &mut usize, foot: f32) -> Option<Ask> {
    let title = facts.map_or_else(|| ui.tr("inspect.title"), |facts| facts.name.clone());
    let (mut room, leaves) = window(ui, WINDOW, f32::MAX, foot, &title);
    let mut asked = leaves.then_some(Ask::Back);
    let Some(facts) = facts else {
        let words = ui.tr("inspect.gone");
        ui.words(&mut room, Role::TEXT, palette::SOFT, &words);
        return asked;
    };
    if facts.train.len() > 1 {
        // its name begins where the title does, and its ground is wider
        let mut row = room.cut_top(ui.px(ROW));
        row.min.x -= ui.px(12.0);
        room.cut_top(ui.px(8.0));
        let names: Vec<String> = facts
            .train
            .iter()
            .enumerate()
            .map(|(place, (_, name))| format!("{}/{}  {name}", place + 1, facts.train.len()))
            .collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let of = |vehicle: VehicleId| facts.train.iter().position(|(id, _)| *id == vehicle);
        let mut chosen = of(facts.vehicle).unwrap_or(0);
        let words = ui.tr("inspect.of_train");
        if ui.choice(Id::of("panel train"), row, &words, &mut chosen, &names)
            && let Some((vehicle, _)) = facts.train.get(chosen)
        {
            asked = Some(Ask::Inspect(*vehicle));
        }
    }
    let names = ["inspect.values", "inspect.ways"].map(|key| ui.tr(key));
    let tabs = [
        (Id::of(("panel part", 0)), names[0].as_str()),
        (Id::of(("panel part", 1)), names[1].as_str()),
    ];
    if let Some(number) = ui.tabs(&mut room, Id::of("panel parts"), &tabs, *part) {
        *part = number;
    }
    room.cut_top(ui.px(12.0));
    if *part == 1 {
        // the ground of what is chosen is wider than its words
        room.min.x -= ui.px(12.0);
        ui.scroll(Id::of("panel buttons"), room, |ui, room| {
            buttons(ui, room, facts, &mut asked);
        });
        return asked;
    }
    match &facts.seen {
        Some(now) => {
            let groups = groups(ui, facts, now);
            ui.scroll(Id::of("panel values"), room, |ui, room| values(ui, room, &groups));
        }
        None => {
            let words = ui.tr("inspect.elsewhere");
            ui.words(&mut room, Role::TEXT, palette::SOFT, &words);
        }
    }
    asked
}

/// A vehicle with all there can be, for the tests of the windows.
#[cfg(test)]
pub fn example() -> VehicleFacts {
    use rsz_core::ByEnd;
    use rsz_sim::inspect::DieselState;

    let end = EndState {
        couplings: Couplings(0x7f),
        force: -1_234_567.0,
        crush: 0.35,
        ..EndState::default()
    };
    let powered = EndState {
        transfer: rsz_sim::inspect::Transfer {
            voltage: 3612.0,
            current: 1234.0,
            local: false,
        },
        broken: true,
        ..end
    };
    let seen = Inspection {
        ends: ByEnd([end, powered]),
        engine: Some(EngineState {
            main: [43, 42],
            second: [6, 6],
            power: 12_345.6,
            current: 2345.0,
            revolutions: 1500.0,
            motors: 1500.0,
            fans: 1500.0,
            blowers: [1500.0; 2],
            coolers: [1500.0; 2],
            shunting: Some(0.5),
            diesel: Some(DieselState {
                fuel_used: 1234.5,
                water: [81.5, 45.5],
                ..DieselState::default()
            }),
        }),
        devices: Devices {
            fuse: true,
            pantographs: ByEnd([Mark::Waiting, Mark::Blocked]),
            converter: Mark::Damaged,
            converter_overload: true,
            compressor_governor: true,
            pantograph_lock: true,
            pantograph_switch: true,
            ..Devices::default()
        },
        air: AirState {
            main_reservoir: Some(8.0),
            pantograph: Some((4.5, false)),
            delay: 12,
            ..AirState::default()
        },
        motion: MotionState {
            radius: Some(-1200.0),
            position: [-12_345.6, 234.5, 123_456.7],
            mass: 120_000.0,
            slips: true,
            ..MotionState::default()
        },
        stores: Stores {
            load: "passengers".into(),
            amount: [120.0, 240.0],
            unit: "pieces".into(),
            sand: Some(800.0),
            fuel: Some([600.0, 1200.0]),
        },
        damage: Damage(0x1ff),
        faults: Faults(0x3f),
        ..Inspection::default()
    };
    VehicleFacts {
        vehicle: VehicleId(3),
        name: "EN57AL-1230RA".into(),
        train: vec![
            (VehicleId(3), "EN57AL-1230RA".into()),
            (VehicleId(4), "EN57AL-1230S".into()),
        ],
        seen: Some(Box::new(seen)),
        position: rsz_core::glam::DVec3::ZERO,
        energy: Some([1234.5, -234.5]),
        may_tend: true,
        may_stop: true,
        has_start: true,
        log: LogFact::On(
            "C:\\Users\\Someone\\AppData\\Roaming\\RuSzyna\\physicslog\\en57al-1230ra.dat".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    fn press(facts: &VehicleFacts, id: Id) -> Option<Ask> {
        let mut ui = Ui::default();
        let size = Vec2::new(1920.0, 1080.0);
        ui.begin(size, UiInput::default(), 0.0);
        show(&mut ui, Some(facts), &mut 1, 900.0);
        ui.end();
        ui.focus(id);
        let input = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, input, 0.0);
        show(&mut ui, Some(facts), &mut 1, 900.0)
    }

    #[test]
    fn the_buttons_ask_for_what_they_say_and_only_who_may_has_them() {
        let mut facts = example();
        let vehicle = facts.vehicle;
        let tend = |what| {
            Some(Ask::Do {
                action: Action::Tend { vehicle, what },
                afar: true,
            })
        };
        let of = |key: &'static str| Id::of(("inspect", key));
        assert_eq!(press(&facts, of("inspect.break_pipe")), tend(Tending::BreakPipe));
        assert_eq!(press(&facts, of("inspect.fill")), tend(Tending::FillReservoir));
        assert_eq!(press(&facts, of("inspect.refuel")), tend(Tending::Refuel));
        assert_eq!(
            press(&facts, of("inspect.release")),
            tend(Tending::Releasers(true))
        );
        let forth = of("inspect.on");
        assert_eq!(press(&facts, forth), tend(Tending::Shift(500.0)));
        let off = Some(Ask::LogPhysics { vehicle, on: false });
        assert_eq!(press(&facts, Id::of("inspect.log")), off);
        // a train which goes isn't moved by hand
        if let Some(seen) = &mut facts.seen {
            seen.motion.speed = 30.0;
        }
        assert_eq!(press(&facts, forth), None);
        facts.may_tend = false;
        for key in ["inspect.break_pipe", "inspect.repair", "inspect.to_start"] {
            assert_eq!(press(&facts, of(key)), None, "{key}");
        }
        assert!(press(&facts, of("inspect.radio_stop")).is_some());
        facts.may_stop = false;
        assert_eq!(press(&facts, of("inspect.radio_stop")), None);
    }

    /// As the arrow of the original, which turned with the vehicle (#1358 there).
    #[test]
    fn it_says_which_end_goes_first() {
        let ui = Ui::default();
        let facts = example();
        let mut seen = facts.seen.clone().expect("it is given");
        let mut told = |along| {
            seen.along = along;
            let all = groups(&ui, &facts, &seen);
            let row = all[0].rows.iter().find(|row| row.name == ui.tr("inspect.turned"));
            row.expect("it is there").value.clone()
        };
        assert_eq!(told(true), ui.tr("inspect.front_first"));
        assert_eq!(told(false), ui.tr("inspect.rear_first"));
    }

    #[test]
    fn the_pressure_of_the_oil_is_in_megapascals() {
        let ui = Ui::default();
        let diesel = rsz_sim::inspect::DieselState {
            oil_pressure: 0.25,
            ..Default::default()
        };
        let now = EngineState {
            diesel: Some(diesel),
            ..EngineState::default()
        };
        let rows = engine(&ui, &now).rows;
        let row = rows.iter().find(|row| row.name == ui.tr("inspect.oil_pressure"));
        let expected = format!("{} MPa", number(ui.language(), 0.25, 2));
        assert_eq!(row.map(|row| &*row.value), Some(&*expected));
    }

    #[test]
    fn settings_are_written_as_on_the_vehicle() {
        assert_eq!(delay(0), "–");
        assert_eq!(delay(2), "P");
        assert_eq!(delay(4 | 8), "R+Mg");
        let ui = Ui::default();
        assert_eq!(status(&ui, 0), ui.tr("inspect.status_released"));
        assert!(status(&ui, 3).contains(", "));
    }
}
