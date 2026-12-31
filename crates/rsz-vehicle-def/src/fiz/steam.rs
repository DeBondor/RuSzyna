// SPDX-License-Identifier: MPL-2.0
//! The figures of a detailed steam locomotive, for the model of `rsz_steam`: sections of RuSzyna's own, for the original has
//! none (its `docs/steam_detailed.md` says that they come with the joining to the vehicles).
//!
//! `SteamLocomotive:` gives a vehicle with `EngineType=SteamEngine` that model; alone it is a Pt31. The other sections change
//! single figures of it, by the names and in the units of `physics/steam/parameters.h` of the original: SI, pressures in Pa over
//! the air, temperatures in K. Three figures the file has already are taken from there: the empty mass is `M` of `Param.`, the
//! coupled wheels are `D` of `Wheels:`, and `SandCap` of `Param.` is the sand, if it is given.
//!
//! A vehicle with `SteamTender:` carries water and coal for the locomotive coupled to it.

use rsz_steam::Parameters;

use super::FizDef;
use super::line::{At, Line};
use super::types::EngineKind;
use crate::macros::{data, words};

/// The regulator and the screw of the reverser are worked by keys in so many notches, unless `MCPN` and `SCPN` of `Cntrl.` say
/// how many: a twentieth of the way each.
const NOTCHES: i32 = 20;

words! {
    /// Where the water and the coal of a steam locomotive are.
    pub enum TenderPlace {
        /// On the vehicle itself: a tank locomotive, or one whose tender is a part of its model.
        Own "Own",
        /// On the vehicle with `SteamTender:` coupled to it.
        Coupled "Coupled",
    }
}

data! {
    /// `SteamLocomotive:` and the sections of its figures.
    pub struct Steam {
        /// The figures of the model.
        pub parameters: Parameters,
        /// Where the water and the coal are.
        pub tender: TenderPlace,
    }

    /// `SteamTender:`, what a tender holds when it is full.
    pub struct SteamTender {
        /// The water [kg].
        pub water: f64 = Parameters::default().auxiliaries.tender_water,
        /// The coal [kg].
        pub coal: f64 = Parameters::default().auxiliaries.tender_coal,
    }
}

/// The model of the vehicle: any of its sections makes it one.
fn steam(def: &mut FizDef) -> &mut Steam {
    def.steam.get_or_insert_default()
}

pub(super) fn locomotive(def: &mut FizDef, line: &Line) {
    let steam = steam(def);
    steam.tender = line.word("Tender").unwrap_or(steam.tender);
}

pub(super) fn tender(def: &mut FizDef, line: &Line) {
    let tender = def.steam_tender.get_or_insert_default();
    line.not_negative(&mut tender.water, "Water");
    line.not_negative(&mut tender.coal, "Coal");
}

/// How many of something there are.
fn count(line: &Line, target: &mut u32, key: &str) {
    if let Some(value) = line.get::<i32>(key) {
        match u32::try_from(value) {
            Ok(value) => *target = value,
            Err(_) => line.at().warning(format!(
                "{key}={value} ignored: it can't be under 0, {target} kept"
            )),
        }
    }
}

/// A list of numbers with commas between them, all of them or none.
fn numbers<const COUNT: usize>(line: &Line, target: &mut [f64; COUNT], key: &str) {
    let given = line.list(key, ',');
    if given.is_empty() {
        return;
    }
    let read: Option<Vec<f64>> = given.iter().map(|text| text.parse().ok()).collect();
    match read.and_then(|read| <[f64; COUNT]>::try_from(read).ok()) {
        Some(read) => *target = read,
        None => line.at().warning(format!(
            "{key} ignored: expected {COUNT} numbers with commas between them"
        )),
    }
}

/// A section of a part of the figures: each key with its field.
macro_rules! section {
    ($(#[$meta:meta])* $name:ident of $part:ident {
        $($key:literal $field:ident,)*
    } $(counts { $($count_key:literal $count:ident,)* })? $(lists { $($list_key:literal $list:ident,)* })?) => {
        $(#[$meta])*
        pub(super) fn $name(def: &mut FizDef, line: &Line) {
            let part = &mut steam(def).parameters.$part;
            $( line.set(&mut part.$field, $key); )*
            $( $( count(line, &mut part.$count, $count_key); )* )?
            $( $( numbers(line, &mut part.$list, $list_key); )* )?
        }
    };
}

section! {
    /// `SteamBoiler:`
    boiler of boiler {
        "WorkingPressure" working_pressure,
        "Volume" volume,
        "WaterVolumeNormal" water_volume_normal,
        "WaterVolumeMin" water_volume_min,
        "WaterVolumeMax" water_volume_max,
        "WaterSurface" water_surface,
        "SteelMass" steel_mass,
        "SteelHeat" steel_heat,
        "GrateArea" grate_area,
        "FireboxSurface" firebox_surface,
        "TubeLength" tube_length,
        "TubeBore" tube_bore,
        "FlueBore" flue_bore,
        "SafetyValveSeat" safety_valve_seat,
        "SafetyValveSpring" safety_valve_spring,
        "SafetyValveBlowdown" safety_valve_blowdown,
        "LaggingTransmittance" lagging_transmittance,
        "LaggingSurface" lagging_surface,
    } counts {
        "Tubes" tubes,
        "Flues" flues,
        "SafetyValves" safety_valves,
    }
}

section! {
    /// `SteamSuperheater:`
    superheater of superheater {
        "PipeOuter" pipe_outer,
        "PipeBore" pipe_bore,
        "SteamSection" steam_section,
        "SteamPath" steam_path,
        "PipeMass" pipe_mass,
        "PipeHeat" pipe_heat,
        "SteamVolume" steam_volume,
    } counts {
        "Elements" elements,
    } lists {
        "Passes" passes,
    }
}

section! {
    /// `SteamRegulator:`
    regulator of regulator {
        "MainValve" main_valve,
        "Lift" lift,
        "PilotValve" pilot_valve,
        "PilotTravel" pilot_travel,
        "SteamPipe" steam_pipe,
        "SteamChestVolume" steam_chest_volume,
    }
}

section! {
    /// `SteamDraught:`
    draught of draught {
        "NozzleArea" nozzle_area,
        "ChimneyThroat" chimney_throat,
        "ChimneyTop" chimney_top,
        "ExhaustVolume" exhaust_volume,
        "GrateResistance" grate_resistance,
        "BedResistance" bed_resistance,
        "AshpanResistance" ashpan_resistance,
        "DamperArea" damper_area,
        "GasInertia" gas_inertia,
        "BlowerFlow" blower_flow,
        "DiffuserEfficiency" diffuser_efficiency,
    }
}

section! {
    /// `SteamFuel:`
    fuel of fuel {
        "HeatingValue" heating_value,
        "Carbon" carbon,
        "Hydrogen" hydrogen,
        "Oxygen" oxygen,
        "Sulphur" sulphur,
        "Ash" ash,
        "BulkDensity" bulk_density,
        "FlameEmissivity" flame_emissivity,
        "SecondaryAir" secondary_air,
        "UnburntLoss" unburnt_loss,
    }
}

section! {
    /// `SteamCylinders:`
    cylinders of cylinders {
        "Bore" bore,
        "Stroke" stroke,
        "Crank" crank,
        "ConnectingRod" connecting_rod,
        "FrontRod" front_rod,
        "BackRod" back_rod,
        "Clearance" clearance,
        "CrankAngle" crank_angle,
        "ReciprocatingMass" reciprocating_mass,
        "ReliefPressure" relief_pressure,
        "DrainCock" drain_cock,
        "WallMass" wall_mass,
        "WallHeat" wall_heat,
    }
}

section! {
    /// `SteamValveGear:`
    valve_gear of valve_gear {
        "ReturnCrank" return_crank,
        "ReturnCrankAngle" return_crank_angle,
        "EccentricRod" eccentric_rod,
        "LinkX" link_x,
        "LinkY" link_y,
        "LinkFoot" link_foot,
        "LinkFootSetback" link_foot_setback,
        "LinkRadius" link_radius,
        "RadiusRod" radius_rod,
        "RadiusRodTail" radius_rod_tail,
        "CombinationLeverUpper" combination_lever_upper,
        "CombinationLeverLower" combination_lever_lower,
        "ValveHeight" valve_height,
        "ValveCentre" valve_centre,
        "UnionLink" union_link,
        "CrossheadArm" crosshead_arm,
        "WeighshaftX" weighshaft_x,
        "WeighshaftY" weighshaft_y,
        "LiftingArm" lifting_arm,
        "LiftingLink" lifting_link,
        "ReachRodArm" reach_rod_arm,
        "ScrewForward" screw_forward,
        "ScrewReverse" screw_reverse,
        "SteamLap" steam_lap,
        "ExhaustLap" exhaust_lap,
        "PortWidth" port_width,
        "PortLength" port_length,
        "PortDischarge" port_discharge,
    }
}

section! {
    /// `SteamAuxiliaries:`
    auxiliaries of auxiliaries {
        "AirPumpFlow" air_pump_flow,
        "GeneratorFlow" generator_flow,
        "TenderWater" tender_water,
        "TenderCoal" tender_coal,
        "FeedTemperature" feed_temperature,
        "CrewMass" crew_mass,
        "TenderEmptyMass" tender_empty_mass,
        "SandCapacity" sand_capacity,
        "SandingRate" sanding_rate,
    } lists {
        "InjectorFlow" injector_flow,
    }
}

/// What the model takes from the rest of the file, and the rest of the file from it.
pub(super) fn finish(def: &mut FizDef, at: &At) {
    let Some(mut steam) = def.steam.take() else {
        return;
    };
    if def.engine.kind != EngineKind::SteamEngine {
        at.warning("SteamLocomotive: without EngineType=SteamEngine in Engine:; left out");
        return;
    }
    let figures = &mut steam.parameters;
    figures.auxiliaries.empty_mass = def.body.empty_mass;
    figures.wheel_diameter = f64::from(def.wheels.diameter);
    if def.body.sand_capacity > 0.0 {
        figures.auxiliaries.sand_capacity = def.body.sand_capacity;
    } else {
        def.body.sand_capacity = figures.auxiliaries.sand_capacity;
    }
    if let Err(error) = figures.validate() {
        at.error(format!("SteamLocomotive: {error}"));
    }
    if def.body.power <= 0.0 {
        at.error("SteamLocomotive: PWR of Param. is needed: a vehicle without a power is hauled");
    }
    // the levers are controllers to the rest of the vehicle: keys, the program and the records work with their notches
    for positions in [&mut def.control.main_positions, &mut def.control.second_positions] {
        if *positions <= 0 {
            *positions = NOTCHES;
        }
    }
    def.steam = Some(steam);
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use rsz_text::{Diagnostics, NoFiles, Severity};

    use super::*;
    use crate::fiz::read_fiz_text;

    /// A vehicle of the file format and nothing else.
    const VEHICLE: &str = "Param. Category=train M=80000 Mred=4000 Vmax=100 PWR=1500\n\
        Dimensions: L=14 H=4.6 W=3.1 Cx=0.8\nWheels: D=1.85 Tw=1.435 Axle=1'D1'\nEngine: EngineType=SteamEngine\n";

    fn read(more: &str) -> (FizDef, Vec<String>) {
        let faults = Diagnostics::default();
        let def = read_fiz_text(&NoFiles, "", "test.fiz", &format!("{VEHICLE}{more}"), &faults);
        (def, faults.list().iter().map(ToString::to_string).collect())
    }

    #[test]
    fn without_a_section_nothing_is_added() {
        let (def, faults) = read("");
        assert_eq!((&def.steam, &def.steam_tender), (&None, &None));
        assert_eq!(def.control.main_positions, 0);
        assert!(faults.is_empty(), "{faults:#?}");
    }

    #[test]
    fn the_section_alone_is_a_pt31() {
        let (def, faults) = read("SteamLocomotive:\n");
        assert!(faults.is_empty(), "{faults:#?}");
        let steam = def.steam.unwrap();
        let mut expected = Parameters::default();
        expected.auxiliaries.empty_mass = 80_000.0;
        expected.wheel_diameter = f64::from(1.85_f32);
        assert_eq!(steam.parameters, expected);
        assert_eq!(steam.tender, TenderPlace::Own);
        assert_eq!(def.body.sand_capacity, 300.0);
        assert_eq!(
            (def.control.main_positions, def.control.second_positions),
            (20, 20)
        );
    }

    /// The figures with their key by the rule the keys follow: the name of the field in capitals without the lines.
    fn keys() -> Vec<(String, String, serde_json::Value)> {
        let figures = serde_json::to_value(Parameters::default()).unwrap();
        let word = |name: &str| -> String {
            let part = |part: &str| {
                let (first, rest) = part.split_at(1);
                first.to_uppercase() + rest
            };
            name.split('_').map(part).collect()
        };
        let mut keys = Vec::new();
        for (part, fields) in figures.as_object().unwrap() {
            for (field, value) in fields.as_object().into_iter().flatten() {
                keys.push((format!("Steam{}:", word(part)), word(field), value.clone()));
            }
        }
        keys
    }

    #[test]
    fn every_figure_has_its_key() {
        // these come from other sections, and the air from the weather
        let elsewhere = ["EmptyMass"];
        let keys: Vec<_> = keys()
            .into_iter()
            .filter(|(section, key, _)| section != "SteamAmbient:" && !elsewhere.contains(&key.as_str()))
            .collect();
        assert_eq!(keys.len(), 108);
        for (section, key, value) in keys {
            // a little more of each: the figures still go together
            let more = |value: &serde_json::Value| match value.as_u64() {
                Some(count) => (count + 1).to_string(),
                None => (value.as_f64().unwrap() * 1.0001).to_string(),
            };
            let text = match &value {
                serde_json::Value::Array(list) => list.iter().map(more).collect::<Vec<_>>().join(","),
                one => more(one),
            };
            let (def, faults) = read(&format!("SteamLocomotive:\n{section} {key}={text}\n"));
            // the crank and the stroke have to agree, which a test of the model has
            let alone = ["Stroke", "Crank"].contains(&key.as_str());
            assert!(faults.is_empty() || alone, "{section} {key}: {faults:#?}");
            let plain = read("SteamLocomotive:\n").0.steam.unwrap();
            assert_ne!(def.steam.unwrap(), plain, "{section} {key}={text} does nothing");
        }
    }

    #[test]
    fn faults_are_told_and_nothing_is_taken_in_silence() {
        let (_, faults) = read("SteamBoiler: WorkingPressure=99e5\n");
        assert!(faults[0].contains("boiler.working_pressure"), "{faults:#?}");
        let (def, faults) = read("SteamBoiler: Tubes=-3 Presure=1\nSteamSuperheater: Passes=1,2,x\n");
        assert_eq!(def.steam.unwrap().parameters.boiler.tubes, 112);
        assert_eq!(faults.len(), 3, "{faults:#?}");
        let (def, faults) = read("Engine: EngineType=DieselEngine\nSteamLocomotive:\n");
        assert_eq!(def.steam, None);
        assert!(faults.iter().any(|fault| fault.contains("left out")));
        let faults = Diagnostics::default();
        let text = VEHICLE.replace("PWR=1500", "") + "SteamLocomotive:\n";
        read_fiz_text(&NoFiles, "", "test.fiz", &text, &faults);
        assert!(
            faults
                .list()
                .iter()
                .any(|fault| fault.severity == Severity::Error)
        );
    }

    #[test]
    fn a_tender_has_its_stores() {
        let (def, faults) = read("SteamLocomotive: Tender=Coupled\nSteamTender: Water=27000\n");
        assert!(faults.is_empty(), "{faults:#?}");
        assert_eq!(def.steam.unwrap().tender, TenderPlace::Coupled);
        let tender = def.steam_tender.unwrap();
        assert_eq!((tender.water, tender.coal), (27_000.0, 10_000.0));
    }

    proptest! {
        #[test]
        fn garbage_is_read(text in "(Steam(Locomotive|Tender|Boiler|Superheater|ValveGear|Auxiliaries): ?[A-Za-z]{0,9}=[-0-9.,eENa]{0,12}\n){0,8}") {
            let (def, _) = read(&text);
            let _ = def.steam.map(|steam| steam.parameters.validate());
        }
    }
}
