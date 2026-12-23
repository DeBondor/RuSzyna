// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/lightsprogrammer.h, vehicle/compartmentlightsswitch.h, vehicle/dynamic/lights.cpp
//! The lights of a train: what its selector lights at each end of each vehicle, the lamps of the end of a train, the dimming,
//! and the signals they make.

use rsz_core::{ByEnd, End};
use rsz_physics::types::{CabActions, LampSet};
use rsz_physics::{VehicleDefinition, VehicleState};
use serde::{Deserialize, Serialize};

/// The position of the selector for lights set one by one; it keeps the coupled ends lit too.
pub const CUSTOM_POSITION: i32 = 18;

/// The three headlights of the head of a train.
pub const HEAD_OF_TRAIN: LampSet = LampSet::HEADLIGHT_LEFT
    .with(LampSet::HEADLIGHT_RIGHT)
    .with(LampSet::HEADLIGHT_UPPER);
/// The two red lamps of the end of a train.
pub const RED_LAMPS: LampSet = LampSet::RED_LEFT.with(LampSet::RED_RIGHT);
/// Whatever the vehicle has for the end of a train: the red lamps or the boards.
pub const END_OF_TRAIN: LampSet = RED_LAMPS.with(LampSet::END_BOARDS);

const AUXILIARY: LampSet = LampSet::AUXILIARY_LEFT.with(LampSet::AUXILIARY_RIGHT);

/// The dimming of the headlights, which the driver sets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LightSwitches {
    /// The headlights of an end are off (`HeadlightsAoff`, `HeadlightsBoff`).
    pub off: ByEnd<bool>,
    /// They are dimmed.
    pub dimmed: bool,
    /// The high beam is on.
    pub high_beam: bool,
}

/// Whether the circuits of the lights have power.
pub fn are_powered(state: &VehicleState) -> bool {
    let low = &state.electrics.low_voltage;
    low.power_24v || low.power_110v
}

/// The end the cab a vehicle is driven from is at.
fn cab_end(cab: i32) -> Option<End> {
    match cab {
        0 => None,
        cab if cab > 0 => Some(End::Front),
        _ => Some(End::Rear),
    }
}

impl LightSwitches {
    /// Takes the position of the dimmer over (`SetLightDimmings`), in a vehicle a person drives.
    pub fn follow_dimmer(&mut self, definition: &VehicleDefinition, state: &VehicleState) {
        let positions = &definition.fiz.lights.dimmer;
        let position = usize::try_from(state.electrics.lights.dimmer).ok();
        let position = position
            .and_then(|position| positions.get(position))
            .cloned()
            .unwrap_or_default();
        if let Some(end) = cab_end(state.cab.active) {
            self.off[end] = position.off;
        }
        self.dimmed = position.dimmed;
        self.high_beam = position.high_beam;
    }

    /// How bright the headlights are (`HeadlightsMultiplier`).
    pub fn brightness(&self, definition: &VehicleDefinition) -> f64 {
        let lamps = &definition.fiz.lights.headlights;
        match (self.dimmed, self.high_beam) {
            (true, false) => lamps.dimmed,
            (false, false) => lamps.normal,
            (true, true) => lamps.high_beam_dimmed,
            (false, true) => lamps.high_beam,
        }
    }
}

/// The colour of the headlights, each part from 0 to 1.
pub fn colour(definition: &VehicleDefinition) -> [f32; 3] {
    let lamps = &definition.fiz.lights.headlights;
    [lamps.red, lamps.green, lamps.blue].map(|part| part as f32 / 255.0)
}

/// The lamps of a number of the definition or of a command.
pub fn lamps_of(number: i32) -> LampSet {
    LampSet((number & 0x7ff) as u16)
}

/// The lights the selector of a cab asks for in front of the cab at the front of the vehicle and behind it: those of its
/// position, or the red lamps if the cab is inactive and the definition wants that. `custom` are those of
/// [`CUSTOM_POSITION`].
pub fn selected(
    definition: &VehicleDefinition,
    state: &VehicleState,
    custom: ByEnd<LampSet>,
) -> ByEnd<LampSet> {
    if state.cab.active == 0 && state.cab.inactive_actions.has(CabActions::RED_LAMPS) {
        return ByEnd([RED_LAMPS; 2]);
    }
    let position = state.electrics.lights.position;
    if position == CUSTOM_POSITION {
        return custom;
    }
    let preset = usize::try_from(position - 1)
        .ok()
        .and_then(|row| definition.fiz.lights.presets.get(row));
    preset.map_or(ByEnd::default(), |preset| {
        ByEnd([lamps_of(preset.front), lamps_of(preset.rear)])
    })
}

/// The lights of a vehicle towards the head of its train and towards the tail.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrainLights {
    /// At the end towards the head.
    pub head: LampSet,
    /// At the end towards the tail.
    pub tail: LampSet,
}

/// The lights the selector of a cab gives a vehicle of the train (`vehicle_lights`). `along` tells that the front of the
/// vehicle is towards the head of the train, `coupled` which of its ends have another vehicle there: those stay dark.
pub fn of_vehicle(
    selected: ByEnd<LampSet>,
    cab_faces_head: bool,
    along: bool,
    coupled: ByEnd<bool>,
) -> TrainLights {
    let (ahead, behind) = if cab_faces_head {
        (End::Front, End::Rear)
    } else {
        (End::Rear, End::Front)
    };
    // the head lights go to the end towards the head of the train whichever way the cab faces, so the coupling which keeps them
    // dark is the one at that same end
    let (head_end, tail_end) = if along {
        (End::Front, End::Rear)
    } else {
        (End::Rear, End::Front)
    };
    let unless = |coupled: bool, lamps: LampSet| if coupled { LampSet::NONE } else { lamps };
    TrainLights {
        head: unless(coupled[head_end], selected[ahead]),
        tail: unless(coupled[tail_end], selected[behind]),
    }
}

/// What a vehicle at the end of a train shows there when it is left to it, [`END_OF_TRAIN`]: the red lamps, or the boards when
/// it has none or is a cold locomotive (`RaLightsSet`).
pub fn end_of_train(definition: &VehicleDefinition, state: &VehicleState, lamps: LampSet) -> LampSet {
    let is_cold = definition.power() > 1.0 && state.controllers.direction == 0;
    if !is_cold && lamps.any(RED_LAMPS) {
        RED_LAMPS
    } else {
        LampSet::END_BOARDS
    }
}

/// Whether an end shows the head of a train, Pc1, or on a vehicle with no headlights the boards, Pc4.
pub fn shows_head(has: LampSet, lit: LampSet) -> bool {
    let common = |of: LampSet| LampSet(has.0 & of.0);
    let pattern = common(HEAD_OF_TRAIN);
    let instead = common(AUXILIARY.with(LampSet::HEADLIGHT_UPPER));
    (!pattern.is_none() && lit == pattern)
        || (has.any(AUXILIARY) && lit == instead)
        || (pattern.is_none() && instead.is_none() && lit == LampSet::END_BOARDS)
}

/// Whether an end shows the head of a train on the wrong track, Pc2.
pub fn shows_head_on_wrong_track(has: LampSet, lit: LampSet) -> bool {
    let common = |of: LampSet| LampSet(has.0 & of.0);
    let with = |right: LampSet| common(LampSet::RED_LEFT.with(right).with(LampSet::HEADLIGHT_UPPER));
    lit == with(LampSet::HEADLIGHT_RIGHT) || (has.any(AUXILIARY) && lit == with(LampSet::AUXILIARY_RIGHT))
}

/// Whether an end shows the end of a train, Pc5.
pub fn shows_tail(has: LampSet, lit: LampSet) -> bool {
    [RED_LAMPS, LampSet::END_BOARDS]
        .iter()
        .any(|of| has.any(*of) && lit == LampSet(has.0 & of.0))
}

/// Whether a command for one of the two requests of the compartment lights, on or off, takes the other one back too. A switch
/// with two positions holds one of them, buttons take back their own when let go; a cab with neither acts as with the switch,
/// or nothing would ever take the request to put them off back.
pub fn withdraws_other_request(has_switch: bool, switch_stays: bool, has_other_button: bool) -> bool {
    if has_switch {
        switch_stays
    } else {
        !has_other_button
    }
}

#[cfg(test)]
mod tests {
    use rsz_physics::rig::Rig;
    use rsz_vehicle_def::fiz::{DimmerPosition, LightsPreset};

    use super::*;

    const CAB: ByEnd<LampSet> = ByEnd([HEAD_OF_TRAIN, RED_LAMPS]);

    fn at(lights: TrainLights, along: bool, end: End) -> LampSet {
        if (end == End::Front) == along {
            lights.head
        } else {
            lights.tail
        }
    }

    /// Of a cab, 1 at the front or -1 at the rear, in a vehicle which stands so in the train.
    fn lights_for(cab: i32, along: bool, coupled: ByEnd<bool>) -> TrainLights {
        let faces_head = cab * if along { 1 } else { -1 } >= 0;
        of_vehicle(CAB, faces_head, along, coupled)
    }

    #[test]
    fn a_lone_vehicle_has_the_lights_of_the_cab_ahead_of_it() {
        for along in [false, true] {
            for (cab, ahead) in [(1, End::Front), (-1, End::Rear)] {
                let lights = lights_for(cab, along, ByEnd([false; 2]));
                assert_eq!(at(lights, along, ahead), HEAD_OF_TRAIN);
                assert_eq!(at(lights, along, ahead.other()), RED_LAMPS);
            }
        }
    }

    #[test]
    fn the_end_with_the_train_goes_dark_and_not_the_other_one() {
        for along in [false, true] {
            for (cab, ahead) in [(1, End::Front), (-1, End::Rear)] {
                for train in End::BOTH {
                    let mut coupled = ByEnd([false; 2]);
                    coupled[train] = true;
                    let lights = lights_for(cab, along, coupled);
                    assert_eq!(at(lights, along, train), LampSet::NONE);
                    let free = if train.other() == ahead {
                        HEAD_OF_TRAIN
                    } else {
                        RED_LAMPS
                    };
                    assert_eq!(at(lights, along, train.other()), free);
                }
                let dark = lights_for(cab, along, ByEnd([true; 2]));
                assert_eq!(
                    dark,
                    TrainLights {
                        head: LampSet::NONE,
                        tail: LampSet::NONE
                    }
                );
            }
        }
    }

    #[test]
    fn the_signals_go_by_the_lamps_a_vehicle_has() {
        let all = HEAD_OF_TRAIN.with(RED_LAMPS);
        assert!(shows_head(all, HEAD_OF_TRAIN));
        assert!(!shows_head(all, LampSet::HEADLIGHT_UPPER));
        // one without the upper lamp shows what it has
        let two = LampSet::HEADLIGHT_LEFT.with(LampSet::HEADLIGHT_RIGHT);
        assert!(shows_head(two, two));
        assert!(shows_head(LampSet::END_BOARDS, LampSet::END_BOARDS));
        let auxiliary = AUXILIARY.with(HEAD_OF_TRAIN);
        assert!(shows_head(auxiliary, AUXILIARY.with(LampSet::HEADLIGHT_UPPER)));
        let wrong = LampSet::RED_LEFT
            .with(LampSet::HEADLIGHT_RIGHT)
            .with(LampSet::HEADLIGHT_UPPER);
        assert!(shows_head_on_wrong_track(all, wrong) && !shows_head_on_wrong_track(all, HEAD_OF_TRAIN));
        assert!(shows_tail(all, RED_LAMPS) && !shows_tail(all, LampSet::RED_LEFT));
        let boards = all.with(LampSet::END_BOARDS);
        assert!(shows_tail(boards, LampSet::END_BOARDS) && !shows_tail(LampSet::NONE, LampSet::NONE));
    }

    #[test]
    fn the_selector_gives_the_lights_of_its_position() {
        let mut rig = Rig::new();
        let id = rig.add_with("engine", |fiz| {
            fiz.lights.presets = vec![
                LightsPreset::default(),
                LightsPreset {
                    front: 21,
                    rear: 34,
                    cab_light: None,
                },
            ];
            fiz.lights.dimmer = vec![
                DimmerPosition {
                    off: true,
                    ..Default::default()
                },
                DimmerPosition {
                    high_beam: true,
                    ..Default::default()
                },
            ];
        });
        let vehicle = rig.vehicle_mut(id);
        let definition = vehicle.definition().clone();
        vehicle.state.electrics.lights.position = 2;
        let custom = ByEnd([LampSet::AUXILIARY_LEFT, LampSet::NONE]);
        assert_eq!(selected(&definition, &vehicle.state, custom), CAB);
        vehicle.state.electrics.lights.position = CUSTOM_POSITION;
        assert_eq!(selected(&definition, &vehicle.state, custom), custom);
        vehicle.state.electrics.lights.position = 9;
        assert_eq!(
            selected(&definition, &vehicle.state, custom),
            ByEnd([LampSet::NONE; 2])
        );
        vehicle.state.cab.inactive_actions = CabActions::RED_LAMPS;
        assert_eq!(
            selected(&definition, &vehicle.state, custom),
            ByEnd([RED_LAMPS; 2])
        );

        // the dimmer puts out the lights at the cab driven from only
        let mut switches = LightSwitches::default();
        vehicle.state.cab.active = -1;
        switches.follow_dimmer(&definition, &vehicle.state);
        assert_eq!(switches.off, ByEnd([false, true]));
        vehicle.state.electrics.lights.dimmer = 1;
        switches.follow_dimmer(&definition, &vehicle.state);
        assert!(!switches.off[End::Rear] && switches.high_beam);
        assert_eq!(switches.brightness(&definition), f64::from(2.8_f32));
    }

    #[test]
    fn a_wagon_shows_red_lamps_if_it_has_them_and_a_cold_engine_the_boards() {
        let mut rig = Rig::new();
        let id = rig.wagon("wagon");
        let vehicle = rig.vehicle_mut(id);
        let definition = vehicle.definition().clone();
        assert_eq!(end_of_train(&definition, &vehicle.state, END_OF_TRAIN), RED_LAMPS);
        assert_eq!(
            end_of_train(&definition, &vehicle.state, LampSet::END_BOARDS),
            LampSet::END_BOARDS
        );
        let engine = rig.add_with("engine", |fiz| fiz.body.power = 2000.0);
        let vehicle = rig.vehicle_mut(engine);
        let definition = vehicle.definition().clone();
        vehicle.state.controllers.direction = 0;
        assert_eq!(
            end_of_train(&definition, &vehicle.state, END_OF_TRAIN),
            LampSet::END_BOARDS
        );
        vehicle.state.controllers.direction = 1;
        assert_eq!(end_of_train(&definition, &vehicle.state, END_OF_TRAIN), RED_LAMPS);
    }

    #[test]
    fn which_command_takes_the_other_request_back() {
        for (switch, stays, button, expected) in [
            (true, true, false, true),
            (true, true, true, true),
            (true, false, false, false),
            (true, false, true, false),
            (false, false, true, false),
            (false, true, true, false),
            (false, false, false, true),
            (false, true, false, true),
        ] {
            assert_eq!(withdraws_other_request(switch, stays, button), expected);
        }
    }
}
