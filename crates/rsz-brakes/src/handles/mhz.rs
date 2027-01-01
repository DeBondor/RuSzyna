// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp (TMHZ_EN57, TMHZ_K5P, TMHZ_6P)
//! The handles of the combined brake: [`MhzEn57`] (the models `MHZ_EN57` and `MHZ_K8P`), and [`MhzTimed`], which is both
//! the `MHZ_K5P` and the `MHZ_6P`.

use super::{DriverHandle, HandleBase, HandleInput, HandleParams, HandleSound};
use crate::flags::UniversalButtons;
use crate::flow::{clamp, in_detent, max, min, pf, pfva_soft, pfvd_soft, pr};
use crate::positions::{HandlePosition, PositionTable};
use serde::{Deserialize, Serialize};

/// What the speeds are divided by to get an opening (`LBDelay`).
const DELAY: f64 = 100.0;
/// The speed of the main valve.
const SPEED: f64 = 4.0;
/// How fast an overcharge comes in, by the button and by itself, bar/s.
const CHARGE_RATE: f64 = 0.03;

/// How the handles of the combined brake overcharge the pipe, from the definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Overload {
    /// The overpressure of the filling stroke, bar (`UnbrakeOverPressure`).
    overpressure: f64,
    /// The most the time reservoir is charged to (`OverloadMaxPressure`).
    highest: f64,
    /// How fast it is let out, 1/s (`OverloadPressureDecrease`).
    decrease: f64,
}

impl Overload {
    fn new(decrease: f64) -> Self {
        Self {
            overpressure: 0.0,
            highest: 1.0,
            decrease,
        }
    }

    fn set(&mut self, params: &HandleParams) {
        self.overpressure = max(0.0, params.overpressure);
        self.highest = params.overload_max;
        self.decrease = params.overload_decrease;
    }

    /// The overpressure there is now: a handle which has it by a button has none without the button pressed. Remembers
    /// whether it is.
    fn overpressure(&self, base: &mut HandleBase) -> f64 {
        base.manual_overload_active = base.buttons.contains(UniversalButtons::HIGH_PRESSURE);
        if base.manual_overload && !base.manual_overload_active {
            0.0
        } else {
            self.overpressure
        }
    }
}

/// Whether the time reservoir is being charged: by itself in the filling stroke, by the button up to the running position.
fn overcharging(base: &HandleBase, position: f64) -> bool {
    (in_detent(position, -1.0) && base.automatic_overload)
        || (position < 0.5 && base.buttons.contains(UniversalButtons::OVERLOAD))
}

/// The flow of the main valve, which drives the pipe to `target` from the supply or lets it out.
fn main_valve(target: f64, pipe: f64, supply: f64, speed: f64) -> f64 {
    if target > pipe {
        -pfva_soft(supply, pipe, speed / DELAY, target, 0.4)
    } else {
        pfvd_soft(pipe, 0.0, speed / DELAY, target, 0.4)
    }
}

/// The handle of the EN57 (`TMHZ_EN57`): it brakes by the angle, with the electropneumatic brake as well as with the
/// pipe. Positions: -1 filling stroke, 0 running, over 0.5 braking, up to 9 the full service brake, 10 emergency.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MhzEn57 {
    base: HandleBase,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// The time reservoir (`TP`): a unit of it raises the pressure by 0.08 bar.
    timed: f64,
    /// The electropneumatic brake asked for, 0 to 1; what the handle shows (`RP`).
    shown: f64,
    /// How far the cap of the reductor is turned, bar (`RedAdj`).
    adjustment: f64,
    overload: Overload,
}

impl Default for MhzEn57 {
    fn default() -> Self {
        Self {
            base: HandleBase::default(),
            control: 0.0,
            timed: 0.0,
            shown: 0.0,
            adjustment: 0.0,
            overload: Overload::new(0.045),
        }
    }
}

impl MhzEn57 {
    const POSITIONS: PositionTable =
        PositionTable([-1.0, 10.0, -1.0, 0.0, 0.0, 2.0, 9.0, 10.0, 0.0, 0.0, 0.0]);

    /// The pressure of the pipe a position asks for, bar (`LPP_RP`).
    fn pressure_at(position: f64) -> f64 {
        if position > 8.5 {
            5.0 - 0.15 * position - 0.35
        } else if position > 0.5 {
            5.0 - 0.15 * position - 0.1
        } else {
            5.0
        }
    }
}

impl DriverHandle for MhzEn57 {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        let HandleInput { pipe, supply, dt, .. } = *input;
        self.base.sounds = [0.0; 5];
        let position = clamp(input.position, -0.999, 9.999);

        // the time reservoir is let out only in the running position, though it is heard in all, and lost at once with
        // the control reservoir under 4.9 bar
        if self.timed > 0.0 && self.control > 4.9 {
            if in_detent(position, 0.0) {
                self.timed -= self.overload.decrease * dt;
            }
            self.base.set_sound(HandleSound::Timed, self.overload.decrease);
        } else {
            self.timed = 0.0;
        }

        let limit = min(
            Self::pressure_at(position) + self.timed * 0.08 + self.adjustment,
            supply,
        );

        // straight from the supply in the filling stroke, when there is an overpressure
        let overpressure = self.overload.overpressure(&mut self.base);
        let feed = if in_detent(position, -1.0) && overpressure > 0.0 {
            min(supply, 5.4 + self.adjustment + overpressure)
        } else {
            min(self.control, supply)
        };

        let rate = if limit > self.control { 60.0 } else { 13.0 };
        self.control += rate * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;

        let mut flow = main_valve(min(supply, feed), pipe, supply, SPEED);

        if overcharging(&self.base, position) {
            if self.timed < 5.0 {
                self.timed += dt;
            }
            if self.timed < self.overload.highest {
                self.timed -= 0.5 * dt;
            }
        }

        if in_detent(position, 10.0) || in_detent(position, -2.0) {
            flow = pf(0.0, pipe, 2.0 * SPEED / DELAY);
            self.base.sound_emergency(flow);
        } else {
            self.base.sound_main_valve(flow);
        }

        self.shown = if position < 1.5 {
            max(0.0, 0.125 * position)
        } else {
            min(1.0, 0.125 * position - 0.125)
        };
        flow * dt
    }

    /// Not a pressure: the electropneumatic brake the position asked for in the last step, 0 to 1.
    fn control_pressure(&self) -> f64 {
        self.shown
    }

    fn running_pressure(&self) -> f64 {
        5.0 + self.adjustment
    }

    fn ep_at(&self, position: f64) -> f64 {
        if position < 9.5 {
            clamp(0.125 * position, 0.0, 1.0)
        } else {
            0.0
        }
    }

    fn position(&self, position: HandlePosition) -> f64 {
        Self::POSITIONS.get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.base.sounds[sound as usize]
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }

    fn set_params(&mut self, params: &HandleParams) {
        self.base.set_overload(params);
        self.overload.set(params);
    }
}

/// The positions of a [`MhzTimed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MhzLayout {
    /// `MHZ_K5P`: -1 filling stroke, 0 releasing, 1 holding, 2 braking, 3 emergency.
    K5P,
    /// `MHZ_6P`: -1 filling stroke, 0 and 1 releasing, 2 holding, 3 braking, 4 emergency.
    SixPositions,
}

impl MhzLayout {
    const fn positions(self) -> PositionTable {
        PositionTable(match self {
            Self::K5P => [-1.0, 3.0, -1.0, 0.0, 1.0, 1.0, 2.0, 3.0, 0.0, 0.0, 0.0],
            Self::SixPositions => [-1.0, 4.0, -1.0, 0.0, 2.0, 2.0, 3.0, 4.0, 0.0, 0.0, 0.0],
        })
    }

    const fn holding(self) -> f64 {
        self.positions().get(HandlePosition::CutOff)
    }

    const fn emergency(self) -> f64 {
        self.positions().get(HandlePosition::Emergency)
    }

    /// The furthest the handle is taken to stand.
    const fn end(self) -> f64 {
        match self {
            Self::K5P => 2.999,
            Self::SixPositions => 3.999,
        }
    }
}

/// How an `MHZ_K5P` releases with the keys of the newer original (`SetRelease`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Release {
    /// The overcharge let in by itself after a braking, bar; 0, none (`ReleaseOvercharge`).
    overcharge: f64,
    /// How fast the pressure set rises, bar/s; 0, by the difference of the pressures (`ReleaseFillRate`).
    rate: f64,
    /// The overcharge let in, apart from that of the button and of the wave, bar (`ReleaseCharge`).
    charge: f64,
    /// From a braking until its release has let the overcharge in (`ReleaseOverchargeDue`).
    due: bool,
}

impl Release {
    /// Lets the overcharge in once the control reservoir is back at the working pressure, as fast as the button does; it goes
    /// down from there as any other. A braking lets it out, so that it ends at the pressure it would without it
    /// (`ChargeAfterBraking`).
    fn charge(&mut self, control: f64, releasing: bool, decrease: f64, dt: f64) {
        if self.overcharge <= 0.0 {
            return;
        }
        if control < 4.9 {
            self.due = true;
            self.charge = max(0.0, self.charge - CHARGE_RATE * dt);
        } else if releasing && self.due {
            self.charge = min(self.charge + CHARGE_RATE * dt, self.overcharge);
            self.due = self.charge < self.overcharge;
        } else {
            self.charge = max(0.0, self.charge - decrease * dt);
        }
    }
}

/// A handle which brakes and releases for as long as it is held (`TMHZ_K5P` and `TMHZ_6P`, the same but for their
/// positions).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MhzTimed {
    base: HandleBase,
    layout: MhzLayout,
    /// The control reservoir, bar (`CP`).
    control: f64,
    /// The time reservoir, bar (`TP`): the overcharge.
    timed: f64,
    /// How far the cap of the reductor is turned, bar (`RedAdj`).
    adjustment: f64,
    /// The filling stroke drives the pipe over the running pressure (`Fala`).
    wave: bool,
    overload: Overload,
    /// How much further the main valve opens in a filling stroke without it (`FillingStrokeFactor`).
    filling_factor: f64,
    /// Only of an `MHZ_K5P`.
    release: Release,
}

impl MhzTimed {
    /// A handle with these positions, which knows nothing of its definition yet.
    pub fn new(layout: MhzLayout) -> Self {
        Self {
            base: HandleBase::default(),
            layout,
            control: 0.0,
            timed: 0.0,
            adjustment: 0.0,
            wave: false,
            overload: Overload::new(0.002),
            filling_factor: 1.0,
            release: Release::default(),
        }
    }

    /// Its positions.
    pub fn layout(&self) -> MhzLayout {
        self.layout
    }
}

impl DriverHandle for MhzTimed {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn init(&mut self, pressure: f64) {
        self.control = pressure;
        self.base.timed = true;
        self.base.timed_ep = true;
    }

    fn step(&mut self, input: &HandleInput) -> f64 {
        let HandleInput { pipe, supply, dt, .. } = *input;
        self.base.sounds = [0.0; 5];
        let (holding, emergency) = (self.layout.holding(), self.layout.emergency());
        let position = clamp(input.position, -0.999, self.layout.end());

        // under 4.9 bar in the control reservoir the overcharge stays as it is
        if self.timed > 0.0 && self.control > 4.9 {
            self.timed -= self.overload.decrease * dt;
            self.base.set_sound(HandleSound::Timed, self.overload.decrease);
        }

        let limit = if in_detent(position, holding) {
            self.control
        } else if position > holding {
            3.4
        } else {
            5.0
        };
        let limit = min(limit, supply); // so it doesn't hold with less in the main pipe
        let releasing = position <= holding - 0.5;
        let rate = self.release.rate;
        if rate > 0.0 && releasing && self.control < limit {
            // evenly, slower over the last 0.05 bar
            let slowed = min(1.0, (limit - self.control) / 0.05);
            self.control = min(limit, self.control + rate * slowed * dt);
        } else {
            self.control += 9.0 * min((limit - self.control).abs(), 0.05) * pr(self.control, limit) * dt;
        }
        self.release
            .charge(self.control, releasing, self.overload.decrease, dt);

        let overpressure = self.overload.overpressure(&mut self.base);
        let mut target = min(supply, self.control + self.timed + self.adjustment);
        let mut speed = SPEED;
        if in_detent(position, -1.0) {
            if self.wave {
                target = 5.0 + self.timed + self.adjustment + overpressure;
                speed = 12.0;
            } else {
                speed *= self.filling_factor;
            }
        }
        if self.release.charge > 0.0 {
            // within the overcharge of the button or of the wave, not over it
            let charged = self.control + self.adjustment + self.release.charge;
            target = max(target, min(supply, charged));
        }
        let mut flow = main_valve(target, pipe, supply, speed);

        if overcharging(&self.base, position) && self.timed < self.overload.highest {
            self.timed += CHARGE_RATE * dt;
        }

        if in_detent(position, emergency) {
            flow = pf(0.0, pipe, 2.0 * speed / DELAY);
            self.base.sound_emergency(flow);
        } else {
            self.base.sound_main_valve(flow);
        }
        flow * dt
    }

    fn control_pressure(&self) -> f64 {
        self.control
    }

    fn running_pressure(&self) -> f64 {
        let overcharge = if self.release.charge > 0.0 {
            max(self.timed, self.release.charge)
        } else {
            self.timed
        };
        5.0 + overcharge + self.adjustment
    }

    fn position(&self, position: HandlePosition) -> f64 {
        self.layout.positions().get(position)
    }

    fn sound(&self, sound: HandleSound) -> f64 {
        self.base.sounds[sound as usize]
    }

    fn set_reductor(&mut self, adjustment: f64) {
        self.adjustment = adjustment;
    }

    fn set_params(&mut self, params: &HandleParams) {
        self.base.set_overload(params);
        self.overload.set(params);
        self.wave = params.overpressure > 0.01;
        self.filling_factor = 1.0 + params.filling_stroke;
        if self.layout == MhzLayout::K5P {
            self.release.overcharge = params.release_overcharge;
            self.release.rate = params.release_rate;
        }
    }
}
