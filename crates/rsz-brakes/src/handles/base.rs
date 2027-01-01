// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp, physics/brakes.h (TDriverHandle), physics/components/braking.h
//! What all driver's valves share: the trait, its input and the settings (`TDriverHandle`).

use crate::flags::UniversalButtons;
use crate::positions::HandlePosition;
use serde::{Deserialize, Serialize};
use std::fmt::Debug;

/// What a driver's valve is given for a step (the parameters of `GetPF`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct HandleInput {
    /// Where the handle stands. That of an independent brake goes from 0 to 1.
    pub position: f64,
    /// The pressure in what the valve drives, bar: the brake pipe, or the cylinders for the independent brake.
    pub pipe: f64,
    /// The pressure the valve is fed with, bar: that of the main pipe.
    pub supply: f64,
    /// The length of the step, s.
    pub dt: f64,
    /// The pressure in the brake pipes of the train, bar (`ep`). None of the valves of the original reads it.
    pub train_pipe: f64,
}

/// The settings of a driver's valve in the definition of the vehicle (the parameters of `SetParams`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandleParams {
    /// The filling stroke overcharges the pipe by itself (`HAO`).
    pub automatic_overload: bool,
    /// A button does it (`HMO`).
    pub manual_overload: bool,
    /// The overpressure of the filling stroke, bar (`HGDP1`).
    pub overpressure: f64,
    /// How much further the valve opens in the filling stroke (`HGDP2`).
    pub filling_stroke: f64,
    /// The most the overcharge raises the pressure, bar (`OMP`).
    pub overload_max: f64,
    /// How fast the overcharge goes away, bar/s (`OPD`).
    pub overload_decrease: f64,
    /// The overcharge an `MHZ_K5P` lets in by itself when it releases after a braking, bar; 0, none (`OMPAuto`).
    pub release_overcharge: f64,
    /// How fast an `MHZ_K5P` raises the pressure it sets when it releases, bar/s; 0, by the difference of the pressures
    /// (`BPFillRate`).
    pub release_rate: f64,
}

impl Default for HandleParams {
    /// What a definition which says nothing of them gives.
    fn default() -> Self {
        Self {
            automatic_overload: false,
            manual_overload: false,
            overpressure: 0.0,
            filling_stroke: 0.0,
            overload_max: 1.0,
            overload_decrease: 0.002,
            release_overcharge: 0.0,
            release_rate: 0.0,
        }
    }
}

/// A sound of a driver's valve (`s_fv4a_*`): the index of its flow in [`HandleBase::sounds`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HandleSound {
    /// The pipe let out in service braking.
    Braking = 0,
    /// The pipe filled.
    Releasing = 1,
    /// The pipe let out in the emergency brake.
    Emergency = 2,
    /// The control air of the release wave.
    Wave = 3,
    /// The air of the time reservoir.
    Timed = 4,
}

/// What every driver's valve has.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HandleBase {
    /// The filling stroke overcharges the pipe by itself (`AutoOvrld`).
    pub automatic_overload: bool,
    /// A button does it (`ManualOvrld`).
    pub manual_overload: bool,
    /// That button is pressed (`ManualOvrldActive`).
    pub manual_overload_active: bool,
    /// The universal buttons pressed (`UniversalFlag`).
    pub buttons: UniversalButtons,
    /// The highest position (`i_bcpno`).
    pub last_position: i32,
    /// The valve works by the time its handle is held, not by where it stands (`Time`).
    pub timed: bool,
    /// The same of its electropneumatic brake (`TimeEP`).
    pub timed_ep: bool,
    /// The flows to be heard, by [`HandleSound`] (`Sounds`).
    pub sounds: [f64; 5],
}

impl HandleBase {
    /// The state of a new valve with this highest position; most have 6.
    pub fn new(last_position: i32) -> Self {
        Self {
            automatic_overload: false,
            manual_overload: false,
            manual_overload_active: false,
            buttons: UniversalButtons::NONE,
            last_position,
            timed: false,
            timed_ep: false,
            sounds: [0.0; 5],
        }
    }

    /// Sets the flow of a sound.
    pub fn set_sound(&mut self, sound: HandleSound, flow: f64) {
        self.sounds[sound as usize] = flow;
    }

    /// Sets the sound of what the main valve lets out of the pipe, or into it with a minus.
    pub(super) fn sound_main_valve(&mut self, flow: f64) {
        if flow > 0.0 {
            self.set_sound(HandleSound::Braking, flow);
        } else {
            self.set_sound(HandleSound::Releasing, -flow);
        }
    }

    /// Sets the sound of the pipe let out in the emergency brake, which silences the others but for the time reservoir.
    pub(super) fn sound_emergency(&mut self, flow: f64) {
        self.set_sound(HandleSound::Emergency, flow);
        self.set_sound(HandleSound::Releasing, 0.0);
        self.set_sound(HandleSound::Braking, 0.0);
        self.set_sound(HandleSound::Wave, 0.0);
    }

    /// Takes the overcharge settings of a definition.
    pub(super) fn set_overload(&mut self, params: &HandleParams) {
        self.automatic_overload = params.automatic_overload;
        self.manual_overload = params.manual_overload;
    }
}

impl Default for HandleBase {
    fn default() -> Self {
        Self::new(6)
    }
}

/// The driver's valve: of the train brake, which drives the brake pipe, or of the independent brake.
///
/// The methods with a body do what `TDriverHandle` does, which is nothing; a valve overrides those its C++ class
/// overrides.
pub trait DriverHandle: Debug + Send + Sync {
    /// What it has in common with the others.
    fn base(&self) -> &HandleBase;

    /// The same, to change.
    fn base_mut(&mut self) -> &mut HandleBase;

    /// Puts the valve into its state at the start (`Init`): for the train brake with the pressure in the pipe, bar, for the
    /// independent one with the highest it is to give. Some valves keep what they had, as in the original.
    fn init(&mut self, _pressure: f64) {
        self.base_mut().timed = false;
        self.base_mut().timed_ep = false;
    }

    /// A step (`GetPF`). Gives the air it lets out of the pipe in it, or into the pipe with a minus.
    fn step(&mut self, input: &HandleInput) -> f64;

    /// The pressure it shows, bar (`GetCP`): of its control reservoir, or another one the original has chosen.
    fn control_pressure(&self) -> f64 {
        0.0
    }

    /// The pressure it keeps the pipe at in the running position, bar (`GetRP`).
    fn running_pressure(&self) -> f64 {
        0.0
    }

    /// The electropneumatic brake it asks for now (`GetEP()`).
    fn ep(&self) -> f64 {
        0.0
    }

    /// The electropneumatic brake it asks for in a position (`GetEP(pos)`).
    fn ep_at(&self, _position: f64) -> f64 {
        0.0
    }

    /// Where the handle stands for this purpose (`GetPos`).
    fn position(&self, _position: HandlePosition) -> f64 {
        0.0
    }

    /// The flow of a sound (`GetSound`).
    fn sound(&self, _sound: HandleSound) -> f64 {
        0.0
    }

    /// Turns the cap of the pressure regulator, bar (`SetReductor`).
    fn set_reductor(&mut self, _adjustment: f64) {}

    /// Sets it up from the definition (`SetParams`).
    fn set_params(&mut self, _params: &HandleParams) {}
}

/// A driver's valve which does nothing (`TDriverHandle` itself): what the original gives a vehicle with none, or with one
/// it knows no model of, the Westinghouse among them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PlainHandle {
    /// All there is of it.
    pub base: HandleBase,
}

impl DriverHandle for PlainHandle {
    fn base(&self) -> &HandleBase {
        &self.base
    }

    fn base_mut(&mut self) -> &mut HandleBase {
        &mut self.base
    }

    fn step(&mut self, _input: &HandleInput) -> f64 {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_handle_does_nothing() {
        let mut handle = PlainHandle::default();
        assert_eq!(handle.base.last_position, 6);
        handle.base.timed = true;
        handle.base.timed_ep = true;
        handle.init(5.0);
        assert!(!handle.base.timed && !handle.base.timed_ep);
        let input = HandleInput {
            position: 6.0,
            pipe: 5.0,
            supply: 8.0,
            dt: 0.01,
            train_pipe: 5.0,
        };
        assert_eq!(handle.step(&input), 0.0);
        for position in HandlePosition::ALL {
            assert_eq!(handle.position(position), 0.0);
        }
    }

    #[test]
    fn sounds_are_indices() {
        let mut base = HandleBase::default();
        base.set_sound(HandleSound::Timed, 0.045);
        assert_eq!(base.sounds, [0.0, 0.0, 0.0, 0.0, 0.045]);
    }
}
