// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Gauge.h, vehicle/Gauge.cpp, vehicle/gaugescale.h, vehicle/gaugepositions.h, vehicle/gaugeduplicates.h, vehicle/gaugewrap.cpp, vehicle/mainctrlact.h
//! A control or an indicator of a cab at work: the value it shows, the one it goes to, how its submodels move with it, and
//! which of its sounds it makes.

use rsz_input::DragDirection;
use rsz_vehicle_def::cab::{Control, ControlType, Drag, Gauge as GaugeDef, Motion, Shows};
use rsz_vehicle_def::sound::SoundDef;
use serde::{Deserialize, Serialize};

use crate::parts::CabParts;

/// How far the positions in a full turn worked out from the scale may be off a whole number: the definitions give the scales to
/// three decimals or so, and 0.167 for a sixth gives 5.988.
const TURN_TOLERANCE: f64 = 0.05;
/// As near as this a gauge has arrived.
const ARRIVED: f32 = 0.0001;
/// The digits a counter has.
const DIGITS: usize = 10;

/// What a gauge shows, or lets the driver set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Subject {
    /// The state of a device.
    Control(Control),
    /// A figure of the drive, from the table the screens get.
    Drive {
        /// The row: 0 is the train, the others are the vehicles with motors.
        row: u8,
        /// The figure in the row.
        column: u8,
    },
    /// A pressure in a vehicle of the unit.
    UnitPressure {
        /// The vehicle, from 0.
        vehicle: u8,
        /// 0 the brake cylinders, 1 the brake pipe, 2 the main pipe, 3 the control reservoir.
        place: u8,
    },
    /// The hand of the minutes of the clock.
    ClockMinutes,
    /// The hand of the hours.
    ClockHours,
}

impl From<Shows> for Subject {
    fn from(shows: Shows) -> Self {
        match shows {
            Shows::Control(control) => Self::Control(control),
            Shows::Drive { row, column } => Self::Drive { row, column },
            Shows::UnitPressure { vehicle, place } => Self::UnitPressure { vehicle, place },
        }
    }
}

/// A sound of a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GaugeSound {
    /// Its value rises.
    Increase,
    /// Its value falls.
    Decrease,
    /// What it stands for was switched on.
    On,
    /// It was switched off.
    Off,
    /// It reached this value.
    Value(i32),
}

/// How a submodel is moved from its place in the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Movement {
    /// It isn't.
    None,
    /// Turned round its `y` axis by so many turns.
    Turn(f32),
    /// Moved along its `z` axis by so many metres.
    Slide(f32),
    /// Turned round its `y` axis by so many turns, and so are its first child and that one's first child, each on its own.
    Wiper(f32),
    /// The children whose name begins with a digit are turned round their `y` axis: the one with `n` by `turns[n]`, 0 being the
    /// drum of the ones.
    Digits([f32; DIGITS]),
}

/// One pair of submodels of a control: the usual one, and the one shown while what it stands for is on.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    /// The usual submodel, by its name in the model.
    submodel: Option<String>,
    /// The one of the switched state.
    submodel_on: Option<String>,
    motion: Motion,
    scale: f32,
    offset: f32,
    end: Option<(f32, f32)>,
    table: Vec<(f32, f32)>,
}

impl Look {
    fn new(definition: &GaugeDef, parts: &CabParts, multiplier: f32) -> Self {
        let name = &definition.submodel;
        let find = |name: String| parts.has(&name).then_some(name);
        Self {
            // there's a possibility the default submodel was named with an _off suffix
            submodel: find(name.clone()).or_else(|| find(format!("{name}_off"))),
            submodel_on: find(format!("{name}_on")),
            motion: definition.motion,
            scale: definition.scale * multiplier,
            offset: definition.offset,
            end: definition.end.map(|(value, scale)| (value, scale * multiplier)),
            // the values of the table are in the units the file uses for the scale, which the multiplier converts the value to
            table: definition
                .scale_table
                .iter()
                .map(|(value, shown)| (value / multiplier, *shown))
                .collect(),
        }
    }

    /// What is shown for a value (`GetScaledValue`).
    fn scaled(&self, value: f32) -> f32 {
        if !self.table.is_empty() {
            return interpolate(&self.table, value);
        }
        let scale = match self.end {
            Some((end, end_scale)) => {
                // the original divides by an end of 0 too, and shows nothing sensible
                let share = if end == 0.0 {
                    0.0
                } else {
                    (value / end).clamp(0.0, 1.0)
                };
                self.scale + (end_scale - self.scale) * share
            }
            None => self.scale,
        };
        value * scale + self.offset
    }

    fn movement(&self, value: f32) -> Movement {
        let shown = self.scaled(value);
        match self.motion {
            Motion::None => Movement::None,
            Motion::Rotate => Movement::Turn(shown),
            Motion::Move => Movement::Slide(shown),
            Motion::Wiper => Movement::Wiper(shown),
            Motion::Digits => Movement::Digits(digits(shown)),
        }
    }
}

/// The turns of the drums of a counter, the ones first.
fn digits(shown: f32) -> [f32; DIGITS] {
    // what isn't a number shows as none
    let mut rest = if shown.is_finite() {
        (shown.floor() as i64).unsigned_abs()
    } else {
        0
    };
    std::array::from_fn(|_| {
        let digit = rest % 10;
        rest /= 10;
        -0.1 * digit as f32
    })
}

/// What a table shows for a value, its points sorted by their values; past its ends it stays at them. Two points of the same
/// value make a step.
pub fn interpolate(points: &[(f32, f32)], value: f32) -> f32 {
    let upper = points.partition_point(|(at, _)| *at <= value);
    match (
        upper.checked_sub(1).and_then(|lower| points.get(lower)),
        points.get(upper),
    ) {
        (None, first) => first.map_or(0.0, |(_, shown)| *shown),
        (Some((_, shown)), None) => *shown,
        (Some((from, low)), Some((to, high))) => low + (high - low) * ((value - from) / (to - from)),
    }
}

/// The number of positions in one full turn of a rotary switch of so many positions which turns by `scale` of a turn for each, if
/// it can turn on past its end the short way round: the full turn is a whole number of positions, all of them fit in it, and the
/// way on from the last to the first one is at most half a turn.
pub fn full_turn(scale: f32, positions: i32) -> Option<i32> {
    if positions < 2 || scale == 0.0 {
        return None;
    }
    let per_turn = 1.0 / f64::from(scale).abs();
    let turn = per_turn.round();
    if (per_turn - turn).abs() > TURN_TOLERANCE {
        // a lever, or a knob that stops at its ends
        return None;
    }
    let in_turn = turn as i32;
    let way_on = in_turn.saturating_sub(positions - 1);
    (way_on >= 1 && way_on.saturating_mul(2) <= in_turn).then_some(in_turn)
}

/// The value a switch has as seen one full turn earlier (it turns on past its last position to the first one) or later. The knob
/// stands the same there.
pub fn turned_round(value: f32, turn: i32, forward: bool) -> f32 {
    if forward {
        value - turn as f32
    } else {
        value + turn as f32
    }
}

/// The last of the positions with a sound a control reached on its way, both values in hundredths of a position: a lever moved
/// smoothly passes the positions rather than stops at them.
pub fn last_reached(mut positions: impl DoubleEndedIterator<Item = i32>, from: i32, to: i32) -> Option<i32> {
    let hundredths = |position: i32| position.saturating_mul(100);
    if to > from {
        positions.rfind(|position| hundredths(*position) > from && hundredths(*position) <= to)
    } else {
        positions.find(|position| hundredths(*position) < from && hundredths(*position) >= to)
    }
}

/// What became of a control asked to go to a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aimed {
    /// It is there already.
    Still,
    /// It goes there with a sound of its own.
    Sounds(GaugeSound),
    /// It goes there and has no sound for it: whoever moved it may play another one.
    Silent,
}

/// A control or an indicator.
#[derive(Clone, Debug, PartialEq)]
pub struct Gauge {
    /// What it is.
    pub shows: Subject,
    /// It is defined for the cab, whether its submodel is there or not.
    is_defined: bool,
    looks: Vec<Look>,
    friction: f32,
    kind: Option<ControlType>,
    drag: Drag,
    /// The value shown now, and the one it goes to.
    value: f32,
    target: f32,
    /// What it stands for is on, which its second submodel shows.
    is_on: bool,
    /// It was set between two positions once, so its sounds replace each other from now on.
    is_smooth: bool,
    increase: bool,
    decrease: bool,
    on: bool,
    off: bool,
    values: Vec<i32>,
}

/// How a control stands, without what its definition says of it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct GaugeMemory {
    /// Which one it is, for a definition may have changed since.
    pub shows: Subject,
    value: f32,
    target: f32,
    is_on: bool,
    is_smooth: bool,
}

impl Gauge {
    /// How it stands.
    pub(crate) fn memory(&self) -> GaugeMemory {
        GaugeMemory {
            shows: self.shows,
            value: self.value,
            target: self.target,
            is_on: self.is_on,
            is_smooth: self.is_smooth,
        }
    }

    /// Stands as it did.
    pub(crate) fn remember(&mut self, memory: &GaugeMemory) {
        self.value = memory.value;
        self.target = memory.target;
        self.is_on = memory.is_on;
        self.is_smooth = memory.is_smooth;
    }

    /// A control the cab hasn't got. It keeps its value all the same: the original starts engines with keys nobody drew.
    pub fn missing(control: Control) -> Self {
        Self {
            shows: Subject::Control(control),
            is_defined: false,
            looks: Vec::new(),
            friction: 0.0,
            kind: None,
            drag: Drag::None,
            value: 0.0,
            target: 0.0,
            is_on: false,
            is_smooth: false,
            increase: false,
            decrease: false,
            on: false,
            off: false,
            values: Vec::new(),
        }
    }

    /// A control of a definition. Its scale is multiplied: that of a pressure is given for 0.1 MPa.
    pub fn new(shows: impl Into<Subject>, definition: &GaugeDef, parts: &CabParts, multiplier: f32) -> Self {
        let mut looks = vec![Look::new(definition, parts, multiplier)];
        looks.retain(|look| look.submodel.is_some() || look.submodel_on.is_some());
        let is_heard = |sound: &Option<SoundDef>| sound.as_ref().is_some_and(|sound| !sound.is_empty());
        Self {
            shows: shows.into(),
            is_defined: true,
            looks,
            friction: definition.friction,
            kind: definition.control_type,
            drag: definition.drag,
            increase: is_heard(&definition.sound_increase),
            decrease: is_heard(&definition.sound_decrease),
            on: is_heard(&definition.sound_on),
            off: is_heard(&definition.sound_off),
            values: definition.sound_values.keys().copied().collect(),
            ..Self::missing(Control::MainCtrl)
        }
    }

    /// Adds another submodel of the control, which moves along with it. False if there is none.
    pub fn add_copy(&mut self, definition: &GaugeDef, parts: &CabParts, multiplier: f32) -> bool {
        let look = Look::new(definition, parts, multiplier);
        let is_there = look.submodel.is_some() || look.submodel_on.is_some();
        if is_there {
            self.looks.push(look);
        }
        is_there
    }

    /// Whether its usual submodel is in the model of the cab (`SubModel != nullptr`).
    pub fn is_present(&self) -> bool {
        self.looks.first().is_some_and(|look| look.submodel.is_some())
    }

    /// Whether the definition of the cab names it.
    pub fn is_defined(&self) -> bool {
        self.is_defined
    }

    /// The names of all its submodels in the model of the cab.
    pub fn submodels(&self) -> impl Iterator<Item = &str> {
        self.looks
            .iter()
            .flat_map(|look| [&look.submodel, &look.submodel_on])
            .filter_map(|name| name.as_deref())
    }

    /// How it works; a control without a type stays where it is put.
    pub fn kind(&self) -> ControlType {
        self.kind.unwrap_or_default()
    }

    /// Whether the definition says how it works.
    pub fn declares_kind(&self) -> bool {
        self.kind.is_some()
    }

    /// It springs back when let go.
    pub fn is_push(&self) -> bool {
        self.kind() != ControlType::Toggle
    }

    /// It stays where it is put, or springs back to its middle from two sides.
    pub fn is_toggle(&self) -> bool {
        matches!(self.kind(), ControlType::Toggle | ControlType::PushToggle)
    }

    /// A push button which only springs back to its rest, without a middle (`TGaugeType::push`).
    pub fn is_plain_push(&self) -> bool {
        self.kind() == ControlType::Push
    }

    /// It works as it is let go.
    pub fn is_delayed(&self) -> bool {
        self.kind() == ControlType::PushDelayed
    }

    /// Its scale is a table.
    pub fn has_table(&self) -> bool {
        self.looks.first().is_some_and(|look| !look.table.is_empty())
    }

    /// The way the mouse drags it to any place between its ends; a control which springs back isn't dragged.
    pub fn drag(&self) -> DragDirection {
        let direction = match self.drag {
            Drag::None => DragDirection::None,
            Drag::Up => DragDirection::Up,
            Drag::Down => DragDirection::Down,
            Drag::Left => DragDirection::Left,
            Drag::Right => DragDirection::Right,
        };
        direction.effective(self.is_push())
    }

    /// The offset and the scale of its first submodel.
    pub fn first_scale(&self) -> Option<(f32, f32)> {
        self.looks.first().map(|look| (look.offset, look.scale))
    }

    /// Shows nothing for 0.
    pub fn clear_offset(&mut self) {
        for look in &mut self.looks {
            look.offset = 0.0;
        }
    }

    /// The value it shows now.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// The value it goes to.
    pub fn target(&self) -> f32 {
        self.target
    }

    /// What it stands for is on.
    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// Its sounds replace each other: a control moved smoothly makes one after another.
    pub fn is_smooth(&self) -> bool {
        self.is_smooth
    }

    /// Asks it to go to a value (`UpdateValue`).
    pub fn aim(&mut self, value: f32) -> Aimed {
        let value = if value.is_finite() { value } else { 0.0 };
        let hundredths = |value: f32| (100.0 * f64::from(value)).round() as i32;
        let (from, to) = (hundredths(self.target), hundredths(value));
        if from == to {
            return Aimed::Still;
        }
        self.target = value;
        if to % 100 != 0 {
            self.is_smooth = true;
        }
        if let Some(position) = last_reached(self.values.iter().copied(), from, to) {
            return Aimed::Sounds(GaugeSound::Value(position));
        }
        if self.value < value && self.increase {
            Aimed::Sounds(GaugeSound::Increase)
        } else if self.value > value && self.decrease {
            Aimed::Sounds(GaugeSound::Decrease)
        } else {
            Aimed::Silent
        }
    }

    /// Asks a switch of so many positions to go past its last one to the first, or back past the first to the last
    /// (`UpdateValueWrapped`). A knob which turns all the way round turns on the same way, others jump there.
    pub fn aim_round(&mut self, value: f32, forward: bool, positions: i32) -> Aimed {
        let turn = self.looks.first().and_then(|look| {
            let is_even = look.motion == Motion::Rotate && look.end.is_none() && look.table.is_empty();
            is_even.then(|| full_turn(look.scale, positions)).flatten()
        });
        if let Some(turn) = turn {
            self.value = turned_round(self.value, turn, forward);
            self.target = turned_round(self.target, turn, forward);
            return self.aim(value);
        }
        let aimed = self.aim(value);
        self.value = self.target;
        aimed
    }

    /// Puts it at a value at once and without a sound (`PutValue`).
    pub fn put(&mut self, value: f32) {
        self.target = if value.is_finite() { value } else { 0.0 };
        self.value = self.target;
    }

    /// Goes on for a time \[s\]. `is_on` is the state of what it stands for. Returns the sound of a change of that.
    pub fn update(&mut self, dt: f32, is_on: bool) -> Option<GaugeSound> {
        if self.value != self.target {
            if self.friction > 0.0 && dt < 0.5 * self.friction {
                // no swinging about with a long time
                self.value += dt * (self.target - self.value) / self.friction;
                if (self.target - self.value).abs() <= ARRIVED {
                    self.value = self.target;
                }
            } else {
                self.value = self.target;
            }
        }
        if is_on == self.is_on {
            return None;
        }
        self.is_on = is_on;
        match is_on {
            true => self.on.then_some(GaugeSound::On),
            false => self.off.then_some(GaugeSound::Off),
        }
    }

    /// How each of its submodels stands, and whether it is seen; none for one which is always seen.
    pub fn poses(&self) -> impl Iterator<Item = Pose<'_>> {
        self.looks.iter().flat_map(move |look| {
            let movement = look.movement(self.value);
            // the usual submodel is always seen if there is none for the switched state
            let has_both = look.submodel_on.is_some();
            let usual = look.submodel.as_deref().map(|submodel| Pose {
                submodel,
                movement,
                visible: has_both.then_some(!self.is_on),
            });
            let on = look.submodel_on.as_deref().map(|submodel| Pose {
                submodel,
                movement,
                visible: Some(self.is_on),
            });
            usual.into_iter().chain(on)
        })
    }
}

/// How a submodel of the cab stands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose<'p> {
    /// Its name.
    pub submodel: &'p str,
    /// How it is moved.
    pub movement: Movement,
    /// Whether it is seen; none to leave that alone.
    pub visible: Option<bool>,
}

#[cfg(test)]
mod tests;
