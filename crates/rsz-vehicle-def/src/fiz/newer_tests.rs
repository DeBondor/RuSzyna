// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_supply_systems.cpp, tests/unit/test_br189.cpp, tests/unit/test_induction_brake_energy.cpp
//! The keys only the newer original has: what they give, and that a file without them is read as before.
#![allow(clippy::float_cmp)] // the numbers are those of the text

use super::tests::{WAGON, read, wagon};
use super::*;

const ENGINE: &str = "Engine: EngineType=ElectricInductionMotor InvNo=2 Imax=1870 Uzmax=2150 Uzh=2150";

/// A drive with more keys in `Engine:` and more lines after it, which must have no faults.
fn drive(keys: &str, more: &str) -> FizDef {
    wagon(&format!("{ENGINE} {keys}\n{more}\n"))
}

#[test]
fn without_the_keys_nothing_of_them_is_there() {
    let def = drive("", "");
    let motors = &def.induction;
    assert_eq!(motors.braking.resistor_max_power, None);
    assert!(!motors.braking.losses && !motors.braking.recuperation_off);
    assert_eq!(motors.braking.recuperation_max_voltage, 0.0);
    assert_eq!(motors.braking.levels, ElectrodynamicLevels::default());
    assert_eq!(motors.line_current, LineCurrentLimit::default());
    assert_eq!(motors.traction_cut, TractionCut::default());
    assert!(motors.supply_systems.is_empty());
    assert!(!def.brakes.dynamic.fans_by_current && def.body.rotating_mass_weighs);
    assert_eq!(
        (def.brakes.holding.speed, def.brakes.holding.release_force),
        (0.5, 0.0)
    );
    assert_eq!(def.brakes.blending.ed_fade_rate, 0.0);
    assert_eq!((def.air.haul_supply, def.air.suspension.volume), (0.0, 0.0));
    assert_eq!(def.air.suspension.valve_area, 0.1);
    assert_eq!(def.power.trip_voltage, 0.0);
}

#[test]
fn the_brake_and_the_limits_of_the_drive_are_read() {
    let keys = "PhRes=0 RecupOff=Yes RecupVMax=3800 EDLosses=Yes ResistorFansByCurrent=Yes LineCurrentLimit=1500 \
                LineCurrentLimitMin=2000 LineCurrentReserve=60";
    let def = drive(keys, "EimEDLevel: G=125 P=125 R=150");
    let braking = &def.induction.braking;
    // no resistors is another thing than no word of them
    assert_eq!(braking.resistor_max_power, Some(0.0));
    assert!(braking.recuperation_off && braking.losses && def.brakes.dynamic.fans_by_current);
    assert_eq!(braking.recuperation_max_voltage, 3800.0);
    let levels = &braking.levels;
    assert_eq!(
        (levels.goods, levels.passenger, levels.rapid),
        (125.0, 125.0, 150.0)
    );
    let limit = &def.induction.line_current;
    assert_eq!(
        (limit.highest, limit.lowest, limit.reserve),
        (1500.0, 1500.0, 60.0)
    );
}

#[test]
fn the_speeds_of_the_traction_cut_are_kept_in_their_ranges() {
    let cut = |keys: &str| drive(keys, "").induction.traction_cut;
    assert_eq!(cut("TractionCutSpeed=165").reset_speed, 165.0);
    assert_eq!(
        cut("TractionCutSpeed=165 TractionCutReset=170").reset_speed,
        165.0
    );
    let given =
        cut("TractionCutSpeed=165 TractionCutReset=160 TractionCutZero=Yes ShuntVmax=40 ShuntForceRatio=1.5");
    assert_eq!(
        (given.speed, given.reset_speed, given.reset_at_zero),
        (165.0, 160.0, true)
    );
    assert_eq!((given.shunt_speed, given.shunt_force_ratio), (40.0, 1.0));
}

#[test]
fn a_supply_system_needs_its_voltages_in_order() {
    let whole = "SupplySystem1: Volt=3000 MinV=2000 MaxVoltage=3900";
    let def = drive(
        "",
        &format!("{whole} TripVoltage=4000 Pmax=2000 I0=0 PhRes=0 RecupOff=No Delta=Yes"),
    );
    let [system] = def.induction.supply_systems.as_slice() else {
        panic!("one system: {:?}", def.induction.supply_systems);
    };
    assert_eq!(
        (system.number, system.nominal_voltage, system.trip_voltage),
        (1, 3000.0, 4000.0)
    );
    assert_eq!(
        (system.max_power, system.no_load_current),
        (Some(2000.0), Some(0.0))
    );
    assert_eq!(
        (system.resistor_power, system.recuperation_off),
        (Some(0.0), Some(false))
    );
    assert!(system.delta && system.max_current.is_none() && system.braking_power.is_none());

    for wrong in ["SupplySystem1: Volt=15000", &format!("{whole} TripVoltage=3500")] {
        let (def, faults) = read(&format!("{}{ENGINE}\n{wrong}\n", super::tests::WAGON));
        assert!(def.induction.supply_systems.is_empty());
        assert!(
            faults
                .iter()
                .any(|fault| fault.contains("SupplySystem1: ignored")),
            "{faults:?}"
        );
    }
    // what the drive can't run without is never taken as 0
    for key in ["Uzmax", "Uzh", "Imax"] {
        let text = format!("{}{ENGINE}\n{whole} {key}=0\n", super::tests::WAGON);
        let (def, faults) = read(&text);
        let system = &def.induction.supply_systems[0];
        assert_eq!(
            (
                system.max_current,
                system.max_link_voltage,
                system.braking_link_voltage
            ),
            (None, None, None)
        );
        assert_eq!(faults.len(), 1, "{faults:?}");
    }
}

#[test]
fn a_supply_system_given_again_takes_the_place_of_the_one_before() {
    let def = drive(
        "",
        "SupplySystem2: Volt=3000 MinV=2000 MaxVoltage=3900\nSupplySystem1: Volt=15000 MinV=10500 MaxVoltage=18500\n\
         SupplySystem2: Volt=1500 MinV=1000 MaxVoltage=1950",
    );
    let systems: Vec<_> = def.induction.supply_systems.iter().collect();
    let found: Vec<_> = systems
        .iter()
        .map(|one| (one.number, one.nominal_voltage))
        .collect();
    assert_eq!(found, [(2, 1500.0), (1, 15000.0)]);
}

#[test]
fn a_vehicle_with_other_motors_has_no_supply_systems() {
    let text = "Engine: EngineType=ElectricSeriesMotor\nSupplySystem1: Volt=1500 MinV=1000 MaxVoltage=1950\n";
    let (def, faults) = read(&format!("{}{text}", super::tests::WAGON));
    assert!(def.induction.supply_systems.is_empty());
    assert!(
        faults.iter().any(|fault| fault.contains("only a vehicle")),
        "{faults:?}"
    );
}

#[test]
fn a_trip_voltage_under_the_most_voltage_is_left_out() {
    let power = |trip: &str| {
        let text = super::tests::WAGON.replace("Vmax=120", "Vmax=120 PWR=5000");
        let line = format!("Power: EnginePower=CurrentCollector MaxVoltage=4600 MinV=2000 {trip}\n");
        read(&format!("{text}{line}"))
    };
    let (def, faults) = power("TripVoltage=4250");
    assert_eq!((def.power.trip_voltage, faults.len()), (0.0, 1));
    assert_eq!(trip_voltage(def.power.trip_voltage, 4600.0), 4800.0);
    let (def, faults) = power("TripVoltage=4650");
    assert_eq!((def.power.trip_voltage, faults.len()), (4650.0, 0));
    assert_eq!(trip_voltage(def.power.trip_voltage, 4600.0), 4650.0);
}

#[test]
fn the_air_the_weight_and_the_holding_brake_have_their_keys() {
    let text = super::tests::WAGON
        .replace("Mred=1600", "Mred=1600 MredWeight=No")
        .replace(
            "BVV=200",
            "BVV=200 HaulSupply=0.5 SuspVolume=400 SuspMinPress=6 SuspArea=0.2",
        )
        .replace(
            "BrakeDelays=GPR",
            "BrakeDelays=GPR HoldingSpeed=5 HoldingRelease=1.1",
        );
    let (def, faults) = read(&format!("{text}Blending: EdFadeRate=0.8 EdFadeDelay=0.6\n"));
    assert!(faults.is_empty(), "{faults:?}");
    assert!(!def.body.rotating_mass_weighs);
    let springs = &def.air.suspension;
    assert_eq!(
        (springs.volume, springs.min_pressure, springs.valve_area),
        (400.0, 6.0, 0.2)
    );
    assert_eq!(def.air.haul_supply, 0.5);
    assert_eq!(
        (def.brakes.holding.speed, def.brakes.holding.release_force),
        (5.0, 1.1)
    );
    let blending = &def.brakes.blending;
    assert_eq!((blending.ed_fade_rate, blending.ed_fade_delay), (0.8, 0.6));
}

#[test]
fn a_brake_with_a_lever_of_its_own_is_not_handed_over_by_the_time() {
    let text = super::tests::WAGON.replace("LocalBrake=", "SplitEDPneumaticBrake=Yes LocalBrake=");
    let blending = "Blending: EdFadeRate=0.7\n";
    // in whatever order the sections are
    for text in [format!("{blending}{text}"), format!("{text}{blending}")] {
        let (def, faults) = read(&text);
        assert!(def.brakes.dynamic.split_from_pneumatic);
        assert_eq!(def.brakes.blending.ed_fade_rate, 0.0);
        assert_eq!(faults.len(), 1, "{faults:?}");
        assert!(faults[0].to_string().contains("EdFadeRate ignored"), "{faults:?}");
    }
}

// the numbers out of range (tests/unit/test_fiz_bad_numbers.cpp)

/// The wagon with a section more, and what was told of it.
fn with_section(line: &str) -> (FizDef, Vec<String>) {
    read(&format!("{WAGON}{line}\n"))
}

#[test]
fn the_positions_of_the_lights_and_of_the_compressors_stay_within_their_tables() {
    for (size, [lights, default, compressors]) in
        [(-3, [0, 1, 0]), (40, [18, 18, 8]), (2_000_000_000, [18, 18, 8])]
    {
        let (def, faults) = with_section(&format!(
            "LightsList: Size={size} Default={size}\nendL\nCompressorList: Size={size} Default={size}\nendCL"
        ));
        assert_eq!(
            (def.lights.preset_positions, def.lights.default_preset),
            (lights, default)
        );
        let compressor = &def.air.compressor;
        assert_eq!(
            (compressor.preset_positions, compressor.default_preset),
            (compressors, compressors)
        );
        let told = |what: &str| faults.iter().any(|fault| fault.contains(what));
        assert!(
            told(&format!("LightsList: Size={size}")) && told(&format!("{lights} taken")),
            "{faults:?}"
        );
    }
    let (def, faults) = with_section("LightsList: Size=16 Default=4\nendL");
    assert_eq!((def.lights.preset_positions, def.lights.default_preset), (16, 4));
    assert!(faults.is_empty(), "{faults:?}");
}

#[test]
fn the_positions_of_the_controller_stay_within_their_table() {
    let positions = |given: i32, more: &str| {
        let text = WAGON.replacen("Cntrl.", &format!("Cntrl. MCPN={given}"), 1);
        read(&format!("{text}{more}\n")).0.control.main_positions
    };
    for (given, taken) in [(-1, 0), (50, 50), (5000, 63)] {
        assert_eq!(positions(given, ""), taken);
    }
    // a diesel has a shorter table
    for kind in ["DieselElectric", "DieselEngine"] {
        for (given, taken) in [(24, 24), (32, 32), (50, 32)] {
            assert_eq!(positions(given, &format!("Engine: EngineType={kind}")), taken);
        }
    }
}

#[test]
fn a_transmission_without_both_numbers_of_teeth_stays_1_to_1() {
    for teeth in ["79", "(p5)"] {
        let (def, faults) = with_section(&format!("Engine: EngineType=Dumb Trans={teeth}"));
        let transmission = &def.engine.transmission;
        assert_eq!(transmission.ratio, 1.0);
        assert_eq!(transmission.motor_teeth, Transmission::default().motor_teeth);
        assert!(
            faults.iter().any(|fault| fault.contains("expected the teeth")),
            "{faults:?}"
        );
    }
    let (def, _) = with_section("Engine: EngineType=Dumb Trans=18:79");
    assert_eq!(def.engine.transmission.ratio, 79.0 / 18.0);
}

#[test]
fn the_sizes_of_the_tables_of_the_inverters_are_checked() {
    for section in ["ffList:", "ffBrakeList:"] {
        let (_, faults) = with_section(&format!("{section} Size=40\nendff"));
        assert!(
            faults
                .iter()
                .any(|fault| fault.contains("Size=40") && fault.contains("33 taken")),
            "{faults:?}"
        );
    }
}

#[test]
fn without_their_keys_the_brake_the_sand_and_the_valve_are_as_before() {
    let def = drive("", "");
    let braking = &def.induction.braking;
    assert!(!braking.goes_on_with_inverters_out && braking.force_by_speed.is_empty());
    assert_eq!((braking.driver_limit, braking.emergency_pressure), (0.0, 0.0));
    assert!(def.induction.power_by_voltage.is_empty());
    assert_eq!(def.induction.traction.train_max_power, 0.0);
    assert!(def.body.sands_by_slip);
    assert_eq!(def.air.compressor.second_pressure, 0.0);
    let valve = &def.brakes.handle_settings;
    assert_eq!((valve.automatic_overload_pressure, valve.fill_rate), (0.0, 0.0));
    assert_eq!(def.control.universal_emergency_positions(), 0);
}

#[test]
fn the_options_of_the_electrodynamic_brake_are_read() {
    let keys = "EDInverterLoss=Proportional EDLimitPN=102 EDEmergencyOff=3.0 TrainPmax=4000";
    let def = drive(keys, "EDFList: Size=2\n120 60\n60 150\nEND-EDF");
    let braking = &def.induction.braking;
    assert!(braking.goes_on_with_inverters_out);
    assert_eq!((braking.driver_limit, braking.emergency_pressure), (102.0, 3.0));
    assert_eq!(def.induction.traction.train_max_power, 4000.0);
    assert_eq!(braking.force_by_speed.points(), [(60.0, 150.0), (120.0, 60.0)]);

    assert!(
        !drive("EDInverterLoss=Off", "")
            .induction
            .braking
            .goes_on_with_inverters_out
    );
    let (def, faults) = read(&format!("{WAGON}{ENGINE} EDInverterLoss=Half EDLimitPN=-5\n"));
    let braking = &def.induction.braking;
    assert!(!braking.goes_on_with_inverters_out && braking.driver_limit == 0.0);
    assert_eq!(faults.len(), 2, "{faults:?}");
}

#[test]
fn rows_of_the_curves_which_cannot_be_ones_are_left_out() {
    let curves = "EDFList: Size=4\n0 150\n-5 100\n50 -1\n100 50\nEND-EDF\n\
                  PvsU: Size=4\n2000 0\n2500 1.5\n3000 1\n3500\nEND-PVU";
    let (def, faults) = read(&format!("{WAGON}{ENGINE}\n{curves}\n"));
    let motors = &def.induction;
    assert_eq!(
        motors.braking.force_by_speed.points(),
        [(0.0, 150.0), (100.0, 50.0)]
    );
    assert_eq!(motors.power_by_voltage.points(), [(2000.0, 0.0), (3000.0, 1.0)]);
    assert!(faults.len() >= 4, "{faults:?}");
}

#[test]
fn a_second_compressor_and_the_sand_are_read() {
    let text = WAGON
        .replacen("Param.", "Param. AutoSand=No", 1)
        .replacen("Brake:", "Brake: MinCP2=7.5", 1);
    let (def, faults) = read(&text);
    assert!(faults.is_empty(), "{faults:?}");
    assert!(!def.body.sands_by_slip);
    assert_eq!(def.air.compressor.second_pressure, 7.5);
}

#[test]
fn only_a_k5p_valve_has_the_keys_of_its_release() {
    let valve = |kind: &str| {
        let keys = format!("Cntrl. BrakeHandle={kind} OMPAuto=0.2 BPFillRate=0.28");
        read(&WAGON.replacen("Cntrl.", &keys, 1))
    };
    let (def, faults) = valve("MHZ_K5P");
    let settings = &def.brakes.handle_settings;
    assert_eq!(
        (settings.automatic_overload_pressure, settings.fill_rate),
        (0.2, 0.28)
    );
    assert!(faults.is_empty(), "{faults:?}");
    let (_, faults) = valve("FV4a");
    assert!(
        faults
            .iter()
            .any(|fault| fault.contains("only BrakeHandle=MHZ_K5P")),
        "{faults:?}"
    );
}

#[test]
fn the_emergency_position_needs_one_without_power_above_it() {
    let brakes = "0 0 -1 -1 -1 1.0 1.0 0 1 0";
    let holds = "2 0 -1 0 0 0.0 0.0 2 3 1";
    let drives = |row: i32| format!("{row} 0 0 1 1 0.15 0.0 1 2 1");
    let universal = |motor: &str, kind: i32, key: &str, rows: &[&str]| {
        let last = rows.len() - 1;
        let keys = format!("Cntrl. EIMCtrlType={kind} MCPN={last} UniCtrlEmergency={key}");
        let text = WAGON.replacen("Cntrl.", &keys, 1);
        let rows = rows.join("\n");
        let more = format!("Engine: EngineType={motor}\nUCList: Size={last}\n{rows}\nEND-UCL\n");
        let (def, faults) = read(&format!("{text}{more}"));
        (def.control, faults)
    };
    let motors = "ElectricInductionMotor";
    let rows = [brakes, "1 0 -1 0 -1 0.0 0.25 2 2 0", holds, &drives(3)];
    for (motor, key, kind) in [
        (motors, "BrakePipe", UniversalEmergency::BrakePipe),
        (motors, "Blending", UniversalEmergency::Blending),
        // nothing blends the brakes of these
        ("None", "Blending", UniversalEmergency::BrakePipe),
        ("DieselEngine", "Blending", UniversalEmergency::BrakePipe),
    ] {
        let (read, faults) = universal(motor, 3, key, &rows);
        assert_eq!(read.universal.emergency, kind, "{motor} {key}");
        assert_eq!(read.universal_emergency_positions(), 1);
        assert_eq!(read.universal.no_power_position, 2);
        // a car without an engine has the key as a part of its unit
        let told = faults.iter().any(|fault| fault.contains("taken as BrakePipe"));
        assert_eq!(told, motor == "DieselEngine", "{faults:?}");
    }
    // another controller, a word which isn't one, and a row 1 which gives power
    let first = drives(1);
    for (kind, key, rows) in [
        (2, "BrakePipe", &rows[..]),
        (3, "Yes", &rows[..]),
        (3, "BrakePipe", &[brakes, &first, &first][..]),
    ] {
        let (read, faults) = universal(motors, kind, key, rows);
        assert_eq!(read.universal_emergency_positions(), 0, "{kind} {key}");
        assert!(
            faults.iter().any(|fault| fault.contains("UniCtrlEmergency")),
            "{faults:?}"
        );
    }
}

/// A diesel-electric with more keys in `Cntrl.` and `Engine:` and more lines after it.
fn diesel_electric(switches: &str, drive: &str, more: &str) -> (FizDef, Vec<String>) {
    let switches = format!("Cntrl. BrakeSystem=Pneumatic MCPN=11 {switches}");
    let drive = format!("Engine: EngineType=DieselElectric {drive}");
    read(&format!("{WAGON}{switches}\n{drive}\n{more}\n"))
}

#[test]
fn the_motor_and_the_shunted_curves_of_a_generator_are_read() {
    let more = "DEMotor: FluxSat=13.371 FluxKnee=192.84 Resistance=0.2088 BrushDrop=0 FieldShare1=0.285\n\
                DEGenUI:\n6 0 365.7\n6 1686 0\nEND-DGU\nDEGenUIShunt:\n6 1686 0\n6 0 378.5\nEND-DGUS\n\
                DEGenUIEmergency:\n6 0 274.3\nEND-DGUE";
    let keys = "ShuntButtonFirst=6 ShuntButtonLast=7 SecurityEngineIdle=Yes";
    let (def, faults) = diesel_electric("SCPN=1 AutoRelay=No", keys, more);
    let told: Vec<_> = faults
        .iter()
        .filter(|fault| fault.contains("DEMotor") || fault.contains("Shunt"))
        .collect();
    assert!(told.is_empty(), "{told:?}");
    assert!(def.diesel_electric.security_engine_idle);
    assert_eq!(
        (def.control.shunt_button_first, def.control.shunt_button_last),
        (6, 7)
    );
    let generator = &def.diesel_electric.generator;
    assert_eq!(generator.curves[6], [(0.0, 365.7), (1686.0, 0.0)]);
    assert_eq!(generator.shunted_curves[6], [(0.0, 378.5), (1686.0, 0.0)]);
    assert_eq!(generator.emergency_curves[6], [(0.0, 274.3)]);
    assert!(generator.motor.is_defined());
    assert_eq!(generator.field_shares, [0.285]);
    let (plain, _) = diesel_electric("", "", "");
    assert!(!plain.diesel_electric.security_engine_idle);
    assert_eq!(plain.diesel_electric.generator, DieselGenerator::default());
}

#[test]
fn what_the_keys_of_the_shunting_and_of_the_motor_need_is_told() {
    let button = "ShuntButtonFirst=6 ShuntButtonLast=7";
    let curve = "DEGenUI:\n6 0 365.7\nEND-DGU";
    for (switches, drive, more, wanted) in [
        (
            "SCPN=1",
            "ShuntButtonFirst=6 ShuntButtonLast=5",
            "",
            "ShuntButtonFirst=6 ShuntButtonLast=5",
        ),
        ("SCPN=1 AutoRelay=Yes", button, "", "expected AutoRelay=No"),
        ("SCPN=1 CoupledCtrl=Yes", button, "", "with CoupledCtrl=Yes"),
        ("SCPN=0", button, "", "no stage of field shunting"),
        (
            "SCPN=1",
            "ShuntButtonFirst=6 ShuntButtonLast=12",
            "",
            "over the last position",
        ),
        (
            "SCPN=1",
            "",
            "DEGenUIShunt:\n6 0 378.5\nEND-DGUS",
            "DEGenUIShunt: without DEGenUI",
        ),
        (
            "SCPN=1",
            "",
            "DEMotor: FluxSat=13 Resistance=0.2 FieldShare1=0.3",
            "DEMotor: without DEGenUI",
        ),
        ("SCPN=1", "", "DEMotor: FluxSat=13", "DEMotor: needs a curve"),
        (
            "SCPN=1",
            "",
            "DEMotor: FluxSat=13 Resistance=0.2 FieldShare1=1.5",
            "DEMotor: FieldShare1=1.5",
        ),
    ] {
        let more = if wanted.contains("without DEGenUI") {
            more.to_owned()
        } else {
            format!("{more}\n{curve}")
        };
        let (_, faults) = diesel_electric(switches, drive, &more);
        assert!(
            faults.iter().any(|fault| fault.contains(wanted)),
            "{wanted}: {faults:?}"
        );
    }
}

#[test]
fn the_reducers_of_the_wipers_are_read() {
    let wipers = |keys: &str| {
        wagon(&format!(
            "WiperList: Size=2 {keys}\n0 1.0 0.0 0.5\n3 1.0 0.0 0.5\nendwl\n"
        ))
        .wipers
    };
    let reduced = wipers("Drive=Pneumatic MinPress=1.5 ReducerMax=5.0");
    assert_eq!((reduced.min_pressure, reduced.reducer_max_pressure), (1.5, 5.0));
    assert_eq!(wipers("Drive=Pneumatic").reducer_max_pressure, 0.0);
}
