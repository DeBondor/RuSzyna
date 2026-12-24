// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/train.cpp (get_state), vehicle/Train.h (state_t), vehicle/cab/update.cpp (btHaslerBrakes, btHaslerCurrent)
//! What the lamps and the needles of a real desk show, for `rsz-input` to send.

use rsz_input::{DeskState, DeskTime, Lamps};
use rsz_physics::Fleet;
use rsz_physics::types::Side;
use rsz_vehicle_def::cab::{Control, Lamp};

use crate::cab::Cab;

/// The pressure of the cylinders \[bar\] the speed recorder notes as braking.
const RECORDED: f64 = 0.4;

impl Cab {
    /// The state of the vehicle for a desk. The time is that of the world, and so is whether it is paused. The default without the
    /// vehicle.
    pub fn desk_state(&self, fleet: &Fleet, time: DeskTime, paused: bool) -> DeskState {
        let find = |id| {
            fleet
                .vehicle(id)
                .map(|vehicle| (vehicle.definition(), &vehicle.state))
        };
        let units = self.units;
        let (Some((_, occupied)), Some((definition, controlled)), Some((_, collecting))) = (
            find(units.occupied),
            find(units.controlled),
            find(units.pantographs),
        ) else {
            return DeskState {
                paused,
                time,
                ..DeskState::default()
            };
        };
        let lit = |lamp| self.panel.is_lit(lamp);
        let [whole, first, second, third] = self.meters.currents.map(f64::from);
        // the sides as somebody sees them who sits there
        let [left, right] = if occupied.cab.occupied < 0 {
            [Side::Right, Side::Left]
        } else {
            [Side::Left, Side::Right]
        }
        .map(|side| &occupied.doors.sides[side]);
        let low_voltage = self
            .panel
            .gauge(Control::LowVoltage)
            .map_or(0.0, |gauge| gauge.value().into());
        DeskState {
            paused,
            velocity: self.tachometer.speed.into(),
            reservoir_pressure: occupied.air.supply.main_reservoir_pressure,
            pipe_pressure: occupied.air.brake_pipe.pressure,
            brake_pressure: occupied.air.brakes.cylinder_pressure,
            pantograph_pressure: collecting.electrics.pantograph_air.pressure,
            hv_voltage: self.meters.high_voltage.into(),
            hv_current: [
                if definition.is_multiple_unit() {
                    whole
                } else {
                    first
                },
                second,
                third,
            ],
            lv_voltage: low_voltage,
            distance: occupied.body.distance,
            cab: match self.place {
                rsz_vehicle_def::cab::CabPlace::Front => 1,
                rsz_vehicle_def::cab::CabPlace::Middle => 0,
                rsz_vehicle_def::cab::CabPlace::Rear => 2,
            },
            radio_channel: u8::try_from(self.radio_channel).unwrap_or(0),
            time,
            lamps: Lamps {
                epbrake_enabled: lit(Lamp::VoltBrake),
                ventilator_overload: lit(Lamp::VentOvld),
                motor_overload_threshold: lit(Lamp::HighCurrent),
                // the original never lights it
                emergency_brake: false,
                lock_pipe: occupied.air.brakes.pipe_lock.locked,
                direction_forward: occupied.controllers.direction > 0,
                direction_backward: occupied.controllers.direction < 0,
                coupled_hv_voltage_relays: lit(Lamp::HVoltageB),
                door_left_allowed: left.open_permit,
                door_left_opened: left.open,
                door_right_allowed: right.open_permit,
                door_right_opened: right.open,
                door_step_allowed: occupied.doors.step_enabled,
                battery: occupied.electrics.low_voltage.power_24v,
                radio_message: lit(Lamp::RadioMessage),
                train_heating: lit(Lamp::TrainHeating),
                motor_resistors: lit(Lamp::Resistors),
                wheelslip: lit(Lamp::Slippery),
                alerter: lit(Lamp::SecurityAware),
                shp: lit(Lamp::SecurityCabSignal),
                motor_connectors: lit(Lamp::Contactors),
                converter_overload: lit(Lamp::ConvOvld),
                ground_relay: lit(Lamp::DiffRelay),
                motor_overload: lit(Lamp::MotorOvld),
                line_breaker: lit(Lamp::MainBreaker),
                compressor_overload: lit(Lamp::CompOvld),
                recorder_braking: occupied.air.brakes.cylinder_pressure > RECORDED,
                recorder_power: controlled.traction.motor_current != 0.0,
                radio_stop: lit(Lamp::RadioStop),
                spring_brake_active: lit(Lamp::SpringBrakeActive),
                alerter_sound: occupied.security.protection.security.is_beeping(),
            },
            converter_off: lit(Lamp::ConverterOff),
            is_multiple_unit: definition.is_multiple_unit(),
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_input::Command as C;

    use super::*;
    use crate::bench::Bench;

    #[test]
    fn a_desk_shows_what_the_cab_does() {
        let mut bench = Bench::new().powered();
        bench.click(C::ReverserIncrease);
        bench.hold(C::LineBreakerClose, 1.0);
        bench.run(0.5);
        let time = DeskTime {
            hour: 7,
            ..DeskTime::default()
        };
        let state = bench.cab.desk_state(&bench.rig.fleet, time, false);
        assert_eq!((state.cab, state.radio_channel, state.time.hour), (1, 1, 7));
        assert!(state.hv_voltage > 3000.0 && state.lv_voltage > 50.0, "{state:?}");
        let lamps = state.lamps;
        assert!(lamps.battery && lamps.direction_forward && !lamps.direction_backward);
        assert_eq!(lamps.line_breaker, bench.cab.panel().is_lit(Lamp::MainBreaker));
        assert_eq!(lamps.recorder_braking, state.brake_pressure > 0.4);
        bench.rig.fleet.remove(bench.vehicles[0]);
        let gone = bench.cab.desk_state(&bench.rig.fleet, time, true);
        assert_eq!(
            gone,
            DeskState {
                paused: true,
                time,
                ..DeskState::default()
            }
        );
    }
}
