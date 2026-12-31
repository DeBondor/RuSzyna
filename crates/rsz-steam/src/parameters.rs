// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/parameters.h
//! The figures of a steam locomotive for the crank-angle model.
//!
//! The defaults are those of the PKP Pt31 (1'D1' h2), read from its works drawings (Arch DT 84, the digital archive of
//! Stacja Muzeum); the drawing a figure comes from is named beside it. A figure marked "assumed" is in no drawing read so
//! far and is an estimate or a typical value, one marked "literature" comes from Pokropinski, Parowozy normalnotorowe
//! produkcji polskiej (2007), p. 254.
//!
//! Units: m, m^2, m^3, kg, s, N, J, W; pressures in Pa, gauge where named so; temperatures in K.

use serde::{Deserialize, Serialize};

/// A struct with the defaults written beside the fields. Read from a file, a figure left out keeps its default and an
/// unknown one is an error.
macro_rules! parameters {
    ($($(#[$doc:meta])* struct $name:ident {
        $($(#[$field_doc:meta])* $field:ident: $type:ty = $default:expr,)*
    })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
        #[serde(default, deny_unknown_fields)]
        pub struct $name { $($(#[$field_doc])* pub $field: $type,)* }

        impl Default for $name {
            fn default() -> Self {
                Self { $($field: $default,)* }
            }
        }
    )*};
}

parameters! {
    /// The boiler shell, its firebox, tubes and flues, and its safety valves.
    struct BoilerParameters {
        /// Pa gauge; 15 at, drawings 19.01 and 4.20.
        working_pressure: f64 = 14.71e5,
        /// Of water and steam together, assumed from the barrel of drawings 2.07 and 1.04.
        volume: f64 = 14.0,
        /// Assumed, the level some 0.16 m over the firebox crown.
        water_volume_normal: f64 = 9.3,
        /// Assumed, the lowest level allowed.
        water_volume_min: f64 = 8.5,
        /// Assumed, the top of the glass.
        water_volume_max: f64 = 10.6,
        /// m^2, assumed.
        water_surface: f64 = 15.0,
        /// Heated with the water, assumed.
        steel_mass: f64 = 28000.0,
        /// J/(kg K).
        steel_heat: f64 = 480.0,
        /// Literature.
        grate_area: f64 = 4.51,
        /// m^2, from the drawing of the firebox (volume IV, no number) and 2.12.
        firebox_surface: f64 = 17.3,
        /// Between the tube plates, drawings 2.14, 2.16 and 6.02.
        tube_length: f64 = 6.2,
        /// Drawing 2.14.
        tubes: u32 = 112,
        /// Inner diameter of a tube.
        tube_bore: f64 = 0.055,
        /// Drawing 2.16.
        flues: u32 = 38,
        /// Inner diameter of a flue.
        flue_bore: f64 = 0.135,
        /// Drawing 3.57.
        safety_valves: u32 = 2,
        /// m, drawing 4.20.
        safety_valve_seat: f64 = 0.0888,
        /// N/m, 930 kG in 14 mm, drawing 4.20.
        safety_valve_spring: f64 = 651000.0,
        /// How far under the working pressure they shut; assumed, a pop valve.
        safety_valve_blowdown: f64 = 0.5e5,
        /// W/(m^2 K), assumed.
        lagging_transmittance: f64 = 2.2,
        /// m^2, assumed.
        lagging_surface: f64 = 62.0,
    }

    /// The superheater elements in the flues.
    struct SuperheaterParameters {
        /// Schmidt, in the flues, drawing 6.02.
        elements: u32 = 38,
        /// Outer diameter of a pipe.
        pipe_outer: f64 = 0.036,
        /// Inner diameter of a pipe.
        pipe_bore: f64 = 0.029,
        /// How far each of the four runs of an element reaches from the smokebox tube plate.
        passes: [f64; 4] = [5.05, 4.85, 4.58, 4.38],
        /// m^2, one run an element.
        steam_section: f64 = 0.0251,
        /// m an element.
        steam_path: f64 = 21.3,
        /// kg.
        pipe_mass: f64 = 2260.0,
        /// J/(kg K).
        pipe_heat: f64 = 480.0,
        /// The pipes, the header and the steam pipes, assumed.
        steam_volume: f64 = 0.9,
    }

    /// The regulator in the dome and the pipe behind it.
    struct RegulatorParameters {
        /// m, a poppet valve in the dome, drawing 3.43.
        main_valve: f64 = 0.205,
        /// Of the main valve.
        lift: f64 = 0.077,
        /// Diameter, assumed.
        pilot_valve: f64 = 0.060,
        /// The share of the way of the handle opening the pilot valve alone.
        pilot_travel: f64 = 0.15,
        /// Diameter, drawing 3.43.
        steam_pipe: f64 = 0.180,
        /// m^3 a cylinder, with its steam pipe, assumed.
        steam_chest_volume: f64 = 0.085,
    }

    /// The blast pipe, the chimney and the way of the air through the fire.
    struct DraughtParameters {
        /// m^2, the blast pipe of 155 mm less its bridge, drawing 5.15.
        nozzle_area: f64 = 0.01685,
        /// Diameter, drawing 5.20.
        chimney_throat: f64 = 0.500,
        /// Diameter, drawing 5.06.
        chimney_top: f64 = 0.595,
        /// The exhaust passages and the breeches pipe, assumed.
        exhaust_volume: f64 = 0.16,
        /// Of the clean grate, set for a smokebox vacuum of 1.5 to 2.5 kPa.
        grate_resistance: f64 = 20.0,
        /// More of it per m of fuel and clinker.
        bed_resistance: f64 = 4000.0,
        /// The pressure loss factor of the ashpan.
        ashpan_resistance: f64 = 1.6,
        /// m^2, all the ashpan dampers open, assumed from drawing 7.01.
        damper_area: f64 = 0.75,
        /// s, the gases of the boiler following the draught.
        gas_inertia: f64 = 0.3,
        /// kg/s of steam, the blower wide open at working pressure, assumed.
        blower_flow: f64 = 0.12,
        /// Of the tapered chimney, assumed.
        diffuser_efficiency: f64 = 0.55,
    }

    /// The coal as fired: the mass fractions of its elements, moisture and ash.
    struct FuelParameters {
        /// J/kg, the lower one, assumed.
        heating_value: f64 = 27.2e6,
        /// Share by mass.
        carbon: f64 = 0.70,
        /// Share by mass.
        hydrogen: f64 = 0.045,
        /// Share by mass.
        oxygen: f64 = 0.09,
        /// Share by mass.
        sulphur: f64 = 0.008,
        /// Share by mass.
        ash: f64 = 0.10,
        /// kg/m^3.
        bulk_density: f64 = 800.0,
        /// Of the flame in the firebox.
        flame_emissivity: f64 = 0.6,
        /// Of the air through the grate, past the door and the leaks.
        secondary_air: f64 = 0.12,
        /// Of the coal, per kg/(m^2 h) of firing rate (Lawford Fry).
        unburnt_loss: f64 = 0.00042,
    }

    /// The two cylinders and their driving gear.
    struct CylinderParameters {
        /// Diameter, drawing 21.04.
        bore: f64 = 0.630,
        /// Of the piston.
        stroke: f64 = 0.700,
        /// The radius of the crank.
        crank: f64 = 0.350,
        /// Its length.
        connecting_rod: f64 = 3.800,
        /// The diameter of the tail rod, drawing 19.28.
        front_rod: f64 = 0.070,
        /// The diameter of the piston rod.
        back_rod: f64 = 0.105,
        /// Of the swept volume, assumed from drawings 19.01 and L20.01.
        clearance: f64 = 0.08,
        /// Degrees the left crank is behind the right one.
        crank_angle: f64 = 90.0,
        /// A side: the piston and rods of drawing L20.01, a third of the connecting rod of 20.10, the crosshead assumed.
        reciprocating_mass: f64 = 578.0,
        /// Pa gauge, of the cylinder relief valves, assumed.
        relief_pressure: f64 = 16.2e5,
        /// The diameter of a cylinder cock, assumed.
        drain_cock: f64 = 0.022,
        /// Of cast iron taking part, a cylinder, assumed.
        wall_mass: f64 = 950.0,
        /// J/(kg K).
        wall_heat: f64 = 540.0,
    }

    /// Heusinger (Walschaerts) valve gear with inside-admission piston valves, drawing 21.04. The origin is in the
    /// driving axle, x forwards, y up.
    struct ValveGearParameters {
        /// The radius of its pin.
        return_crank: f64 = 0.180,
        /// Degrees behind the crank, 96 degrees 27 minutes 34 seconds.
        return_crank_angle: f64 = 96.4594,
        /// Its length.
        eccentric_rod: f64 = 2.55252,
        /// Of the pivot of the link.
        link_x: f64 = 2.550,
        /// Of the pivot of the link.
        link_y: f64 = 0.736,
        /// The radius of the pin the eccentric rod drives.
        link_foot: f64 = 0.450,
        /// How far that pin is set back.
        link_foot_setback: f64 = 0.020,
        /// Of its slot.
        link_radius: f64 = 2.000,
        /// Its length.
        radius_rod: f64 = 2.000,
        /// Behind the die block, to the lifting link.
        radius_rod_tail: f64 = 0.250,
        /// From the valve spindle up to the radius rod.
        combination_lever_upper: f64 = 0.124,
        /// From the valve spindle down to the union link.
        combination_lever_lower: f64 = 0.840,
        /// Of the valve spindle over the cylinder.
        valve_height: f64 = 0.620,
        /// x of the valve spindle pin with the valve central.
        valve_centre: f64 = 4.550,
        /// Its length.
        union_link: f64 = 0.75052,
        /// Of the union link's pin under the cylinder.
        crosshead_arm: f64 = 0.192,
        /// Of its axis.
        weighshaft_x: f64 = 1.820,
        /// Of its axis.
        weighshaft_y: f64 = 1.230,
        /// Its length.
        lifting_arm: f64 = 0.500,
        /// Its length.
        lifting_link: f64 = 0.500,
        /// Of the weighshaft, to the reverser.
        reach_rod_arm: f64 = 0.570,
        /// The travel of the reverser's nut to full forward gear.
        screw_forward: f64 = 0.293,
        /// The travel of the reverser's nut to full reverse gear.
        screw_reverse: f64 = 0.247,
        /// Locomotives 1 to 3; from number 4 on: 0.041, 0.006 and a port 0.720 long.
        steam_lap: f64 = 0.040,
        /// See the steam lap.
        exhaust_lap: f64 = 0.002,
        /// Along the valve.
        port_width: f64 = 0.052,
        /// Round the valve.
        port_length: f64 = 0.700,
        /// The discharge coefficient of the port, assumed.
        port_discharge: f64 = 0.7,
    }

    /// The injectors, the auxiliaries and the stores.
    struct AuxiliaryParameters {
        /// kg/s of water: the live steam injector, the exhaust steam one (Metcalfe); assumed.
        injector_flow: [f64; 2] = [4.2, 3.9],
        /// kg/s of steam, running.
        air_pump_flow: f64 = 0.05,
        /// kg/s of steam.
        generator_flow: f64 = 0.02,
        /// kg, tender 32D29, literature.
        tender_water: f64 = 32000.0,
        /// kg.
        tender_coal: f64 = 10000.0,
        /// Of the water in the tender.
        feed_temperature: f64 = 12.0 + 273.15,
        /// Of the locomotive with no water, fuel, sand or crew, assumed.
        empty_mass: f64 = 96600.0,
        /// With their tools.
        crew_mass: f64 = 400.0,
        /// Literature.
        tender_empty_mass: f64 = 26500.0,
        /// kg, assumed.
        sand_capacity: f64 = 300.0,
        /// kg/s.
        sanding_rate: f64 = 0.03,
    }

    /// All the figures of a locomotive.
    struct Parameters {
        /// The boiler.
        boiler: BoilerParameters = BoilerParameters::default(),
        /// The superheater.
        superheater: SuperheaterParameters = SuperheaterParameters::default(),
        /// The regulator.
        regulator: RegulatorParameters = RegulatorParameters::default(),
        /// The draught.
        draught: DraughtParameters = DraughtParameters::default(),
        /// The coal.
        fuel: FuelParameters = FuelParameters::default(),
        /// The cylinders.
        cylinders: CylinderParameters = CylinderParameters::default(),
        /// The valve gear.
        valve_gear: ValveGearParameters = ValveGearParameters::default(),
        /// The injectors, the auxiliaries and the stores.
        auxiliaries: AuxiliaryParameters = AuxiliaryParameters::default(),
        /// The air a new locomotive stands in, until it is given the weather.
        ambient: Ambient = Ambient::default(),
        /// The diameter of the coupled wheels, drawings 21.04 and 11.01.
        wheel_diameter: f64 = 1.850,
    }
}

/// The air the locomotive works in, from the weather.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ambient {
    /// Pa absolute.
    pub pressure: f64,
    /// K.
    pub temperature: f64,
}

/// The pressure of the air where the weather tells none, Pa.
pub const STANDARD_ATMOSPHERE: f64 = 1.01325e5;

impl Default for Ambient {
    fn default() -> Self {
        Self {
            pressure: STANDARD_ATMOSPHERE,
            temperature: 15.0 + 273.15,
        }
    }
}

/// The longest time a step of the model takes at once, s. The game steps far shorter: a longer one is a hitch or a pause,
/// and the model takes this much of it rather than work through it all, or leap over it in one go.
pub const LONGEST_STEP: f64 = 1.0;

/// The time a step of the model takes of the time it is given: none of one that isn't a positive number (a pause, a NaN of
/// the code that calls it), the longest step of a longer one.
pub(crate) fn usable_step(dt: f64) -> f64 {
    if !dt.is_finite() || dt <= 0.0 {
        return 0.0;
    }
    dt.min(LONGEST_STEP)
}

/// What is wrong with the figures of a locomotive.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum ParameterError {
    /// A figure outside of what the model works with.
    #[error("{name} is {value}, expected {expected}")]
    OutOfRange {
        /// The figure, as `section.field`.
        name: &'static str,
        /// Its value.
        value: f64,
        /// What it may be.
        expected: &'static str,
    },
    /// The rods of the valve gear don't meet somewhere round the revolution.
    #[error("the valve gear doesn't close with the reverser at {reverser} and the crank at {crank} rad")]
    ValveGear {
        /// Where the reverser stood, -1..1.
        reverser: f64,
        /// Where the crank stood.
        crank: f64,
    },
}

fn check(name: &'static str, value: f64, expected: &'static str, good: bool) -> Result<(), ParameterError> {
    if good && value.is_finite() {
        Ok(())
    } else {
        Err(ParameterError::OutOfRange {
            name,
            value,
            expected,
        })
    }
}

macro_rules! check_all {
    ($expected:literal, $good:expr, $self:ident, $($section:ident.$field:ident),* $(,)?) => {
        $(check(concat!(stringify!($section), ".", stringify!($field)), $self.$section.$field, $expected,
            $good($self.$section.$field))?;)*
    };
}

impl Ambient {
    /// Whether it is air a locomotive can stand in: 0.3 to 1.2 bar, 150 to 350 K.
    pub fn validate(&self) -> Result<(), ParameterError> {
        check(
            "ambient.pressure",
            self.pressure,
            "0.3e5 to 1.2e5 Pa",
            (0.3e5..=1.2e5).contains(&self.pressure),
        )?;
        check(
            "ambient.temperature",
            self.temperature,
            "150 to 350 K",
            (150.0..=350.0).contains(&self.temperature),
        )
    }
}

impl Parameters {
    /// Whether the model can work with the figures. The valve gear is tried out by [`crate::Engine::new`], which knows its
    /// geometry.
    pub fn validate(&self) -> Result<(), ParameterError> {
        self.ambient.validate()?;
        check_all!(
            "between 0 and 1e9, both excluded",
            |value| value > 0.0 && value < 1.0e9,
            self,
            boiler.volume,
            boiler.water_volume_min,
            boiler.water_volume_normal,
            boiler.water_volume_max,
            boiler.water_surface,
            boiler.steel_mass,
            boiler.steel_heat,
            boiler.grate_area,
            boiler.firebox_surface,
            boiler.tube_length,
            boiler.tube_bore,
            boiler.flue_bore,
            boiler.safety_valve_seat,
            boiler.safety_valve_spring,
            boiler.safety_valve_blowdown,
            superheater.pipe_outer,
            superheater.pipe_bore,
            superheater.steam_section,
            superheater.steam_path,
            superheater.pipe_mass,
            superheater.pipe_heat,
            superheater.steam_volume,
            regulator.main_valve,
            regulator.lift,
            regulator.pilot_valve,
            regulator.steam_pipe,
            regulator.steam_chest_volume,
            draught.nozzle_area,
            draught.chimney_throat,
            draught.chimney_top,
            draught.exhaust_volume,
            draught.damper_area,
            draught.gas_inertia,
            fuel.heating_value,
            fuel.bulk_density,
            cylinders.bore,
            cylinders.stroke,
            cylinders.crank,
            cylinders.connecting_rod,
            cylinders.clearance,
            cylinders.wall_mass,
            cylinders.wall_heat,
            valve_gear.link_foot,
            valve_gear.link_radius,
            valve_gear.radius_rod,
            valve_gear.reach_rod_arm,
            valve_gear.screw_forward,
            valve_gear.screw_reverse,
            valve_gear.port_width,
            valve_gear.port_length,
            auxiliaries.empty_mass,
            auxiliaries.feed_temperature,
        );
        check_all!(
            "0 to 1e9",
            |value| (0.0..=1.0e9).contains(&value),
            self,
            boiler.lagging_transmittance,
            boiler.lagging_surface,
            draught.grate_resistance,
            draught.bed_resistance,
            draught.ashpan_resistance,
            draught.blower_flow,
            fuel.unburnt_loss,
            cylinders.front_rod,
            cylinders.back_rod,
            cylinders.reciprocating_mass,
            cylinders.relief_pressure,
            cylinders.drain_cock,
            auxiliaries.air_pump_flow,
            auxiliaries.generator_flow,
            auxiliaries.tender_water,
            auxiliaries.tender_coal,
            auxiliaries.crew_mass,
            auxiliaries.tender_empty_mass,
            auxiliaries.sand_capacity,
            auxiliaries.sanding_rate,
        );
        check_all!(
            "0 to 1",
            |value| (0.0..=1.0).contains(&value),
            self,
            draught.diffuser_efficiency,
            fuel.carbon,
            fuel.hydrogen,
            fuel.oxygen,
            fuel.sulphur,
            fuel.ash,
            fuel.flame_emissivity,
            fuel.secondary_air,
            valve_gear.port_discharge,
        );
        for flow in self.auxiliaries.injector_flow {
            check(
                "auxiliaries.injector_flow",
                flow,
                "0 to 1e3",
                (0.0..=1.0e3).contains(&flow),
            )?;
        }
        for reach in self.superheater.passes {
            check(
                "superheater.passes",
                reach,
                "0 to 1e3",
                (0.0..=1.0e3).contains(&reach),
            )?;
        }
        for (name, count) in [
            ("boiler.tubes", self.boiler.tubes),
            ("boiler.flues", self.boiler.flues),
            ("superheater.elements", self.superheater.elements),
        ] {
            check(
                name,
                f64::from(count),
                "1 to 10000",
                (1..=10_000).contains(&count),
            )?;
        }
        check(
            "boiler.safety_valves",
            f64::from(self.boiler.safety_valves),
            "at most 100",
            self.boiler.safety_valves <= 100,
        )?;
        self.validate_together()
    }

    /// The figures which have to agree with each other.
    fn validate_together(&self) -> Result<(), ParameterError> {
        let boiler = &self.boiler;
        // the tables of steam end at 25 bar, and the boiler looks for its pressure up to 24.5
        check(
            "boiler.working_pressure",
            boiler.working_pressure,
            "4e5 to 22e5 Pa gauge",
            (4.0e5..=22.0e5).contains(&boiler.working_pressure),
        )?;
        check(
            "boiler.water_volume_normal",
            boiler.water_volume_normal,
            "between the lowest and the highest water",
            boiler.water_volume_min < boiler.water_volume_normal
                && boiler.water_volume_normal < boiler.water_volume_max
                && boiler.water_volume_max < boiler.volume,
        )?;
        check(
            "superheater.pipe_outer",
            self.superheater.pipe_outer,
            "four pipes to fit in a flue",
            4.0 * self.superheater.pipe_outer.powi(2) < boiler.flue_bore.powi(2),
        )?;
        check(
            "regulator.pilot_travel",
            self.regulator.pilot_travel,
            "between 0 and 1, both excluded",
            self.regulator.pilot_travel > 0.0 && self.regulator.pilot_travel < 1.0,
        )?;
        let fuel = &self.fuel;
        check(
            "fuel.oxygen",
            fuel.oxygen,
            "less than the carbon and the hydrogen need",
            crate::boiler::air_need(fuel) > 1.0,
        )?;
        let cylinders = &self.cylinders;
        check(
            "cylinders.connecting_rod",
            cylinders.connecting_rod,
            "longer than the crank",
            cylinders.connecting_rod > cylinders.crank,
        )?;
        check(
            "cylinders.back_rod",
            cylinders.back_rod,
            "the rods to be thinner than the cylinder",
            cylinders.back_rod < cylinders.bore && cylinders.front_rod < cylinders.bore,
        )?;
        check(
            "cylinders.crank_angle",
            cylinders.crank_angle,
            "-360 to 360 degrees",
            cylinders.crank_angle.abs() <= 360.0,
        )?;
        // the volume in front of the piston is worked out by the crank, behind it by the stroke
        check(
            "cylinders.stroke",
            cylinders.stroke,
            "twice the crank",
            (cylinders.stroke - 2.0 * cylinders.crank).abs() < 1.0e-6,
        )?;
        check(
            "wheel_diameter",
            self.wheel_diameter,
            "0.1 to 10 m",
            (0.1..=10.0).contains(&self.wheel_diameter),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_defaults_are_good() {
        assert_eq!(Parameters::default().validate(), Ok(()));
    }

    #[test]
    fn a_bad_figure_is_named() {
        let mut data = Parameters::default();
        data.boiler.tube_bore = f64::NAN;
        let error = data.validate().unwrap_err().to_string();
        assert!(error.starts_with("boiler.tube_bore is NaN"), "{error}");

        let mut data = Parameters::default();
        data.boiler.water_volume_normal = 20.0;
        assert!(data.validate().is_err());
        let mut data = Parameters::default();
        data.boiler.flues = 0;
        assert!(data.validate().is_err());
        let mut data = Parameters::default();
        data.ambient.pressure = 0.0;
        assert!(data.validate().is_err());
        let mut data = Parameters::default();
        data.cylinders.crank = 0.3;
        assert!(data.validate().is_err());
    }

    #[test]
    fn a_file_gives_only_what_differs() {
        let data: Parameters = serde_json::from_str(r#"{"boiler": {"working_pressure": 13.0e5}}"#).unwrap();
        assert_eq!(data.boiler.working_pressure, 13.0e5);
        assert_eq!(data.boiler.volume, 14.0);
        assert!(serde_json::from_str::<Parameters>(r#"{"boiler": {"presure": 1.0}}"#).is_err());
    }

    #[test]
    fn a_step_takes_a_second_at_most() {
        assert_eq!(usable_step(0.01), 0.01);
        assert_eq!(usable_step(3600.0), LONGEST_STEP);
        for bad in [0.0, -0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(usable_step(bad), 0.0);
        }
    }
}
