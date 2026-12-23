// SPDX-License-Identifier: MPL-2.0
//! Trains made by dice, whose drivers work all their switches at random: scenarios in the format of tools/cpp-reference, so
//! that the original can be given the very same ones.

use std::fmt::Write as _;
use std::sync::Arc;

use rsz_physics::VehicleDefinition;

/// Dice which are the same everywhere (splitmix64).
pub struct Dice(pub u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, count: usize) -> usize {
        (self.next() % count.max(1) as u64) as usize
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1_u64 << 53) as f64
    }

    fn chance(&mut self, share: f64) -> bool {
        self.unit() < share
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }

    /// Of a range, with a thousandth of it as the step, so that its text is short.
    fn range(&mut self, low: f64, high: f64) -> f64 {
        let value = low + (high - low) * self.below(1001) as f64 / 1000.0;
        (value * 1e4).round() / 1e4
    }
}

/// What an operation is given.
enum Given {
    Of(&'static [&'static str]),
    Whole(i32, i32),
    Real(f64, f64),
    /// A range of the train, or none, which is the whole.
    Scope,
}
use Given::{Of, Real, Scope, Whole};

const ON: Given = Of(&["on", "on", "off"]);
const END: Given = Of(&["front", "rear"]);
const SIDE: Given = Of(&["left", "right"]);
const VALVE: Given = Of(&[
    "none",
    "enable",
    "enable",
    "disable",
    "enable_on",
    "enable_off",
    "disable_on",
    "disable_off",
]);

/// The operations of the program, each as often as it stands here.
const OPERATIONS: &[(&str, &[Given])] = &[
    ("IncMainCtrl", &[Whole(1, 3)]),
    ("IncMainCtrl", &[Whole(1, 1)]),
    ("IncMainCtrl", &[Whole(1, 1)]),
    ("IncMainCtrl", &[Whole(1, 1)]),
    ("IncMainCtrl", &[Whole(1, 1)]),
    ("DecMainCtrl", &[Whole(1, 3)]),
    ("DecMainCtrl", &[Whole(1, 1)]),
    ("IncScndCtrl", &[Whole(1, 2)]),
    ("IncScndCtrl", &[Whole(1, 1)]),
    ("DecScndCtrl", &[Whole(1, 2)]),
    ("DirectionForward", &[]),
    ("DirectionForward", &[]),
    ("DirectionBackward", &[]),
    (
        "BrakeLevelSet",
        &[Of(&["bh_FS", "bh_RP", "bh_NP", "bh_MB", "bh_FB", "bh_EB"])],
    ),
    ("BrakeLevelSet", &[Real(-2.0, 10.0)]),
    ("BrakeLevelAdd", &[Real(-2.0, 2.0)]),
    ("IncLocalBrakeLevel", &[Real(0.0, 4.0)]),
    ("DecLocalBrakeLevel", &[Real(0.0, 10.0)]),
    ("IncManualBrakeLevel", &[Whole(1, 10)]),
    ("DecManualBrakeLevel", &[Whole(1, 20)]),
    ("IncDynamicBrakeLevel", &[Real(0.0, 2.0)]),
    ("DecDynamicBrakeLevel", &[Real(0.0, 2.0)]),
    ("DynamicBrakeLevelSet", &[Real(0.0, 1.0)]),
    ("DynamicBrakeSwitch", &[ON]),
    ("EpFuseSwitch", &[ON]),
    ("SpringBrakeActivate", &[ON]),
    ("SpringBrakeShutOff", &[ON]),
    ("SpringBrakeRelease", &[]),
    ("ReleaseSpringBrake", &[]),
    ("AlarmChainSwitch", &[ON]),
    ("RadiostopSwitch", &[ON]),
    ("AntiSlippingButton", &[]),
    ("BrakeReleaser", &[Whole(0, 1)]),
    ("UniversalBrakeButton", &[Whole(0, 2), Whole(0, 1)]),
    ("SwitchEPBrake", &[Whole(0, 1)]),
    (
        "BrakeDelaySwitch",
        &[Of(&["bdelay_G", "bdelay_P", "bdelay_R", "bdelay_M"])],
    ),
    ("IncBrakeMult", &[]),
    ("DecBrakeMult", &[]),
    ("SetBrakeOperatingMode", &[Of(&["1", "2", "4", "8"])]),
    ("SetBrakeStatus", &[Of(&["0", "128"])]),
    ("ForceEmptiness", &[]),
    ("FillPipe", &[Real(0.0, 6.0)]),
    ("FillMainPipe", &[Real(0.0, 10.0)]),
    ("FillMainReservoir", &[Real(0.0, 10.0)]),
    ("SandboxManual", &[ON, Scope]),
    ("SandboxAuto", &[ON, Scope]),
    ("SandboxAutoAllow", &[ON]),
    ("Sandbox", &[ON, Scope]),
    ("MaxCurrentSwitch", &[ON, Scope]),
    ("MinCurrentSwitch", &[ON]),
    ("AutoRelaySwitch", &[ON]),
    ("CutOffEngine", &[]),
    ("EmergencyMotorsSwitch", &[ON]),
    ("EmergencyExcitationSwitch", &[ON]),
    ("AddPulseForce", &[Whole(-1, 3)]),
    ("SpeedCtrlSwitch", &[ON]),
    ("SpeedCtrlInc", &[]),
    ("SpeedCtrlDec", &[]),
    ("SpeedCtrlPowerInc", &[]),
    ("SpeedCtrlPowerDec", &[]),
    ("SpeedCtrlButton", &[Whole(0, 9)]),
    ("SecuritySystemReset", &[]),
    ("SecuritySystemReset", &[]),
    ("cabsignal_reset", &[]),
    ("SetWarningSignal", &[Whole(0, 7)]),
    ("BatterySwitch", &[ON, Scope]),
    ("CabActivisation", &[ON]),
    ("CabDeactivisation", &[ON]),
    ("PulleeModeSwitch", &[ON]),
    ("MainSwitch", &[ON, Scope]),
    ("MainSwitch", &[Of(&["on"])]),
    ("ConverterSwitch", &[ON, Scope]),
    ("CompressorSwitch", &[ON, Scope]),
    ("ChangeCompressorPreset", &[Whole(-1, 1), Scope]),
    ("HeatingSwitch", &[ON, Scope]),
    ("FuseOn", &[Scope]),
    ("RelayReset", &[Whole(0, 255), Scope]),
    ("UniversalResetButton", &[Whole(0, 2), Scope]),
    ("OperatePantographsValve", &[VALVE, Scope]),
    ("OperatePantographValve", &[END, VALVE, Scope]),
    ("DropAllPantographs", &[ON, Scope]),
    ("PantographCompressor", &[ON]),
    ("PantographsToMainReservoir", &[ON]),
    ("WaterPumpBreakerSwitch", &[ON, Scope]),
    ("WaterPumpSwitch", &[ON, Scope]),
    ("WaterHeaterBreakerSwitch", &[ON, Scope]),
    ("WaterHeaterSwitch", &[ON, Scope]),
    ("WaterCircuitsLinkSwitch", &[ON, Scope]),
    ("FuelPumpSwitch", &[ON, Scope]),
    ("OilPumpSwitch", &[ON, Scope]),
    ("MotorBlowersSwitch", &[ON, END, Scope]),
    ("MotorBlowersSwitchOff", &[ON, END, Scope]),
    ("CompartmentLightsSwitch", &[ON, Scope]),
    ("GensetSwitch", &[ON, Scope]),
    ("TractionModeSwitch", &[Of(&["catenary", "genset"])]),
    ("dizel_HeatSet", &[Real(0.0, 1.0)]),
    ("PermitDoors", &[SIDE, ON, Scope]),
    ("OperateDoors", &[SIDE, ON, Scope]),
    ("LockDoors", &[ON, Scope]),
    ("PermitDoorStep", &[ON, Scope]),
    ("signal_departure", &[ON, Scope]),
    ("Dettach", &[END]),
    ("Attach", &[END, Of(&["1", "3", "7", "55", "255"])]),
];

/// Those the program lacks: only for a run without the original, or for one with them added.
const MORE: &[(&str, &[Given])] = &[
    ("RunCommand", &[WIRE, VALUE, VALUE]),
    ("RunCommand", &[WIRE, VALUE, VALUE]),
    ("PutCommand", &[WIRE, VALUE, VALUE]),
    ("PutCommand", &[WIRE, VALUE, VALUE]),
    ("ChangeDoorPermitPreset", &[Whole(-1, 1), Scope]),
    ("ChangeDoorControlMode", &[ON, Scope]),
    ("CurrentSwitch", &[ON]),
    ("CabActivisationAuto", &[ON]),
    ("CabDeactivisationAuto", &[ON]),
    ("FuelPumpSwitchOff", &[ON, Scope]),
    ("OilPumpSwitchOff", &[ON, Scope]),
    ("WaterPumpSwitchOff", &[ON, Scope]),
    ("CompartmentLightsSwitchOff", &[ON, Scope]),
    ("ChangeCab", &[Whole(-1, 1)]),
    ("SetAnPos", &[Real(0.0, 1.0)]),
    ("ShuntMode", &[ON]),
    ("SetLightsPos", &[Whole(0, 6)]),
    ("SetDimmerPosition", &[Whole(0, 2)]),
    ("SetRVentForceOn", &[ON]),
    ("ForceLineContactorsOpen", &[ON]),
    ("SetIndependentPosition", &[Real(0.0, 1.0)]),
    ("acknowledge_press", &[]),
    ("acknowledge_release", &[]),
    (
        "AssignLoad",
        &[Of(&["coal", "passengers", "pantstate"]), Real(0.0, 80.0)],
    ),
    ("LoadStep", &[Real(0.0, 5.0)]),
];

const VALUE: Given = Of(&["0", "1", "1", "-1", "2", "5", "0.5"]);
/// The commands of the control cable.
const WIRE: Given = Of(&[
    "MainCtrl",
    "ScndCtrl",
    "EIMIC",
    "SpeedCntrl",
    "SpeedCtrlUnit.Parking",
    "Direction",
    "AutoRelaySwitch",
    "MaxCurrentSwitch",
    "MinCurrentSwitch",
    "RelayReset",
    "CabActivisation",
    "CabSignal",
    "DepartureSignal",
    "TractionMode",
    "Brake",
    "Emergency_brake",
    "BrakeDelay",
    "BrakeReleaser",
    "SpringBrakeActivate",
    "EpFuseSwitch",
    "Sandbox",
    "SandboxAutoAllow",
    "CompressorSwitch",
    "CompressorPreset",
    "ConverterSwitch",
    "BatterySwitch",
    "MainSwitch",
    "HeatingSwitch",
    "GensetSwitch",
    "GensetFuel",
    "PantValve",
    "PantsValve",
    "PantAllDown",
    "CompartmentLightsSwitch",
    "CompartmentLightsSwitchOff",
    "WaterPumpBreakerSwitch",
    "WaterPumpSwitch",
    "WaterPumpSwitchOff",
    "WaterHeaterBreakerSwitch",
    "WaterHeaterSwitch",
    "WaterCircuitsLinkSwitch",
    "FuelPumpSwitch",
    "FuelPumpSwitchOff",
    "OilPumpSwitch",
    "OilPumpSwitchOff",
    "MotorBlowersFrontSwitch",
    "MotorBlowersFrontSwitchOff",
    "MotorBlowersRearSwitch",
    "MotorBlowersRearSwitchOff",
    "DoorOpen",
    "DoorClose",
    "DoorLock",
    "DoorMode",
    "DoorPermit",
    "DoorStep",
    "SetDamage",
    "nothing",
]);

/// What makes most vehicles ready, a round of it each second.
const READY: &[&str] = &[
    "BatterySwitch on",
    "CabActivisation",
    "OilPumpSwitch on",
    "WaterPumpBreakerSwitch on",
    "WaterPumpSwitch on",
    "FuelPumpSwitch on",
    "PantographsToMainReservoir off",
    "PantographCompressor on",
    "OperatePantographsValve enable",
    "OperatePantographValve rear enable",
    "DirectionForward",
    "RelayReset 255",
    "MainSwitch on",
    "ConverterSwitch on",
    "CompressorSwitch on",
    "MotorBlowersSwitch on front",
    "MotorBlowersSwitch on rear",
    "SecuritySystemReset",
];

/// A vehicle by its path below `dynamic`.
pub type Kind = (String, Arc<VehicleDefinition>);

/// A train with the vehicle at `first` of a list at its head or its end, for `duration` seconds. `more` works the switches
/// too which the program has no operations for.
pub fn scenario(kinds: &[Kind], first: usize, seed: u64, duration: f64, more: bool) -> String {
    let operations: Vec<_> = OPERATIONS.iter().chain(if more { MORE } else { &[] }).collect();
    let mut dice = Dice(seed ^ (first as u64).wrapping_mul(0x5851_f42d_4c95_7f2d));
    let dice = &mut dice;
    let mut text = String::new();
    let mut line = |words: std::fmt::Arguments<'_>| {
        let _ = writeln!(text, "{words}");
    };
    let (path, kind) = &kinds[first];
    line(format_args!("title {path} by the dice"));
    line(format_args!("iterations {}", 1 + dice.below(3)));
    line(format_args!("duration {duration}"));
    line(format_args!("every 20"));
    line(format_args!("attended 0"));
    if dice.chance(0.4) {
        line(format_args!("setting couplerphysics=yes"));
    }
    if dice.chance(0.2) {
        line(format_args!(
            "setting physics.sleepheld=yes physics.pipewake=0.05"
        ));
    }
    if dice.chance(0.3) {
        line(format_args!("setting physics.weather=on"));
        let water = dice.range(0.0, 1.0);
        let (rain, wind) = (dice.range(0.0, 1.0), dice.range(-20.0, 20.0));
        line(format_args!(
            "weather water={water} rain={rain} wind_along={wind}"
        ));
        line(format_args!("weather temperature={}", dice.range(-25.0, 35.0)));
    }
    line(format_args!(
        "voltage {}",
        dice.pick(&[3300.0, 3000.0, 3600.0, 2500.0])
    ));
    line(format_args!(
        "track friction={} dHtrack={} R={} dHrail={}",
        dice.range(0.05, 0.4),
        dice.range(-0.02, 0.02),
        dice.pick(&[0.0, 0.0, 600.0, -900.0, 300.0]),
        dice.range(0.0, 0.1),
    ));
    let standing = dice.chance(0.4);
    let most = kind.fiz.body.max_speed.clamp(10.0, 100.0);
    let speed = if standing { 0.0 } else { dice.range(0.0, most) };
    let mut train = vec![(true, path, kind)];
    while train.len() < 4 && dice.chance(0.6) {
        let (path, other) = &kinds[dice.below(kinds.len())];
        if other.category_flag() == kind.category_flag() {
            train.push((false, path, other));
        }
    }
    if dice.chance(0.3) {
        train.reverse();
    }
    for (place, (driven, path, other)) in train.iter().enumerate() {
        let mut keys = String::new();
        if *driven {
            let _ = write!(keys, " name=led cab={}", dice.pick(&[1, 1, -1]));
        }
        if dice.chance(0.25) {
            keys.push_str(" reversed=1");
        }
        if dice.chance(0.2) {
            keys.push_str(" ready=0");
        }
        let accepted = &other.fiz.load.accepted;
        if !accepted.is_empty() && dice.chance(0.5) {
            let load = &accepted[dice.below(accepted.len())].name;
            let amount = dice.range(0.0, f64::from(other.fiz.load.max.max(1.0)));
            // a name with a space or another sign of its own can't be told
            if load
                .chars()
                .all(|sign| sign.is_ascii_alphanumeric() || sign == '_')
            {
                let _ = write!(keys, " load={load}:{amount}");
            }
        }
        if place > 0 {
            let coupling = dice.pick(&[3, 3, 35, 7, 39, 183, 255, 1015, 0]);
            let gap = dice.pick(&[0.0, 0.0, 0.04, 0.5]);
            let gap = if coupling == 0 { gap + 0.2 } else { gap };
            let _ = write!(keys, " coupling={coupling} gap={gap}");
        }
        line(format_args!("vehicle {path} speed={speed} permissive{keys}"));
    }
    if dice.chance(0.85) {
        for second in 0..4 {
            for operation in READY {
                // past the first step, in which the original still completes its definitions: until then the switch of a
                // compressor the engine drives works
                line(format_args!("{second}.1 led {operation}"));
            }
        }
        line(format_args!("1 led BrakeLevelSet bh_RP"));
        line(format_args!("1 led DecLocalBrakeLevel 10"));
        line(format_args!("1 * DecManualBrakeLevel 20"));
        line(format_args!("1 * ReleaseSpringBrake"));
    }
    // a wild one and quieter ones
    let count = dice.pick(&[15, 40, 120]);
    for _ in 0..count {
        let time = dice.range(0.1, duration);
        let (operation, given) = operations[dice.below(operations.len())];
        let mut words = String::new();
        let mut switch = false;
        for given in *given {
            // the releaser is on or off: of another number the original sets a bit which means something else
            let given = if std::mem::take(&mut switch) { &ON } else { given };
            let word = match given {
                Of(words) => dice.pick(words).to_owned(),
                Whole(low, high) => (low + dice.below((high - low + 1) as usize) as i32).to_string(),
                Real(low, high) => dice.range(*low, *high).to_string(),
                Scope => dice.pick(&["", "", "local", "unit", "consist"]).to_owned(),
            };
            switch = word == "BrakeReleaser";
            if !word.is_empty() {
                let _ = write!(words, " {word}");
            }
        }
        let target = if dice.chance(0.85) { "led" } else { "*" };
        line(format_args!("{time} {target} {operation}{words}"));
    }
    if dice.chance(0.3) {
        let time = dice.range(3.0, duration);
        line(format_args!(
            "{time} voltage {}",
            dice.pick(&[0.0, 4100.0, 1500.0])
        ));
        line(format_args!("{} voltage 3300", time + 0.7));
    }
    text
}
