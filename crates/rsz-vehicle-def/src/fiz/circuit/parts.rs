// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/st43/compoundgenerator.h, physics/components/st43/fieldregulator.h, physics/components/st43/fieldweakeningrelays.h, physics/components/sp32/fieldregulator.h, physics/components/sp32/fieldvoltagerelays.h, physics/components/sp32/rectifiedalternator.h, physics/components/sm41/exciterregulation.h, physics/components/sm41/fieldshuntsequence.h, physics/components/groupedmotors/seriesmotorgroups.h, physics/components/groupedmotors/groupedcircuit.h, physics/components/seriesmotor.h
//! The parts a main circuit is put together of.

use super::super::types::Curve;
use crate::macros::data;

data! {
    /// `MainGenerator:`: the main generator by its windings.
    pub struct CompoundGenerator {
        /// The revolutions the magnetisation is given at [1/min].
        pub rated_speed: f64 = 1080.0,
        /// The revolutions of the generator to those of the engine.
        pub gear_ratio: f64 = 1.0,
        /// The efficiency of the gear between them.
        pub gear_efficiency: f64 = 1.0,
        /// The electromotive force left with no excitation [V].
        pub emf_residual: f64,
        /// The electromotive force of saturation: `residual + saturation * tanh(F / knee) + slope * F` [V].
        pub emf_saturation: f64,
        /// The excitation of its knee [A].
        pub emf_knee: f64 = 1.0,
        /// Its slope past the knee [V/A].
        pub emf_slope: f64,
        /// The excitation an ampere of the shunt winding gives.
        pub shunt_turns: f64,
        /// The excitation an ampere of the armature takes away.
        pub series_turns: f64,
        /// The resistance of the circuit of the armature at `armature_temperature` [ohm].
        pub armature_resistance: f64,
        /// The temperature that resistance is given at [deg C].
        pub armature_temperature: f64 = 75.0,
        /// The drop on the brushes [V].
        pub brush_drop: f64 = 2.0,
        /// The resistance of the separate winding at 20 deg C [ohm].
        pub field_resistance: f64,
        /// The temperature this winding runs at [deg C].
        pub field_temperature: f64 = 20.0,
        /// The time of this winding [s].
        pub field_time: f64,
        /// The resistor across this winding [ohm]; 0, none.
        pub damping_resistance: f64,
        /// The resistance in the circuit of this winding besides the rheostat [ohm].
        pub fixed_resistance: f64,
        /// More of it on the first position only [ohm].
        pub start_resistance1: f64,
        /// More of it on the first two positions [ohm].
        pub start_resistance2: f64,
        /// More of it with a group of motors disconnected [ohm].
        pub group_out_resistance: f64,
        /// The voltage which feeds this winding [V].
        pub field_voltage: f64 = 170.0,
        /// The revolutions from which the auxiliary generator holds that voltage [1/min].
        pub field_voltage_speed: f64,
        /// The resistance of the circuit of the shunt winding [ohm]; 0, there is none.
        pub shunt_resistance: f64,
        /// The time of the shunt winding [s].
        pub shunt_time: f64,
        /// The losses which don't change, at the rated revolutions [W].
        pub constant_loss: f64,
        /// The rise of the temperature of the armature at the rated current [K].
        pub temperature_rise: f64 = 55.0,
        /// The continuous current [A].
        pub rated_current: f64 = 1.0,
        /// The time of the heating [s].
        pub thermal_time: f64 = 2400.0,
        /// `GeneratorMagnetisation:`, the electromotive force [V] by the excitation [A], measured; it goes before the four
        /// `emf_` figures.
        pub magnetisation: Curve,
        /// The excitation the armature takes away by the square of its current [A for (1 kA)^2].
        pub armature_reaction_square: f64,
        /// The windings of the field are as warm as the armature.
        pub windings_follow_armature: bool,
        /// The resistance of the shunt winding itself at 20 deg C [ohm].
        pub shunt_winding_resistance: f64,
        /// More in its circuit with the excitation off [ohm].
        pub shunt_open_resistance: f64,
        /// The resistance of the series winding at 20 deg C [ohm].
        pub series_winding_resistance: f64,
        /// `GeneratorIronLoss:`, the losses of the iron and the bearings [W] by the electromotive force [V].
        pub iron_loss: Curve,
        /// The resistance of the winding of the armature alone at 20 deg C, which heats it [ohm]; 0, `armature_resistance`.
        pub heat_resistance: f64,
    }

    /// `FieldRegulator:` with `FieldRheostat:`: the regulator which holds the load of the engine.
    pub struct FieldRegulator {
        /// The resistance at each contact [ohm], from that of the most excitation on. For a rectified alternator, which has
        /// no figures of it, empty.
        pub steps: Vec<f64>,
        /// The number of contacts of the regulator of a rectified alternator.
        pub plates: i32,
        /// The time of the whole range [s].
        pub travel_time: f64 = 6.0,
        /// The fill of the rack off its schedule at which the servomotor runs at full speed.
        pub rack_band: f64 = 0.2,
        /// The fill off the schedule it doesn't move for.
        pub rack_dead_band: f64 = 0.008,
        /// How much faster the wheel slip relay drives it.
        pub slip_speed: f64 = 1.6,
        /// The position of the controller from which it holds the load.
        pub first_position: i32 = 1,
        /// The share of the revolutions missing at which it runs at full speed [rectified alternator]; 0, it doesn't see them.
        pub speed_band: f64,
        /// The current it doesn't let the alternator go over [A] [rectified alternator]; 0, none.
        pub current_limit: f64,
        /// The boost protection drives it to the least excitation [rectified alternator].
        pub boost_protection: bool = true,
    }

    /// `FieldWeakening:` by the contacts of the rheostat.
    pub struct RheostatWeakening {
        /// The contact at which each stage comes in.
        pub stage_plates: [i32; 4],
        /// The contact up to which any stage is allowed; 0, none.
        pub block_plate: i32,
        /// The current of the generator which takes a stage out [A]; 0, none does.
        pub drop_current: f64,
        /// The time before each next stage goes out [s].
        pub drop_delay: f64 = 2.0,
        /// The current under which the stage may come in again [A]; 0, a share of `drop_current`.
        pub return_current: f64,
    }

    /// `FieldWeakening:` by the voltage of the generator.
    pub struct VoltageWeakening {
        /// The voltage a stage comes in at [V]; 0, there are no such relays.
        pub on_voltage: f64,
        /// The voltage a stage goes out under [V].
        pub off_voltage: f64,
        /// The time between two changes [s].
        pub stage_delay: f64 = 10.0,
        /// How long the voltage has to stay low for a stage to go out [s].
        pub off_delay: f64,
    }

    /// `RheostaticBrake:`: the motors brake into resistors, a resistor for each group, their fields in series fed by the
    /// alternator (MaSzyna #1038).
    pub struct RheostaticBrake {
        /// The resistor of a group of motors [ohm]; 0, there is no such brake.
        pub resistance: f64,
        /// The current of the fields at the last position of the brake [A]; 0, there is no such brake.
        pub field_current: f64,
        /// The current of a resistor the feedback holds the fields back at [A]; 0, none.
        pub current_limit: f64,
        /// The time relays hold the change between driving and braking so long, either way [s].
        pub switch_delay: f64,
        /// The voltage of a resistor its fans run at their rated speed at [V]; 0, no fans.
        pub fan_voltage: f64,
    }

    /// `Alternator:`: a generator with a rectifier.
    pub struct Alternator {
        /// The revolutions `limit` is given at [1/min].
        pub rated_speed: f64 = 1500.0,
        /// The revolutions of the alternator to those of the engine.
        pub gear_ratio: f64 = 1.0,
        /// The voltage the regulation doesn't let it go over [V]; 0, no such limit.
        pub max_voltage: f64,
        /// The efficiency with the rectifier.
        pub efficiency: f64 = 1.0,
        /// `AlternatorLimit:`, the current [A] and the voltage at the full excitation [V], the current rising.
        pub limit: Vec<(f64, f64)>,
    }

    /// `Exciter:` and `PileRegulator:`: the exciter of the main generator and its regulator.
    pub struct Exciter {
        /// The revolutions of the exciter to those of the engine.
        pub gear_ratio: f64 = 1.0,
        /// The revolutions `magnetisation` is given at [1/min].
        pub rated_speed: f64 = 2800.0,
        /// `ExciterMagnetisation:`, the electromotive force [V] by the excitation [A].
        pub magnetisation: Curve,
        /// The resistance of the armature [ohm].
        pub armature_resistance: f64,
        /// The resistance of the separate winding [ohm].
        pub separate_resistance: f64,
        /// The resistance of the shunt winding [ohm].
        pub shunt_resistance: f64,
        /// The excitation an ampere of the shunt winding gives.
        pub shunt_turns: f64,
        /// The excitation the winding on the series one of the main generator takes away [A/V].
        pub series_conductance: f64,
        /// The time of the field [s].
        pub field_time: f64 = 0.25,
        /// The drop of a blocking rectifier [V].
        pub rectifier_drop: f64 = 0.6,
        /// The whole potentiometer across the battery [ohm].
        pub potentiometer: f64,
        /// Between its tap and the separate winding [ohm].
        pub separate_series_resistor: f64,
        /// Put in there by the wheel slip relay and with a group of motors out [ohm].
        pub slip_resistor: f64,
        /// Between the armature and `feedback_resistor` [ohm].
        pub shunt_series_resistor: f64,
        /// Between that and the negative [ohm].
        pub feedback_resistor: f64,
        /// In series with the shunt winding with the excitation off [ohm].
        pub shunt_open_resistor: f64,
        /// The efficiency.
        pub efficiency: f64 = 0.75,
        /// The voltage the bias currents are given at [V].
        pub battery_voltage: f64 = 26.0,
        /// The current of the coil at which the core of the regulator stands [A].
        pub balance_current: f64 = 4.0,
        /// The time of the whole stroke with the coil 1 A off its balance [s].
        pub travel_time: f64 = 4.0,
        /// The stroke an ampere off the balance is worth at once.
        pub compliance: f64,
        /// The resistance of a pile pressed [ohm].
        pub pile_min_resistance: f64 = 4.0,
        /// The resistance of a pile let loose [ohm].
        pub pile_max_resistance: f64 = 150.0,
        /// `TachoGenerator:`, its electromotive force [V for 1/min] by its current [A].
        pub tacho_flux: Curve,
        /// The resistance of the circuit of the tachogenerator [ohm].
        pub tacho_resistance: f64,
        /// `ExcitationSteps:`, from position 0 on.
        pub steps: Vec<ExcitationStep>,
        /// The position of the controller under which the wheel slip relay lets go.
        pub slip_reset_position: i32 = 1,
    }

    /// What a position of the controller does to the excitation.
    pub struct ExcitationStep {
        /// The line contactors are closed.
        pub contactors: bool,
        /// The relays of the excitation are picked up.
        pub excited: bool,
        /// The potentiometer between its tap and the negative [ohm].
        pub tap_resistance: f64,
        /// The current from the battery into the coil of the regulator [A].
        pub bias_current: f64,
    }

    /// `FieldShunting:`: field shunting let in by the current of the separate winding of the generator.
    pub struct FieldShunting {
        /// That current [A]; 0, there is no shunting.
        pub pickup_current: f64,
        /// The share of it under which the relay drops out.
        pub return_share: f64 = 0.85,
        /// The time before the first contactor [s].
        pub delay: f64 = 1.25,
        /// The time of the second contactor after the first one [s].
        pub next_delay: f64 = 0.2,
        /// The current of the generator which trips the thermal relay in `trip_time` [A]; 0, none.
        pub trip_current: f64,
        /// The time to the trip [s].
        pub trip_time: f64 = 10.0,
        /// The time of the thermal relay [s].
        pub thermal_time: f64 = 5.0,
        /// The same current with a group of motors out [A]; 0, `trip_current`.
        pub trip_current_one_group: f64,
        /// The share of the heat of the trip under which the shunting is let in again.
        pub reset_heat: f64 = 0.7,
        /// The position of the controller the engine runs as at while the valve of the shunting is cut.
        pub engine_position: i32,
    }

    /// `TractionMotor:`: a motor by its own curve.
    pub struct SeriesMotor {
        /// The flux linkage of saturation: `saturation * tanh(F / knee) + slope * F` [V s].
        pub flux_saturation: f64,
        /// The current of its knee [A].
        pub flux_knee: f64 = 1.0,
        /// Its slope past the knee [V s/A].
        pub flux_slope: f64,
        /// The share of the current of the armature its reaction takes off the field.
        pub armature_reaction: f64,
        /// The resistance of the circuit of the motor at `resistance_temperature` [ohm].
        pub resistance: f64,
        /// The temperature it is given at [deg C].
        pub resistance_temperature: f64 = 135.0,
        /// The share of the field winding in it.
        pub field_share: f64 = 0.45,
        /// The drop on the brushes [V].
        pub brush_drop: f64 = 2.0,
        /// The losses at the rated speed and current [W].
        pub idle_loss: f64,
        /// The share of the iron in them.
        pub iron_loss_share: f64 = 0.5,
        /// The additional losses at the rated current [W].
        pub load_loss: f64,
        /// The continuous revolutions [1/min].
        pub rated_speed: f64 = 1.0,
        /// The continuous current [A].
        pub rated_current: f64 = 1.0,
        /// The inductance of the circuit [H].
        pub inductance: f64 = 0.006,
        /// The rise of the temperature of the windings at the rated current [K].
        pub temperature_rise: f64 = 115.0,
        /// The time of their heating [s].
        pub thermal_time: f64 = 3000.0,
        /// With it the flux follows `slope * F / (1 + bend * F)` in place of the hyperbolic tangent [V s/A].
        pub froelich_slope: f64,
        /// The bend of that curve [1/A].
        pub froelich_bend: f64,
        /// The flux linkage left with no current [V s].
        pub flux_residual: f64,
        /// The rise of the temperature of the field winding [K]; 0, `temperature_rise`.
        pub field_temperature_rise: f64,
    }

    /// `MotorGroups:`: the motors in groups on the generator.
    pub struct MotorGroups {
        /// The groups in parallel, 4 at the most; 0, the motors aren't grouped.
        pub groups: i32,
        /// The motors of a group in series.
        pub in_series: i32 = 1,
        /// The share of the current the field keeps at each stage of shunting, from the full field on.
        pub field_shares: Vec<f64> = vec![1.0],
        /// The current of a group its relay trips over [A]; 0, no relay.
        pub overcurrent: f64,
        /// The difference of the voltages its slip relay picks up over [V].
        pub slip_voltage: f64,
        /// A group takes the motors next to each other, not one of each bogie in turn.
        pub by_bogie: bool,
        /// The resistor across the fields of a group at its stage of shunting [ohm]; 0, `field_shares`.
        pub field_shunt_resistance: f64,
        /// The resistance of the leads of a group [ohm].
        pub lead_resistance: f64,
        /// The resistance of the bridge with the coil of the slip relay [ohm]; 0, no bridge.
        pub bridge_resistance: f64,
        /// The current of the bridge its relay picks up over [A]; 0, no relay.
        pub bridge_current: f64,
        /// The time of that relay [s].
        pub bridge_delay: f64 = 0.3,
        /// The revolutions of the engine at which the blowers it drives cool as rated [1/min]; 0, they have their own drive.
        pub blowers_speed: f64,
    }

    /// `EmergencyContactor:`: what takes the excitation off and the engine to idling besides the overcurrent.
    pub struct EmergencyContactor {
        /// The blowers of the motors standing.
        pub without_blowers: bool,
        /// The water or the oil too hot.
        pub on_temperature: bool,
        /// The security system braking.
        pub on_security: bool,
        /// The pressure of the brake pipe under it [bar]; 0, never.
        pub pipe_pressure: f64,
    }
}

impl SeriesMotor {
    /// Whether there is enough of it to work.
    pub fn is_defined(&self) -> bool {
        (self.flux_saturation > 0.0 || self.froelich_slope > 0.0) && self.resistance > 0.0
    }
}

impl MotorGroups {
    /// How many motors there are.
    pub fn motors(&self) -> usize {
        let count = |number: i32| usize::try_from(number).unwrap_or(0);
        count(self.groups).saturating_mul(count(self.in_series))
    }

    /// Whether such groups can be made.
    pub fn is_defined(&self) -> bool {
        self.groups > 0 && self.in_series > 0 && self.motors() <= 8 && self.groups <= 4
    }

    /// Whether the fields are ahead of the armatures.
    pub fn has_fields_ahead(&self) -> bool {
        self.field_shunt_resistance > 0.0 || self.bridge_resistance > 0.0
    }
}
