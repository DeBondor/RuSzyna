// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/handover.cpp, vehicle/ai/situation.cpp (sync_lights_selector, sync_lights_dimmer)
//! What changes about a vehicle as the computer gives it to a person. The computer works some controls straight, past those of
//! the cab, and only the computer would ever let them go; a person gets them as the controls of the cab stand.

use rsz_core::{End, VehicleId};
use rsz_physics::types::{Horns, LampSet, Scope};
use rsz_physics::{VehicleCommand as C, VehicleDefinition, VehicleState};
use rsz_vehicle::lights::{HEAD_OF_TRAIN, lamps_of};

use crate::driver::Driver;
use crate::scene::Scene;

/// So many positions the table of a selector has at most.
const MOST_POSITIONS: i32 = 17;

/// Lets go what the computer holds and a person holds only while pressing it: the horn, the sand, the signal of departure and
/// the releaser of the brake (`release_ai_controls`). `occupied` is the vehicle of the driver, `controlling` the one whose
/// engine he controls.
pub(crate) fn release_controls(scene: &mut Scene<'_, '_>, occupied: VehicleId, controlling: VehicleId) {
    let commands = |own: &VehicleState, motors: &VehicleState, passive: bool| {
        let sand = &motors.body.sand;
        let mut commands = vec![(occupied, C::SetWarningSignal { horns: Horns::NONE })];
        if sand.dosing && !(sand.manual || sand.automatic) {
            // neither the button nor the vehicle itself strews it
            commands.push((
                controlling,
                C::Sandbox {
                    on: false,
                    scope: Scope::Consist,
                },
            ));
        }
        if own.cab.departure_signal {
            commands.push((
                occupied,
                C::SignalDeparture {
                    on: false,
                    scope: Scope::Consist,
                },
            ));
        }
        if own.air.brakes.distributor.base().releaser() {
            commands.push((occupied, C::BrakeReleaser { on: false }));
        }
        if passive {
            // whoever takes over holds it himself
            commands.push((occupied, C::SecurityAcknowledgeRelease));
        }
        commands
    };
    let Some((own, motors)) = scene.body(occupied).zip(scene.body(controlling)) else {
        return;
    };
    let passive = own.definition.fiz.control.security.passive;
    for (vehicle, command) in commands(own.state, motors.state, passive) {
        scene.command(vehicle, command);
    }
}

/// The position of the selector of the lights for a person: the one it has if that gives the lamps the computer has lit, else
/// the first which does, else the one it has. `end` is whose lamps of the positions count, `has` the lamps there are at the
/// head.
pub fn light_selector_position(
    definition: &VehicleDefinition,
    state: &VehicleState,
    end: End,
    lit: LampSet,
    has: LampSet,
) -> i32 {
    let presets = &definition.fiz.lights.presets;
    let count = definition.fiz.lights.preset_positions.min(MOST_POSITIONS);
    let gives = |position: i32| {
        if !(1..=count).contains(&position) {
            return false;
        }
        // a position with no row in the definition lights nothing
        let lamps = presets.get(position as usize - 1).map_or(0, |preset| {
            if end == End::Front {
                preset.front
            } else {
                preset.rear
            }
        });
        LampSet(lamps_of(lamps).0 & has.0) == lit
    };
    let now = state.electrics.lights.position;
    if gives(now) {
        return now;
    }
    (1..=count).find(|position| gives(*position)).unwrap_or(now)
}

/// The position of the dimmer for a person: the one it has, unless that is off and would hide lamps which are lit. Then the
/// usual one, or the first plain one, or any which isn't off.
pub fn dimmer_position(definition: &VehicleDefinition, state: &VehicleState, headlights: bool) -> i32 {
    let lights = &definition.fiz.lights;
    let now = state.electrics.lights.dimmer;
    let at = |position: i32| {
        usize::try_from(position)
            .ok()
            .and_then(|position| lights.dimmer.get(position))
    };
    let is_off = |position: i32| at(position).is_none_or(|position| position.off);
    if !definition.fiz.control.switches.modern_dimmer || !headlights || !is_off(now) {
        return now;
    }
    if !is_off(lights.default_dimmer) {
        return lights.default_dimmer;
    }
    let plain = lights
        .dimmer
        .iter()
        .position(|at| !(at.off || at.dimmed || at.high_beam));
    let found = plain.or_else(|| lights.dimmer.iter().position(|at| !at.off));
    found.map_or(now, |position| position as i32)
}

impl Driver {
    /// Turns the selector to the lights the computer has lit, lest the next look at it should take them back
    /// (`sync_lights_selector`).
    pub(crate) fn sync_lights_selector(&mut self, scene: &mut Scene<'_, '_>) {
        let head = self.train.ends[End::Front];
        let Some((own, seat)) = scene.body(self.vehicle).zip(scene.vehicle(self.vehicle)) else {
            return;
        };
        let Some((first, first_body)) = scene.vehicle(head).zip(scene.body(head)) else {
            return;
        };
        if own.definition.fiz.lights.preset_positions <= 0 {
            return;
        }
        // the same choice of the positions, and of the end, as the selector itself makes
        let way = if seat.state.along {
            own.state.cab.occupied
        } else {
            -own.state.cab.occupied
        };
        let table = if way >= 0 { End::Front } else { End::Rear };
        let end = first.rearward().other();
        let (lit, has) = (
            first_body.state.electrics.lights.lit[end],
            first.stock.look.lamps(end),
        );
        let position = light_selector_position(own.definition, own.state, table, lit, has);
        if position != own.state.electrics.lights.position {
            scene.command(self.vehicle, C::SetLightsPos { position });
        }
    }

    /// Turns the dimmer out of the position which would hide the lamps the computer has lit (`sync_lights_dimmer`).
    pub(crate) fn sync_lights_dimmer(&mut self, scene: &mut Scene<'_, '_>) {
        let head = self.train.ends[End::Front];
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        if own.definition.fiz.lights.dimmer.is_empty() {
            return;
        }
        let lit = scene
            .vehicle(head)
            .zip(scene.body(head))
            .is_some_and(|(vehicle, body)| {
                body.state.electrics.lights.lit[vehicle.rearward().other()].any(HEAD_OF_TRAIN)
            });
        let position = dimmer_position(own.definition, own.state, lit);
        if position != own.state.electrics.lights.dimmer {
            scene.command(self.vehicle, C::SetDimmerPosition { position });
        }
        scene.around.vehicles.follow_dimmer(self.vehicle);
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_handover.cpp`.
    use rsz_physics::rig::Rig;
    use rsz_vehicle::lights::RED_LAMPS;
    use rsz_vehicle_def::fiz::{DimmerPosition, LightsPreset};

    use super::*;

    const ALL: LampSet = HEAD_OF_TRAIN.with(RED_LAMPS);

    /// A cab with a selector: off, and Pc1; and with five positions of its dimmer, the third one off.
    fn cab() -> (Rig, VehicleId) {
        let mut rig = Rig::new();
        let dimmer = |high_beam, dimmed, off| DimmerPosition {
            high_beam,
            dimmed,
            off,
        };
        let cab = rig.add_with("cab", |fiz| {
            let preset = |front: LampSet| LightsPreset {
                front: i32::from(front.0),
                rear: 0,
                cab_light: None,
            };
            fiz.lights.presets = vec![preset(LampSet::NONE), preset(HEAD_OF_TRAIN)];
            fiz.lights.preset_positions = 2;
            fiz.lights.dimmer = vec![
                dimmer(true, true, false),
                dimmer(false, true, false),
                dimmer(false, false, true),
                dimmer(false, false, false),
                dimmer(true, false, false),
            ];
            fiz.lights.default_dimmer = 3;
            fiz.control.switches.modern_dimmer = true;
        });
        rig.vehicle_mut(cab).state.electrics.lights.position = 1;
        (rig, cab)
    }

    fn selector(rig: &Rig, id: VehicleId, end: End, lit: LampSet, has: LampSet) -> i32 {
        let vehicle = rig.fleet.vehicle(id).expect("there");
        light_selector_position(vehicle.definition(), &vehicle.state, end, lit, has)
    }

    #[test]
    fn the_selector_goes_to_the_position_with_the_lamps_lit() {
        let (rig, cab) = cab();
        assert_eq!(selector(&rig, cab, End::Front, HEAD_OF_TRAIN, ALL), 2);
        assert_eq!(selector(&rig, cab, End::Front, LampSet::NONE, ALL), 1);
        // a vehicle without the upper lamp
        let has = ALL.without(LampSet::HEADLIGHT_UPPER);
        assert_eq!(
            selector(
                &rig,
                cab,
                End::Front,
                HEAD_OF_TRAIN.without(LampSet::HEADLIGHT_UPPER),
                has
            ),
            2
        );
        // none gives them: it stays
        assert_eq!(selector(&rig, cab, End::Front, LampSet::HEADLIGHT_LEFT, ALL), 1);
        assert_eq!(selector(&rig, cab, End::Rear, HEAD_OF_TRAIN, ALL), 1);
    }

    #[test]
    fn a_selector_which_gives_the_lamps_already_stays() {
        let (mut rig, cab) = cab();
        rig.vehicle_mut(cab).state.electrics.lights.position = 2;
        assert_eq!(selector(&rig, cab, End::Front, HEAD_OF_TRAIN, ALL), 2);
        // one past its table is no position at all
        rig.vehicle_mut(cab).state.electrics.lights.position = 100;
        assert_eq!(selector(&rig, cab, End::Front, HEAD_OF_TRAIN, ALL), 2);
        for wrong in [i32::MIN, -1, 0, 100, i32::MAX] {
            rig.vehicle_mut(cab).state.electrics.lights.position = wrong;
            assert_eq!(selector(&rig, cab, End::Front, HEAD_OF_TRAIN, ALL), 2);
            assert_eq!(
                selector(&rig, cab, End::Front, LampSet::HEADLIGHT_LEFT, ALL),
                wrong
            );
        }
    }

    #[test]
    fn only_the_positions_the_selector_has_are_chosen() {
        // a list with more rows than positions, one with less, and rows without a selector
        for (count, lit, expected) in [
            (1, HEAD_OF_TRAIN, 9),
            (2, HEAD_OF_TRAIN, 2),
            (3, HEAD_OF_TRAIN, 2),
            (0, LampSet::NONE, 9),
        ] {
            let (rig, id) = cab();
            let vehicle = rig.fleet.vehicle(id).expect("there");
            let (mut definition, mut state) = ((**vehicle.definition()).clone(), vehicle.state.clone());
            definition.fiz.lights.preset_positions = count;
            state.electrics.lights.position = 9;
            let found = light_selector_position(&definition, &state, End::Front, lit, ALL);
            assert_eq!(found, expected, "{count} positions");
        }
    }

    fn dimmer(fiz_default: i32, modern: bool, at: i32, lit: bool) -> i32 {
        let (rig, id) = cab();
        let vehicle = rig.fleet.vehicle(id).expect("there");
        let (mut definition, mut state) = ((**vehicle.definition()).clone(), vehicle.state.clone());
        definition.fiz.lights.default_dimmer = fiz_default;
        definition.fiz.control.switches.modern_dimmer = modern;
        state.electrics.lights.dimmer = at;
        dimmer_position(&definition, &state, lit)
    }

    #[test]
    fn the_dimmer_leaves_its_off_position_when_lamps_are_lit() {
        assert_eq!(dimmer(3, true, 2, true), 3);
        // with the usual one off as well, to the first plain one
        assert_eq!(dimmer(2, true, 2, true), 3);
        assert_eq!(dimmer(3, true, 2, false), 2);
        for at in [0, 1, 3, 4] {
            assert_eq!(dimmer(3, true, at, true), at);
        }
        // an old one stays wherever it is
        assert_eq!(dimmer(3, false, 2, true), 2);
    }
}
