// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_definition.cpp, tests/unit/test_fiz.cpp, tests/unit/test_fiz_bad_numbers.cpp, tests/unit/test_cntrl.cpp, tests/unit/test_dimmer.cpp, tests/unit/test_motor_param_bounds.cpp, tests/unit/test_lights_preset_cablight.cpp
#![allow(clippy::float_cmp)] // the numbers are those of the text

use proptest::prelude::*;
use rsz_text::{Diagnostics, MemoryFiles, NoFiles, Severity};

use super::*;

/// A coach made up for the tests.
pub(super) const WAGON: &str = "\
Param. Category=train M=42200 Mred=1600 Vmax=120
Load: MaxLoad=10 LoadQ=pieces LoadAccepted=passengers
Dimensions: L=26.8 H=4 W=2.8 Cx=0.2
Wheels: D=0.96 Tw=1.435 Axle=2'2' Ad=2.5 Bd=17.2 Rmin=100
Brake: BrakeValve=ESt3 Size=16 NBpA=4 MBF=44 MaxBP=3.8 BCN=2 BCR=0.2 BCD=0.15 BCM=8 BCS=1.4 BSA=4 BM=P10-Bgu BVV=200
BuffCoupl. CType=Screw kB=9000 DmaxB=0.11 FmaxB=320 kC=4500 DmaxC=0.1 FmaxC=850 beta=0.5 AllowedFlag=115
Cntrl. BrakeSystem=Pneumatic LocalBrake=ManualBrake BrakeDelays=GPR

";

pub(super) fn read(text: &str) -> (FizDef, Vec<String>) {
    let diagnostics = Diagnostics::default();
    let def = read_fiz_text(&NoFiles, "", "test.fiz", text, &diagnostics);
    let faults = diagnostics
        .list()
        .into_iter()
        .filter(|fault| fault.severity > Severity::Info);
    (def, faults.map(|fault| fault.to_string()).collect())
}

/// The wagon with more lines, which must have no faults.
pub(super) fn wagon(more: &str) -> FizDef {
    let (def, faults) = read(&format!("{WAGON}{more}"));
    assert!(faults.is_empty(), "{faults:?}");
    def
}

fn near(value: f64, expected: f64) -> bool {
    (value - expected).abs() <= 1e-5 * (1.0 + expected.abs())
}

#[test]
fn a_wagon_has_the_values_of_its_file() {
    let def = wagon("");
    assert_eq!(def.body.empty_mass, 42200.0);
    assert_eq!(def.body.max_speed, 120.0);
    assert_eq!(def.body.length, 26.8);
    assert_eq!(def.wheels.diameter, 0.96);
    assert_eq!((def.wheels.axles, def.wheels.powered_axles), (4, 0));
    assert_eq!(def.brakes.max_cylinder_pressure.loaded, 3.8);
    assert_eq!(def.brakes.system, BrakeSystem::Pneumatic);
    assert_eq!(def.brakes.local, LocalBrakeKind::Manual);
    assert_eq!(def.couplers[End::Rear].kind, CouplerKind::Screw);
    assert_eq!(def.couplers[End::Rear].allowed.0, 115);
    assert_eq!(def.couplers[End::Front].buffer_stiffness, 9_000_000.0);
    assert_eq!(def.load.accepted[0].name, "passengers");
}

#[test]
fn comments_and_hashes_are_left_out_and_spaces_and_returns_dont_matter() {
    let text = format!("// Param: M=11111\nParam. M=22222 # a note\n   {WAGON}").replace('\n', "\r\n");
    let (def, faults) = read(&text);
    assert_eq!(def.body.empty_mass, 42200.0);
    assert_eq!(def.body.max_speed, 120.0);
    assert_eq!(def.brakes.max_cylinder_pressure.loaded, 3.8);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains('#') && faults[0].contains("test.fiz"));
}

#[test]
fn an_include_may_have_its_end_on_the_next_line() {
    let mut files = MemoryFiles::default();
    files.insert("fox/base.inc", format!("{WAGON}\n"));
    let faults = |text: &str| {
        let diagnostics = Diagnostics::default();
        let def = read_fiz_text(&files, "fox/", "test.fiz", text, &diagnostics);
        assert_eq!(def.body.empty_mass, 42200.0);
        let faults = diagnostics.list().into_iter();
        faults.map(|fault| fault.to_string()).collect::<Vec<_>>()
    };
    assert_eq!(faults("include base.inc\nend"), [""; 0]);
    assert_eq!(faults("include base.inc\r\nend\r\n"), [""; 0]);
    assert_eq!(
        faults("include base.inc"),
        ["test.fiz:1: warning: the include has no \"end\""]
    );
    // the original takes it for a row of the table which is open
    let open = faults("include base.inc end\nDList: Size=1\nend");
    let is_of_table = |fault: &String| fault.starts_with("test.fiz:3: warning: DList: ");
    assert!(!open.is_empty() && open.iter().all(is_of_table), "{open:?}");
}

#[test]
fn a_vehicle_may_have_no_coupler() {
    let text = WAGON.replace("CType=Screw", "CType=None");
    let (def, faults) = read(&text);
    assert_eq!(def.couplers[End::Rear].kind, CouplerKind::None);
    assert!(faults.is_empty(), "{faults:?}");
    let (def, faults) = read(&WAGON.replace("CType=Screw", "CType=Scrow"));
    assert_eq!(def.couplers[End::Rear].kind, CouplerKind::None);
    assert_eq!(faults.len(), 1);
}

#[test]
fn a_section_given_again_goes_over_what_was_there() {
    let def = wagon("Param. Category=train M=60000\n");
    // a speed which isn't given is 0, and not what it was
    assert_eq!((def.body.empty_mass, def.body.max_speed), (60000.0, 0.0));
    assert_eq!(def.body.length, 26.8);
}

#[test]
fn a_misspelt_section_and_key_are_warnings() {
    let (_, faults) = read(&format!("Brakes: MBF=30\nDimensions: Lenght=3\n{WAGON}"));
    assert_eq!(faults.len(), 2, "{faults:?}");
    assert!(
        faults.iter().any(|fault| fault.contains("Brakes:"))
            && faults.iter().any(|fault| fault.contains("Lenght")),
        "{faults:?}"
    );
}

#[test]
fn a_file_without_a_vehicle_is_an_error() {
    let diagnostics = Diagnostics::default();
    read_fiz_text(
        &NoFiles,
        "",
        "part.fiz",
        "Engine: EngineType=Dumb\n",
        &diagnostics,
    );
    assert!(diagnostics.has_errors());
}

#[test]
fn includes_are_read_with_their_parameters() {
    let mut files = MemoryFiles::default();
    files.insert("dynamic/a/car.fiz", format!("{WAGON}include doors.inc 0.7 end\n"));
    files.insert(
        "dynamic/a/doors.inc",
        "Doors: OpenCtrl=DriverCtrl OpenSpeed=(p1)\n",
    );
    let diagnostics = Diagnostics::default();
    let def = read_fiz(&files, "dynamic/a/", "car.fiz", &diagnostics).unwrap();
    assert!(diagnostics.is_empty(), "{:?}", diagnostics.list());
    assert_eq!(def.doors.open_control, DoorControl::Driver);
    assert_eq!(def.doors.open_rate, 0.7);
    assert!(read_fiz(&files, "dynamic/a/", "none.fiz", &diagnostics).is_err());
}

#[test]
fn a_load_offset_which_is_no_number_keeps_the_one_before() {
    let (def, faults) = read(&format!(
        "Load: LoadAccepted=coal,sand,gravel LoadMinOffset=0.5,lots\n{}",
        WAGON.replace("LoadAccepted=passengers", "")
    ));
    let offsets: Vec<f32> = def.load.accepted.iter().map(|load| load.min_offset).collect();
    assert_eq!(offsets, [0.5, 0.5, 0.5]);
    assert_eq!(faults.len(), 1, "{faults:?}");
    assert!(faults[0].contains("lots"));

    let def = wagon("Load: LoadAccepted=coal,sand LoadMinOffset=0.25,-0.1\n");
    // a second section adds to the first
    let offsets: Vec<f32> = def.load.accepted.iter().map(|load| load.min_offset).collect();
    assert_eq!(offsets, [0.0, 0.25, -0.1]);
}

#[test]
fn a_door_permit_which_is_no_number_is_0() {
    let (def, faults) = read(&format!(
        "{WAGON}Doors: DoorPermitList=1|both|3 DoorPermitListDefault=3\n"
    ));
    assert_eq!(def.doors.permit_presets, [1, 0, 3]);
    assert_eq!(def.doors.permit_preset, 2);
    assert!(faults.iter().any(|fault| fault.contains("both")), "{faults:?}");
}

#[test]
fn a_speed_button_which_is_no_number_keeps_its_speed() {
    let (def, faults) = read(&format!(
        "{WAGON}SpeedControl: SpeedCtrl=Yes SpeedButtons=35|fast|55\n"
    ));
    assert_eq!(def.control.speed_control.buttons[..4], [35.0, 40.0, 55.0, 60.0]);
    assert!(faults.iter().any(|fault| fault.contains("fast")), "{faults:?}");
}

#[test]
fn the_brake_delays_come_from_their_keys() {
    let def = wagon("Cntrl. BrakeSystem=Pneumatic BDelay1=10 BDelay2=20 BDelay3=30 BDelay4=40\n");
    assert_eq!(def.brakes.delays, [10.0, 20.0, 30.0, 40.0]);
}

#[test]
fn the_relays_of_a_multiple_unit_start_on_their_own() {
    let starts = |more: &str| {
        let starts = wagon(more).control.starts;
        (starts.ground_relay, starts.converter_overload_relay)
    };
    let cntrl = "Cntrl. BrakeSystem=Pneumatic";
    assert_eq!(
        starts(&format!("Param. Category=train Type=ezt\n{cntrl}\n")),
        (Start::Automatic, Start::Converter)
    );
    assert_eq!(starts(&format!("{cntrl}\n")), (Start::Manual, Start::Manual));
    let given = "GroundRelayStart=Manual ConverterOverloadRelayStart=Automatic";
    assert_eq!(
        starts(&format!("Param. Category=train Type=ezt\n{cntrl} {given}\n")),
        (Start::Manual, Start::Automatic)
    );
}

#[test]
fn the_dimmer_starts_within_its_list() {
    let dimmer = |rows: &str, default: i32| {
        wagon(&format!(
            "DimmerList: DefaultPos={default} Cycle=yes\n{rows}endDimmerList\n"
        ))
        .lights
    };
    let lights = dimmer("no no no\nno yes no\n", 7);
    assert_eq!(lights.default_dimmer, 1);
    assert!(lights.dimmer[1].dimmed && lights.dimmer_cycles);
    let lights = dimmer("", 3);
    assert!(lights.dimmer.is_empty());
    assert_eq!(lights.default_dimmer, 0);
    // the headlights and the dimmed ones, if the file says nothing
    assert_eq!(wagon("").lights.dimmer.len(), 2);
}

#[test]
fn a_stage_of_shunting_over_the_table_is_kept_as_it_is_read() {
    let def = wagon(
        "Cntrl. BrakeSystem=Pneumatic SCIM=1\n\nRList: Size=1 RVent=no\n0 0 0 0 0\n1 5.0 1 4 0 20\nEND-RL\n",
    );
    assert_eq!(def.series.resistors[1].shunt_stage, 20);
}

#[test]
fn rows_of_the_lights_reach_their_table() {
    let def = wagon("LightsList: Size=2 Default=1\n0 0\n21 0\nendL\n");
    assert_eq!((def.lights.preset_positions, def.lights.default_preset), (2, 1));
    assert_eq!((def.lights.presets[1].front, def.lights.presets[1].rear), (21, 0));
}

#[test]
fn the_third_column_of_the_lights_is_the_light_of_the_cab() {
    let rows = "0 0 0\n17 17\n17 17 1\n17 17 3\n17 0 -1\n38 38 / A\n";
    let def = wagon(&format!("LightsList: Size=6 Default=1\n{rows}endL\n"));
    let cab: Vec<Option<i32>> = def.lights.presets.iter().map(|preset| preset.cab_light).collect();
    assert_eq!(cab, [Some(0), None, Some(1), Some(3), None, None]);
    assert_eq!(
        (def.lights.presets[5].front, def.lights.presets[5].rear),
        (38, 38)
    );
}

#[test]
fn the_positions_of_the_compressor_hold_fractions() {
    let def = wagon("CompressorList: Size=3 Default=1\n2 2 1 1\n1 1 1 1\n2 1 0.9 0.9\nendCL\n");
    let compressor = &def.air.compressor;
    assert_eq!(compressor.preset_positions, 3);
    assert_eq!(
        (compressor.preset(3).min_factor, compressor.preset(3).max_factor),
        (0.9, 0.9)
    );
    assert_eq!(
        (compressor.preset(0).allow, compressor.preset(0).max_factor),
        (0.0, 1.0)
    );
    assert_eq!(compressor.preset(9), CompressorPreset::default());
    assert_eq!(compressor.preset(-1), CompressorPreset::default());
}

#[test]
fn the_compressor_can_have_other_limits_for_the_rear_cab() {
    let def = wagon("Brake: BrakeValve=ESt3 MinCP=7 MaxCP=8.7 MinCP_B=5 MaxCP_B=6\n");
    let compressor = &def.air.compressor;
    assert!(compressor.cab_dependent);
    assert_eq!(
        (compressor.min_pressure_cab_a, compressor.max_pressure_cab_a),
        (7.0, 8.7)
    );
    assert_eq!(
        (compressor.min_pressure_cab_b, compressor.max_pressure_cab_b),
        (5.0, 6.0)
    );
}

#[test]
fn the_power_of_an_induction_motor_goes_by_the_speed() {
    let def = wagon("PmaxList: Size=3\n0 1000\n100 5600\n50 3000\nEND-PML\n");
    assert_eq!(
        def.induction.max_power.points(),
        [(0.0, 1000.0), (50.0, 3000.0), (100.0, 5600.0)]
    );
}

#[test]
fn the_headlights_have_a_colour_and_a_brightness() {
    let keys = "LampRed=248 LampGreen=221 LampBlue=111 DimmedMultiplier=0.4 NormalMultiplier=0.9";
    let lights = wagon(&format!("Headlights: {keys}\n")).lights.headlights;
    assert_eq!((lights.red, lights.green, lights.blue), (248, 221, 111));
    assert!(near(lights.dimmed, 0.4) && near(lights.normal, 0.9));
}

#[test]
fn the_table_of_the_brake_handle_ends_at_an_empty_line() {
    let table = "Cntrl. BrakeSystem=Pneumatic BCPN=2 BrakeHandle=FV4a\n-1 0.6 -1 12 P\n0 0.5 -1 9 P\n1 0.43 -1 9 P\n2 0 -1 18 P\n\n";
    let brakes = wagon(table).brakes;
    assert_eq!(brakes.handle, HandleKind::FV4a);
    assert_eq!(brakes.pressure_table[&1].pipe, 0.43);
    assert_eq!(brakes.pressure_table[&-1].flow_speed, 12.0);
}

#[test]
fn a_table_doesnt_grow_past_the_room_of_the_original() {
    let rows = "0 1.0 1 1 0\n".repeat(500);
    let diagnostics = Diagnostics::default();
    let text = format!("{WAGON}RList: Size=500\n{rows}END-RL\n");
    let def = read_fiz_text(&NoFiles, "", "test.fiz", &text, &diagnostics);
    assert!(def.series.resistors.len() <= 65);
    assert!(diagnostics.len() < 50, "{:?}", diagnostics.list().last());
}

/// Every word in quotes in the source of this module: the names of sections, keys, and values.
fn words() -> Vec<&'static str> {
    let sources = [
        include_str!("mod.rs"),
        include_str!("body.rs"),
        include_str!("brakes.rs"),
        include_str!("control.rs"),
        include_str!("couplers.rs"),
        include_str!("dieselelectric.rs"),
        include_str!("doors.rs"),
        include_str!("electric.rs"),
        include_str!("engine.rs"),
        include_str!("lights.rs"),
        include_str!("power.rs"),
        include_str!("circuit/mod.rs"),
        include_str!("circuit/read.rs"),
        include_str!("circuit/selective.rs"),
    ];
    let quoted = sources
        .iter()
        .flat_map(|source| source.split('"').skip(1).step_by(2));
    quoted
        .filter(|word| !word.is_empty() && !word.contains([' ', '{', '\n']))
        .collect()
}

fn line() -> impl Strategy<Value = String> {
    let words = words();
    let opening: Vec<&'static str> = words
        .iter()
        .copied()
        .filter(|word| word.ends_with([':', '.']) || word.starts_with("END-") || word.starts_with("end"))
        .collect();
    let word = proptest::sample::select(words);
    let value = prop_oneof![
        word.clone().prop_map(str::to_owned),
        any::<i64>().prop_map(|number| number.to_string()),
        (-40..200_i32).prop_map(|number| number.to_string()),
        any::<f64>().prop_map(|number| number.to_string()),
        "[0-9|:,.'A-Za-z-]{0,8}",
    ];
    let pairs = proptest::collection::vec((word, value.clone()), 0..6);
    prop_oneof![
        3 => (proptest::sample::select(opening), pairs).prop_map(|(section, pairs)| {
            pairs.iter().fold(section.to_owned(), |line, (key, value)| format!("{line} {key}={value}"))
        }),
        3 => proptest::collection::vec(value, 0..12).prop_map(|row| row.join(" ")),
        1 => ".{0,60}",
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn no_text_breaks_the_reader(text in "(?s).{0,400}") {
        read(&text);
    }

    #[test]
    fn no_values_break_the_reader(lines in proptest::collection::vec(line(), 0..60)) {
        read(&lines.join("\n"));
    }
}
