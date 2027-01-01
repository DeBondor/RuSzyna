// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/wipers.cpp, physics/components/wipers.h
//! The windscreen wipers: their switches and the strokes of their arms.
//!
//! An electric motor parks a wiper which is switched off, the air of a pneumatic drive stops where its valve closes. The caller
//! gives the vehicle as many wipers as its model has ([`WiperState::fit`]) and steps them once a frame ([`update_wipers`]);
//! what they did is in [`WiperState::motions`], for their sounds and the drops on the glass.

use rsz_vehicle_def::fiz::{WiperControl, WiperDrive, WiperScheme, Wipers};

use super::state::{WIPER_SWITCHES, WiperArm, WiperMotion, WiperState, WiperStroke};
use crate::commands::CommandResult;
use crate::fleet::Turn;

/// The most wipers a vehicle can have. The original has no limit, but the positions of its switch can name only eight.
pub const MOST_WIPERS: usize = 32;

/// How many positions a switch can have (`Config::schemes`); those past the rows of the definition do nothing.
const POSITIONS: usize = 16;

/// What the wipers need to know in the step (`WiperSupply`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WiperSupply {
    /// The cab the common switch is used from, 0 none.
    pub cab: i32,
    /// The power of an electric drive.
    pub battery_on: bool,
    /// The air of a pneumatic drive \[bar\].
    pub main_reservoir_pressure: f64,
}

/// The row of the definition for a position of a switch, one of zeros without it.
fn scheme(config: &Wipers, position: i32) -> WiperScheme {
    usize::try_from(position)
        .ok()
        .filter(|position| *position < POSITIONS)
        .and_then(|position| config.schemes.get(position))
        .cloned()
        .unwrap_or_default()
}

/// Whether a wiper has a switch of its own (`HasOwnSwitch`).
pub fn has_own_switch(config: &Wipers, wiper: usize) -> bool {
    config.control == WiperControl::Single && wiper < WIPER_SWITCHES
}

/// The sweep of a wiper \[deg\] (`Angle`).
pub fn angle(config: &Wipers, wiper: usize) -> f64 {
    if let Some(Some(angle)) = config.angles.get(wiper) {
        return *angle;
    }
    // every other one turned the other way
    if wiper % 2 == 1 {
        -config.angle
    } else {
        config.angle
    }
}

/// The slowest stroke of a wiper on the air of a reducer, times the stroke of its row (`slowestStroke`).
const SLOWEST_STROKE: f64 = 10.0;

/// Whether the wipers go on the air of reducer valves (`HasReducer`). One giving no more than the least pressure counts as none.
pub fn has_reducer(config: &Wipers) -> bool {
    config.drive == WiperDrive::Pneumatic && config.reducer_max_pressure > config.min_pressure
}

/// How many times longer than its row says a stroke of a pneumatic wiper takes at the pressure of its air, 0 when it stands
/// (`StrokeSlowdown`).
///
/// With a reducer the air works against the friction of the drive and the drag of the blade: the stroke of the row at the full
/// outlet, twice as long at half the pressure over `MinPress=`, and under a tenth of it the wiper stalls.
fn stroke_slowdown(config: &Wipers, pressure: f64) -> f64 {
    let over = pressure - config.min_pressure;
    if over <= 0.0 {
        return 0.0;
    }
    if !has_reducer(config) {
        return 1.0;
    }
    let range = config.reducer_max_pressure - config.min_pressure;
    // the knob opened a little gives just this pressure, whatever the rounding
    if over * SLOWEST_STROKE < range * (1.0 - 1e-9) {
        return 0.0;
    }
    (range / over).max(1.0)
}

/// Moves a switch within the rows of the definition. Returns whether it moved.
fn step_switch(config: &Wipers, position: &mut i32, step: i32) -> bool {
    let last = config.positions.saturating_sub(1).max(0);
    let moved = position.saturating_add(step).clamp(0, last);
    let changed = moved != *position;
    *position = moved;
    changed
}

/// The wiper a channel of the masks of the glasses follows (0 R to 3 A), of the `count` wipers of the vehicle, the masks read
/// in the cab: 1 the front one, -1 the rear one, 0 none (`MaskChannelWiper`).
///
/// By default the wipers are counted from the end of that cab: in the front one the first one first, in the rear one the last
/// one first. With `CabWipers=`, fewer than the count, only the wipers of that cab: the first of them in the front cab, the next
/// ones in the rear one, in their order.
pub fn mask_channel_wiper(channel: usize, count: usize, cab: i32, cab_wipers: i32) -> Option<usize> {
    if cab == 0 {
        return None;
    }
    if mask_by_cab(count, cab_wipers) {
        let cab_wipers = usize::try_from(cab_wipers).ok()?;
        let first = if cab > 0 { 0 } else { cab_wipers };
        return (channel < cab_wipers && first + channel < count).then_some(first + channel);
    }
    let from_end = count.checked_sub(channel)?.checked_sub(1)?;
    Some(if cab > 0 { channel } else { from_end })
}

/// `CabWipers=` given for a vehicle of so many wipers: the masks follow the wipers of a cab (`MaskByCab`).
pub fn mask_by_cab(count: usize, cab_wipers: i32) -> bool {
    usize::try_from(cab_wipers).is_ok_and(|cab_wipers| cab_wipers > 0 && cab_wipers < count)
}

impl WiperState {
    /// Gives the vehicle as many wipers as its model has, never fewer than it had (`Fit`).
    pub fn fit(&mut self, count: usize) {
        let count = count.min(MOST_WIPERS);
        if count > self.arms.len() {
            self.arms.resize_with(count, WiperArm::default);
        }
    }

    /// Where a wiper is: 0 parked, 1 at the far end. One the model doesn't have stands parked (`Position`).
    pub fn position(&self, wiper: usize) -> f64 {
        self.arms.get(wiper).map_or(0.0, |arm| arm.position)
    }

    /// Whether a wiper goes back (`IsReturning`).
    pub fn is_returning(&self, wiper: usize) -> bool {
        self.arms.get(wiper).is_some_and(|arm| arm.returning)
    }

    /// The position of the switch a wiper goes by, its own or the common one (`SelectorPosition`).
    pub fn selector_of(&self, config: &Wipers, wiper: usize) -> i32 {
        self.selectors
            .get(wiper)
            .copied()
            .filter(|_| has_own_switch(config, wiper))
            .unwrap_or(self.selector)
    }

    /// Moves the switch of a wiper; without one of its own, the common one (`StepSelector`). Returns whether it moved.
    pub fn step_selector(&mut self, config: &Wipers, wiper: Option<usize>, step: i32) -> bool {
        let switch = wiper
            .filter(|wiper| has_own_switch(config, *wiper))
            .and_then(|wiper| self.selectors.get_mut(wiper))
            .unwrap_or(&mut self.selector);
        step_switch(config, switch, step)
    }

    /// Whether the valve of a wiper is shut, or its isolating switch open.
    fn is_cut_off(&self, wiper: usize) -> bool {
        self.cut_off.get(wiper).copied().unwrap_or_default()
    }

    /// The pressure the air drives a pneumatic wiper with \[bar\]: that of the main reservoir, through its reducer if it has one
    /// (`DrivePressure`). The knob spans the pressures the drive works at, so its whole turn sets the speed.
    fn drive_pressure(&self, config: &Wipers, wiper: usize, main_reservoir_pressure: f64) -> f64 {
        if !has_reducer(config) {
            return main_reservoir_pressure;
        }
        // a wiper past the knobs goes on a reducer open fully
        let setting = self.reducers.get(wiper).copied().unwrap_or(1.0);
        if setting <= 0.0 {
            return 0.0;
        }
        let full = config.reducer_max_pressure;
        let stall = config.min_pressure + (full - config.min_pressure) / SLOWEST_STROKE;
        let lowest = stall.min(full);
        (lowest + setting * (full - lowest)).min(main_reservoir_pressure)
    }

    /// The drive of a wiper is switched on and has its power (`isActive`).
    fn is_active(&self, config: &Wipers, wiper: usize, supply: &WiperSupply, slowdown: f64) -> bool {
        if self.is_cut_off(wiper) {
            return false;
        }
        let power = match config.drive {
            WiperDrive::Pneumatic => slowdown > 0.0,
            WiperDrive::Electric => supply.battery_on,
        };
        let mask = u32::from(scheme(config, self.selector_of(config, wiper)).mask);
        if has_own_switch(config, wiper) {
            return mask != 0 && power;
        }
        // the common switch works from the active cab, which counts the wipers from its end
        let bit = match supply.cab {
            1 => wiper,
            -1 => self.arms.len().saturating_sub(1 + wiper),
            _ => return false,
        };
        let works = u32::try_from(bit).is_ok_and(|bit| mask.checked_shr(bit).unwrap_or(0) & 1 != 0);
        works && power
    }

    /// The step of all wipers (`Update`).
    pub fn update(&mut self, config: &Wipers, supply: &WiperSupply, dt: f64) {
        self.motions.clear();
        self.motions.resize_with(self.arms.len(), WiperMotion::default);
        for wiper in 0..self.arms.len() {
            let pressure = self.drive_pressure(config, wiper, supply.main_reservoir_pressure);
            let slowdown = stroke_slowdown(config, pressure);
            let active = self.is_active(config, wiper, supply, slowdown);
            let cut_off = self.is_cut_off(wiper);
            let held = self.handle_held.get(wiper).copied().unwrap_or_default();
            let dragged = self.handle_dragged.get(wiper).copied().flatten();
            let selector = self.selector_of(config, wiper);
            let (Some(arm), Some(motion)) = (self.arms.get_mut(wiper), self.motions.get_mut(wiper)) else {
                continue;
            };
            let by_hand = config.drive == WiperDrive::Pneumatic && !active;
            if !by_hand {
                arm.handle = WiperStroke::None;
                if !cut_off {
                    *motion = arm.driven(config, selector, active, dt, slowdown);
                    continue;
                }
                // the isolating switch takes the supply of the park circuit too: it stops where it is, as the air does
            }
            arm.out_timer += dt;
            arm.park_timer += dt;
            if by_hand {
                // the air stops it where it is; its handle moves it then
                let step = dt / config.manual_stroke_time;
                match dragged {
                    Some(goal) => arm.dragged(goal, step),
                    None => arm.by_hand(held, step),
                }
            }
        }
    }
}

impl WiperArm {
    /// A stroke on the drive: out after the interval in the park position, back after the wait at the far end (`stepDriven`).
    fn driven(
        &mut self,
        config: &Wipers,
        selector: i32,
        active: bool,
        dt: f64,
        slowdown: f64,
    ) -> WiperMotion {
        let pneumatic = config.drive == WiperDrive::Pneumatic;
        // an electric wiper finishes a stroke by the position it started it in, the air follows the switch at once
        let mut scheme = scheme(
            config,
            if pneumatic {
                selector
            } else {
                self.working_position
            },
        );
        if pneumatic && slowdown > 1.0 {
            scheme.stroke_time *= slowdown;
        }
        let mut motion = WiperMotion::default();
        self.out_timer += dt;
        self.park_timer += dt;
        if !active && self.position <= 0.0 {
            return motion;
        }
        let step = 1.0 / scheme.stroke_time * dt;
        if !active {
            // an electric wiper switched off goes back to the park position
            self.position = (self.position - step).max(0.0);
            return motion;
        }
        if self.position < 1.0 && !self.returning && self.park_timer > scheme.interval {
            motion.stroke_out = true;
            self.position = (self.position + step).min(1.0);
        }
        if self.position > 0.0 && self.returning && self.out_timer > scheme.out_back_delay {
            motion.stroke_back = true;
            self.position = (self.position - step).max(0.0);
        }
        if self.position >= 1.0 {
            motion.at_end = true;
            self.park_timer = 0.0;
            self.returning = true;
        }
        if self.position <= 0.0 {
            motion.parked = true;
            self.out_timer = 0.0;
            self.returning = false;
            self.working_position = selector;
        }
        motion.moved_by_air = pneumatic && (motion.stroke_out || motion.stroke_back);
        motion
    }

    /// A pneumatic wiper whose handle is dragged: towards the place of the handle, no faster than a stroke by hand, and it stays where
    /// it is when it gets there (`stepDragged`).
    fn dragged(&mut self, goal: f64, step: f64) {
        self.handle = WiperStroke::None;
        let goal = goal.clamp(0.0, 1.0);
        if goal == self.position {
            return;
        }
        self.returning = goal < self.position;
        self.position = if self.returning {
            (self.position - step).max(goal)
        } else {
            (self.position + step).min(goal)
        };
    }

    /// A pneumatic wiper moved by the handle on its drive: out to the far end and back, again while the handle is held
    /// (`stepByHand`).
    fn by_hand(&mut self, held: bool, step: f64) {
        if self.handle == WiperStroke::None {
            if !held {
                return;
            }
            self.handle = WiperStroke::Out;
        }
        if self.handle == WiperStroke::Out {
            self.returning = false;
            self.position = (self.position + step).min(1.0);
            if self.position >= 1.0 {
                self.handle = WiperStroke::Back;
            }
            return;
        }
        self.returning = true;
        self.position = (self.position - step).max(0.0);
        if self.position <= 0.0 {
            self.returning = false;
            self.handle = if held { WiperStroke::Out } else { WiperStroke::None };
        }
    }
}

/// The wipers of the vehicle in a frame, with the air and the power they have now.
pub fn update_wipers(turn: &mut Turn<'_, '_>, dt: f64) {
    let own = turn.own();
    let state = own.state;
    let supply = WiperSupply {
        cab: state.cab.active,
        battery_on: state.electrics.low_voltage.battery_on,
        main_reservoir_pressure: state.air.supply.main_reservoir_pressure,
    };
    state.cab.wipers.update(&own.definition.fiz.wipers, &supply, dt);
}

/// [`crate::VehicleCommand::StepWiperSelector`].
pub fn step_wiper_selector(turn: &mut Turn<'_, '_>, wiper: Option<usize>, step: i32) -> CommandResult {
    let own = turn.own();
    Ok(own
        .state
        .cab
        .wipers
        .step_selector(&own.definition.fiz.wipers, wiper, step))
}

/// [`crate::VehicleCommand::ToggleWiperCutOff`]: the valve which cuts a wiper off its drive, or its isolating switch.
pub fn toggle_wiper_cut_off(turn: &mut Turn<'_, '_>, wiper: usize) -> CommandResult {
    let Some(cut_off) = turn.state_mut().cab.wipers.cut_off.get_mut(wiper) else {
        return Ok(false);
    };
    *cut_off = !*cut_off;
    Ok(true)
}

/// [`crate::VehicleCommand::HoldWiperHandle`]: the handle on the drive of a pneumatic wiper. It strokes out and back while held,
/// and ends the stroke it is on when let go; only one whose air doesn't drive it now moves by hand.
pub fn hold_wiper_handle(turn: &mut Turn<'_, '_>, wiper: usize, held: bool) -> CommandResult {
    let Some(handle) = turn.state_mut().cab.wipers.handle_held.get_mut(wiper) else {
        return Ok(false);
    };
    Ok(std::mem::replace(handle, held) != held)
}

/// [`crate::VehicleCommand::DragWiperHandle`]: the handle on the drive of a pneumatic wiper dragged with the mouse. The wiper stays where
/// it is let go (`DragHandle`).
pub fn drag_wiper_handle(turn: &mut Turn<'_, '_>, wiper: usize, position: Option<f64>) -> CommandResult {
    let Some(dragged) = turn.state_mut().cab.wipers.handle_dragged.get_mut(wiper) else {
        return Ok(false);
    };
    let position = position.map(|position| position.clamp(0.0, 1.0));
    Ok(std::mem::replace(dragged, position) != position)
}

/// [`crate::VehicleCommand::SetWiperReducer`]: the knob of the reducer of a pneumatic wiper (`SetReducer`).
pub fn set_wiper_reducer(turn: &mut Turn<'_, '_>, wiper: usize, setting: f64) -> CommandResult {
    let Some(reducer) = turn.state_mut().cab.wipers.reducers.get_mut(wiper) else {
        return Ok(false);
    };
    let setting = setting.clamp(0.0, 1.0);
    Ok(std::mem::replace(reducer, setting) != setting)
}

#[cfg(test)]
mod tests {
    use super::*;

    // The cases are those of tests/unit/test_wipers.cpp.

    const FRONT: WiperSupply = WiperSupply {
        cab: 1,
        battery_on: true,
        main_reservoir_pressure: 6.0,
    };

    /// The rows of an EP09: off, interval, two speeds. Four wipers.
    fn wipers(drive: WiperDrive, control: WiperControl) -> (Wipers, WiperState) {
        let row = |mask, stroke_time, interval, out_back_delay| WiperScheme {
            mask,
            stroke_time,
            interval,
            out_back_delay,
        };
        let config = Wipers {
            schemes: vec![
                row(0, 0.7, 0.0, 0.5),
                row(5, 0.7, 7.0, 0.5),
                row(12, 0.6, 0.7, 0.0),
                row(15, 0.5, 0.5, 0.25),
            ],
            positions: 4,
            drive,
            control,
            ..Wipers::default()
        };
        let mut state = WiperState::default();
        state.fit(4);
        (config, state)
    }

    fn common(drive: WiperDrive) -> (Wipers, WiperState) {
        wipers(drive, WiperControl::Common)
    }

    const DRIVES: [WiperDrive; 2] = [WiperDrive::Pneumatic, WiperDrive::Electric];

    fn run(config: &Wipers, state: &mut WiperState, supply: &WiperSupply, seconds: f64, dt: f64) {
        let mut step = 0;
        while f64::from(step) * dt < seconds {
            state.update(config, supply, dt);
            step += 1;
        }
    }

    #[test]
    fn a_wiper_takes_the_angle_it_is_given_or_turns_the_other_way_of_its_neighbour() {
        let config = Wipers {
            angle: 58.0,
            angles: [Some(50.0), None, Some(-40.0), None],
            ..Wipers::default()
        };
        assert_eq!(
            [0, 1, 2, 3, 4].map(|wiper| angle(&config, wiper)),
            [50.0, -58.0, -40.0, -58.0, 58.0]
        );
    }

    /// The steps of the wipers of `TDynamicObject` before they became a part of the vehicle, line by line.
    #[derive(Default)]
    struct Legacy {
        position: [f64; 4],
        out_timer: [f64; 4],
        park_timer: [f64; 4],
        working: [usize; 4],
        returning: [bool; 4],
    }

    impl Legacy {
        fn step(&mut self, rows: &[WiperScheme], switch: usize, cab: i32, battery: bool, dt: f64) {
            for i in 0..4 {
                let mask = i32::from(rows[switch].mask);
                let active = match cab {
                    1 => mask & (1 << i) != 0 && battery,
                    -1 => mask & (1 << (3 - i)) != 0 && battery,
                    _ => false,
                };
                let row = &rows[self.working[i]];
                self.out_timer[i] += dt;
                self.park_timer[i] += dt;
                if !active && self.position[i] <= 0.0 {
                    continue;
                }
                let step = 1.0 / row.stroke_time * dt;
                if self.position[i] > 0.0 && !active {
                    self.position[i] = (self.position[i] - step).max(0.0);
                    continue;
                }
                if self.position[i] < 1.0 && !self.returning[i] && self.park_timer[i] > row.interval {
                    self.position[i] = (self.position[i] + step).min(1.0);
                }
                if self.position[i] > 0.0 && self.returning[i] && self.out_timer[i] > row.out_back_delay {
                    self.position[i] = (self.position[i] - step).max(0.0);
                }
                if self.position[i] >= 1.0 {
                    self.park_timer[i] = 0.0;
                    self.returning[i] = true;
                }
                if self.position[i] <= 0.0 {
                    self.out_timer[i] = 0.0;
                    self.returning[i] = false;
                    self.working[i] = switch;
                }
            }
        }
    }

    #[test]
    fn electric_wipers_on_one_switch_move_as_they_did() {
        let (config, mut state) = common(WiperDrive::Electric);
        let mut legacy = Legacy::default();
        let (mut switch, mut cab, mut battery) = (0, 1, true);
        for step in 0..40000_i32 {
            if step % 997 == 0 {
                switch = (switch + 1 + step / 997 % 3) % 4;
                state.step_selector(&config, None, switch - state.selector);
            }
            if step % 4513 == 0 {
                cab = match cab {
                    1 => -1,
                    -1 => 0,
                    _ => 1,
                };
            }
            if step % 7919 == 0 {
                battery = !battery;
            }
            let dt = 0.005 + 0.001 * f64::from(step % 37);
            legacy.step(&config.schemes, switch as usize, cab, battery, dt);
            let supply = WiperSupply {
                cab,
                battery_on: battery,
                main_reservoir_pressure: 0.0,
            };
            state.update(&config, &supply, dt);
            for wiper in 0..4 {
                assert_eq!(
                    state.position(wiper),
                    legacy.position[wiper],
                    "step {step}, wiper {wiper}"
                );
                assert_eq!(state.is_returning(wiper), legacy.returning[wiper]);
            }
        }
    }

    #[test]
    fn an_electric_wiper_parks_and_a_pneumatic_one_stops_where_it_is() {
        let (config, mut state) = common(WiperDrive::Electric);
        state.step_selector(&config, None, 3);
        run(&config, &mut state, &FRONT, 0.3, 0.02);
        assert!(state.position(0) > 0.3);
        state.step_selector(&config, None, -3);
        run(&config, &mut state, &FRONT, 2.0, 0.02);
        assert_eq!(state.position(0), 0.0);

        let (config, mut state) = common(WiperDrive::Pneumatic);
        state.step_selector(&config, None, 3); // 0.5 s a stroke, after 0.5 s parked
        run(&config, &mut state, &FRONT, 0.8, 0.02);
        let stopped = state.position(0);
        assert!(stopped > 0.3 && stopped < 1.0);
        state.step_selector(&config, None, -3);
        run(&config, &mut state, &FRONT, 5.0, 0.02);
        assert_eq!((state.position(0), state.position(2)), (stopped, stopped));
        state.step_selector(&config, None, 3);
        state.update(&config, &FRONT, 0.02);
        assert!(state.position(0) > stopped);
    }

    #[test]
    fn a_pneumatic_wiper_works_only_above_the_pressure_it_needs() {
        let (mut config, mut state) = common(WiperDrive::Pneumatic);
        config.min_pressure = 3.0;
        state.step_selector(&config, None, 3);
        let supply = |battery_on, main_reservoir_pressure| WiperSupply {
            cab: 1,
            battery_on,
            main_reservoir_pressure,
        };
        run(&config, &mut state, &supply(true, 2.9), 1.0, 0.02);
        assert_eq!(state.position(0), 0.0);
        run(&config, &mut state, &supply(false, 3.1), 0.2, 0.02); // no battery needed
        let position = state.position(0);
        assert!(position > 0.0);
        run(&config, &mut state, &supply(true, 2.0), 1.0, 0.02); // the air gone, it stops
        assert_eq!(state.position(0), position);
    }

    #[test]
    fn a_pneumatic_wiper_takes_a_new_speed_at_once_an_electric_one_parked() {
        for (drive, seconds, stroke) in [
            (WiperDrive::Pneumatic, 0.8, 0.5),
            (WiperDrive::Electric, 0.5, 0.7),
        ] {
            let (config, mut state) = common(drive);
            state.step_selector(&config, None, 2); // 0.6 s a stroke, after 0.7 s parked
            // the pneumatic one waits the 0.7 s of its row, the electric one starts by the row it found parked, at once
            run(&config, &mut state, &FRONT, seconds, 0.02);
            assert!(state.position(2) > 0.0 && !state.is_returning(2));
            state.step_selector(&config, None, 1); // 0.5 s a stroke
            let before = state.position(2);
            state.update(&config, &FRONT, 0.02);
            assert!(
                (state.position(2) - before - 0.02 / stroke).abs() < 1e-7,
                "{drive:?}"
            );
        }
    }

    #[test]
    fn wipers_of_their_own_switches_work_each_by_its_switch() {
        let (config, mut state) = wipers(WiperDrive::Pneumatic, WiperControl::Single);
        state.step_selector(&config, Some(0), 2);
        assert_eq!(
            (state.selector_of(&config, 0), state.selector_of(&config, 1)),
            (2, 0)
        );
        let nobody = WiperSupply {
            cab: 0,
            battery_on: false,
            ..FRONT
        };
        run(&config, &mut state, &nobody, 1.0, 0.02); // after the 0.7 s of row 2 parked
        assert!(state.position(0) > 0.0);
        assert_eq!(state.position(1), 0.0);
        // the common switch moves none of them
        state.step_selector(&config, None, 3);
        run(&config, &mut state, &FRONT, 0.2, 0.02);
        assert_eq!(state.position(1), 0.0);
        // a switch goes only as far as the rows
        assert!(!state.step_selector(&config, Some(1), -1));
        assert!(state.step_selector(&config, Some(1), 10));
        assert_eq!(state.selector_of(&config, 1), 3);
    }

    #[test]
    fn the_common_switch_stays_within_the_rows() {
        let (config, mut state) = common(WiperDrive::Electric);
        assert!(!state.step_selector(&config, None, -1));
        // under one switch the switches of the wipers are that switch
        assert!(state.step_selector(&config, Some(2), 9));
        assert_eq!((state.selector, state.selector_of(&config, 2)), (3, 3));
        let mut none = WiperState::default();
        assert!(!none.step_selector(&Wipers::default(), None, 1));
        assert_eq!(none.selector, 0);
    }

    #[test]
    fn a_wiper_cut_off_its_drive_stops_where_it_is_while_the_others_work() {
        for drive in DRIVES {
            let (config, mut state) = common(drive);
            state.step_selector(&config, None, 3);
            run(&config, &mut state, &FRONT, 0.6, 0.02);
            state.cut_off[1] = true;
            let stopped = state.position(1);
            assert!(stopped > 0.0 && stopped < 1.0);
            run(&config, &mut state, &FRONT, 3.0, 0.02);
            assert_eq!(state.position(1), stopped);
            let mut moved = false;
            for _ in 0..50 {
                let before = state.position(0);
                state.update(&config, &FRONT, 0.02);
                moved |= state.position(0) != before;
            }
            assert!(moved);
            // put back on its drive with the switch off: the electric one parks, the pneumatic one stays
            state.step_selector(&config, None, -3);
            state.cut_off[1] = false;
            run(&config, &mut state, &FRONT, 3.0, 0.02);
            let parked = if drive == WiperDrive::Pneumatic {
                stopped
            } else {
                0.0
            };
            assert_eq!(state.position(1), parked);
        }
    }

    #[test]
    fn the_handle_moves_a_pneumatic_wiper_without_its_air() {
        let (config, mut state) = common(WiperDrive::Pneumatic);
        let no_air = WiperSupply {
            main_reservoir_pressure: 0.0,
            ..FRONT
        };
        state.handle_held[0] = true;
        run(&config, &mut state, &no_air, 0.5, 0.01);
        assert!((state.position(0) - 0.5).abs() < 0.03 && !state.is_returning(0));
        assert_eq!(state.position(1), 0.0);
        state.handle_held[0] = false;
        run(&config, &mut state, &no_air, 0.6, 0.01);
        assert!(state.position(0) > 0.8 && state.is_returning(0));
        run(&config, &mut state, &no_air, 3.0, 0.01);
        assert_eq!(state.position(0), 0.0);
        // held on, it goes again after the park position
        state.handle_held[0] = true;
        run(&config, &mut state, &no_air, 2.2, 0.01);
        assert!(state.position(0) > 0.0 && !state.is_returning(0));
    }

    #[test]
    fn the_handle_doesnt_move_a_wiper_with_a_working_drive() {
        let (config, mut electric) = common(WiperDrive::Electric);
        electric.handle_held[0] = true;
        run(&config, &mut electric, &FRONT, 1.0, 0.02);
        assert_eq!(electric.position(0), 0.0);

        let (config, mut reference) = common(WiperDrive::Pneumatic);
        reference.step_selector(&config, None, 1);
        let mut held = reference.clone();
        held.handle_held[0] = true;
        for _ in 0..200 {
            held.update(&config, &FRONT, 0.02);
            reference.update(&config, &FRONT, 0.02);
            assert_eq!(held.position(0), reference.position(0));
        }
    }

    #[test]
    fn a_dragged_handle_takes_a_wiper_without_its_air_to_its_place_and_leaves_it_there() {
        let (config, mut state) = common(WiperDrive::Pneumatic);
        let no_air = WiperSupply {
            main_reservoir_pressure: 0.0,
            ..FRONT
        };
        state.handle_dragged[0] = Some(0.4);
        run(&config, &mut state, &no_air, 0.2, 0.01);
        assert!((state.position(0) - 0.2).abs() < 0.02, "no faster than by hand");
        assert!(!state.is_returning(0));
        run(&config, &mut state, &no_air, 1.0, 0.01);
        assert_eq!([0, 1].map(|wiper| state.position(wiper)), [0.4, 0.0]);
        state.handle_dragged[0] = Some(0.1);
        run(&config, &mut state, &no_air, 1.0, 0.01);
        assert!((state.position(0) - 0.1).abs() < 1e-9 && state.is_returning(0));
        // let go
        state.handle_dragged[0] = None;
        run(&config, &mut state, &no_air, 3.0, 0.01);
        assert!((state.position(0) - 0.1).abs() < 1e-9);
        // beyond the end: to the end
        state.handle_dragged[0] = Some(1.7);
        run(&config, &mut state, &no_air, 2.0, 0.01);
        assert_eq!(state.position(0), 1.0);
    }

    #[test]
    fn a_dragged_handle_doesnt_move_a_wiper_with_a_working_drive() {
        let (config, mut electric) = common(WiperDrive::Electric);
        electric.handle_dragged[0] = Some(0.5);
        run(&config, &mut electric, &FRONT, 1.0, 0.02);
        assert_eq!(electric.position(0), 0.0);

        let (config, mut reference) = common(WiperDrive::Pneumatic);
        reference.step_selector(&config, None, 1);
        let mut dragged = reference.clone();
        dragged.handle_dragged[0] = Some(0.5);
        for _ in 0..200 {
            dragged.update(&config, &FRONT, 0.02);
            reference.update(&config, &FRONT, 0.02);
            assert_eq!(dragged.position(0), reference.position(0));
        }
    }

    /// Pneumatic wipers which move above 1.5 bar, with reducers of 5 bar.
    fn reduced() -> (Wipers, WiperState) {
        let (mut config, state) = common(WiperDrive::Pneumatic);
        config.min_pressure = 1.5;
        config.reducer_max_pressure = 5.0;
        (config, state)
    }

    fn near(value: f64, wanted: f64, share: f64) {
        assert!((value - wanted).abs() <= share * wanted, "{value} for {wanted}");
    }

    #[test]
    fn the_reducer_sets_the_pressure_and_the_pressure_the_speed() {
        let (config, mut state) = reduced();
        let mut pressure = |setting, main| {
            state.reducers[0] = setting;
            state.drive_pressure(&config, 0, main)
        };
        assert_eq!(pressure(0.0, 8.0), 0.0);
        near(pressure(0.001, 8.0), 1.85, 0.002);
        near(stroke_slowdown(&config, pressure(0.001, 8.0)), 10.0, 0.02); // it moves, slowest
        near(pressure(0.5, 8.0), 3.425, 1e-9);
        assert_eq!(pressure(0.5, 2.0), 2.0); // never above the main reservoir
        assert_eq!(pressure(1.0, 8.0), 5.0);
        assert_eq!(stroke_slowdown(&config, 5.0), 1.0);
        near(stroke_slowdown(&config, 3.25), 2.0, 1e-9);
        near(stroke_slowdown(&config, 1.85), 10.0, 1e-9);
        assert_eq!([1.8, 1.0].map(|bar| stroke_slowdown(&config, bar)), [0.0, 0.0]);
    }

    #[test]
    fn a_wiper_strokes_slower_with_its_reducer_turned_down_and_stands_with_it_closed() {
        let time_to_end = |setting| {
            let (config, mut state) = reduced();
            state.reducers[0] = setting;
            state.step_selector(&config, None, 3); // 0.5 s a stroke at the full outlet, after 0.5 s parked
            let mut steps = 0;
            while state.position(0) < 1.0 && steps < 2000 {
                state.update(&config, &FRONT, 0.01);
                steps += 1;
            }
            f64::from(steps) * 0.01
        };
        near(time_to_end(1.0), 1.0, 0.03);
        near(time_to_end(1.4 / 3.15), 1.5, 0.03); // 3.25 bar: the stroke twice as long
        assert!(time_to_end(0.0) >= 20.0);

        let (config, mut state) = reduced();
        state.step_selector(&config, None, 3);
        state.reducers[1] = 0.0; // each has its own
        run(&config, &mut state, &FRONT, 0.8, 0.02);
        let stopped = state.position(0);
        assert!(stopped > 0.0 && stopped < 1.0);
        assert_eq!(state.position(1), 0.0);
        state.reducers[0] = 0.0; // it stops where it is
        run(&config, &mut state, &FRONT, 2.0, 0.02);
        assert_eq!(state.position(0), stopped);
    }

    #[test]
    fn without_a_reducer_the_knob_changes_nothing() {
        let (mut config, mut state) = common(WiperDrive::Pneumatic);
        assert_eq!(state.reducers, [1.0; WIPER_SWITCHES]);
        state.reducers[0] = 0.1;
        // one giving no more than the least pressure counts as none, nor has an electric wiper any
        for (drive, min_pressure, reducer) in [
            (WiperDrive::Pneumatic, 3.0, 0.0),
            (WiperDrive::Pneumatic, 5.0, 5.0),
            (WiperDrive::Electric, 0.0, 5.0),
        ] {
            (config.drive, config.min_pressure, config.reducer_max_pressure) = (drive, min_pressure, reducer);
            assert!(!has_reducer(&config));
            assert_eq!(state.drive_pressure(&config, 0, 8.0), 8.0);
            assert_eq!(stroke_slowdown(&config, min_pressure + 0.1), 1.0);
        }
    }

    #[test]
    fn only_a_pneumatic_wiper_moves_by_air() {
        for drive in DRIVES {
            let (config, mut state) = common(drive);
            state.step_selector(&config, None, 3);
            let (mut out, mut air) = (false, false);
            for _ in 0..50 {
                state.update(&config, &FRONT, 0.02);
                out |= state.motions[0].stroke_out;
                air |= state.motions[0].moved_by_air;
            }
            assert!(out);
            assert_eq!(air, drive == WiperDrive::Pneumatic);
        }
    }

    #[test]
    fn the_channels_of_the_masks_follow_the_wipers_from_the_end_of_the_cab() {
        for ((channel, count, cab, cab_wipers), wiper) in [
            ((0, 4, 1, 0), Some(0)),
            ((1, 4, 1, 0), Some(1)),
            ((3, 4, 1, 0), Some(3)),
            ((0, 4, -1, 0), Some(3)),
            ((1, 4, -1, 0), Some(2)),
            ((2, 2, 1, 0), None), // a channel without a wiper
            ((0, 4, 0, 0), None), // no cab
            // all the wipers at one cab count as not given
            ((0, 4, -1, 4), Some(3)),
            ((1, 4, -1, 6), Some(2)),
            // two at each cab, the first two at the front one: one mask for both cabs
            ((0, 4, 1, 2), Some(0)),
            ((1, 4, 1, 2), Some(1)),
            ((0, 4, -1, 2), Some(2)),
            ((1, 4, -1, 2), Some(3)),
            ((2, 4, 1, 2), None),
            ((3, 4, -1, 2), None),
            ((0, 4, 0, 2), None),
            // one at each cab
            ((0, 2, 1, 1), Some(0)),
            ((0, 2, -1, 1), Some(1)),
            ((1, 2, -1, 1), None),
            // the rear cab short of wipers
            ((1, 3, -1, 2), None),
        ] {
            assert_eq!(mask_channel_wiper(channel, count, cab, cab_wipers), wiper);
        }
    }

    #[test]
    fn a_wiper_the_model_doesnt_have_stands_parked() {
        let (config, mut state) = common(WiperDrive::Electric);
        assert_eq!((state.position(7), state.is_returning(7)), (0.0, false));
        state.fit(2); // never fewer
        assert_eq!(state.arms.len(), 4);
        // nor does a switch past the rows do anything, or a wiper past the bits of the mask
        state.selector = 200;
        state.fit(usize::MAX);
        state.update(&config, &WiperSupply { cab: -1, ..FRONT }, 0.02);
        assert_eq!(state.arms.len(), MOST_WIPERS);
    }
}
