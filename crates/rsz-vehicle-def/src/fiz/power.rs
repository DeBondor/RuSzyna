// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/fizsections.cpp, physics/vehicle.h
//! Where the power comes from: `Power:`, `Light:` and `Clima:`.

use serde::{Deserialize, Serialize};

use super::FizDef;
use super::line::Line;
use super::types::{EngineKind, PowerKind};
use crate::macros::{data, words};

words! {
    /// The kind of a source of power, as a definition names it.
    pub enum SourceKind {
        /// None given, or one the original doesn't know.
        NotDefined,
        /// From within the vehicle.
        Internal "Internal",
        /// A transformer.
        Transducer "Transducer",
        /// A generator.
        Generator "Generator",
        /// A battery.
        Accumulator "Accumulator" "Accu",
        /// Pantographs or shoes.
        CurrentCollector "CurrentCollector",
        /// A cable or a pipe from another vehicle.
        PowerCable "PowerCable",
        /// A stove or a boiler.
        Heater "Heater",
        /// The main source of the vehicle.
        Main "Main",
    }

    /// The kind of the pantographs, which decides the sizes of their arms.
    pub enum PantographKind {
        /// The AKP-4E, or one the original doesn't know.
        Akp4e "AKP_4E",
        /// One of the DSA family.
        Dsa,
        /// The EC160 or the EC200.
        Ec160 "EC160" "EC200",
        /// The WBL85.
        Wbl85 "WBL85",
    }
}

data! {
    /// Pantographs or shoes, which take the current from a line.
    pub struct CurrentCollector {
        /// How many there are.
        pub count: i32,
        /// The lowest height of the line over the rail [m].
        pub min_height: f64,
        /// The highest height of the line [m].
        pub max_height: f64,
        /// The width of the part which touches the line [m].
        pub contact_width: f64,
        /// The lowest voltage the main circuit stays closed at [V].
        pub min_voltage: f64,
        /// The highest voltage [V].
        pub max_voltage: f64,
        /// The vehicle has a relay against too high a voltage.
        pub overvoltage_relay: bool,
        /// The voltage the main circuit can be closed from [V].
        pub inset_voltage: f64,
        /// The pressure below which the pantographs fall [bar].
        pub min_pressure: f64,
        /// The most pressure of the pantographs [bar].
        pub max_pressure: f64,
        /// The vehicle has power without touching a line.
        pub fake_power: bool,
        /// Which pantographs there are: 1 front, 2 rear, 3 both.
        pub layout: i32,
        /// Their kind.
        pub kind: PantographKind,
    }

    /// A generator.
    pub struct Generator {
        /// It turns with the main engine; any other engine isn't worked by the original, and the generator stands.
        pub on_main_engine: bool,
        /// The voltage at the lowest revolutions [V].
        pub min_voltage: f64,
        /// The voltage at the highest revolutions [V].
        pub max_voltage: f64,
        /// The lowest revolutions [1/s].
        pub min_revolutions: f64,
        /// The highest revolutions [1/s].
        pub max_revolutions: f64,
    }

    /// A source of power.
    pub struct PowerSource {
        /// What it is.
        pub kind: SourceKind,
        /// The figures of that kind of a source.
        pub details: SourceDetails,
        /// The voltage [V].
        pub max_voltage: f64,
        /// The most current [A].
        pub max_current: f64,
        /// The resistance inside [ohm].
        pub internal_resistance: f64 = 0.001,
    }

    /// Where each circuit has its power from.
    pub struct Power {
        /// The main circuit.
        pub engine: PowerSource,
        /// The circuits of the devices.
        pub system: PowerSource,
        /// The lights.
        pub light: PowerSource,
        /// The lights when the other source is off.
        pub alternative_light: PowerSource,
        /// The heating of the vehicle.
        pub heating: PowerSource,
        /// The heating when the other source is off.
        pub alternative_heating: PowerSource,
        /// The voltage of the main circuit, or of the lights in a vehicle without one [V].
        pub nominal_voltage: f64,
        /// The voltage of the battery [V].
        pub battery_voltage: f64,
        /// The genset of a vehicle which runs from a line and without it.
        pub genset: Option<Genset>,
        /// The voltage the line breaker of induction motors opens over [V]; 0, 200 V over the most voltage. In the newer original
        /// only.
        pub trip_voltage: f64,
    }

    /// The diesel generator of a vehicle which runs from a line and without it.
    pub struct Genset {
        /// The electric output at full revolutions [kW].
        pub power: f64,
        /// The direct voltage it holds from the idle revolutions up [V].
        pub voltage: f64,
        /// The idle revolutions [1/s].
        pub idle_revolutions: f64,
        /// The full revolutions [1/s].
        pub max_revolutions: f64,
        /// From the request to start to running at idle [s].
        pub start_time: f64 = 8.0,
        /// The time constant of the revolutions [s].
        pub spin_up_time: f64 = 3.0,
        /// The part of the power the traction may take.
        pub traction_share: f64 = 1.0,
        /// The fuel burnt for the electric output [g/kWh].
        pub fuel_rate: f64 = 250.0,
        /// Its tank [l]; 0, it never runs dry.
        pub fuel_capacity: f64,
        /// It feeds the heating and the cars of the high voltage line beside the traction. In the newer original only.
        pub feeds_heating: bool,
    }

    /// The heating of the train.
    pub struct Heating {
        /// The power it takes [kW].
        pub power: f64,
        /// The revolutions of the engine it needs [1/min]; 0, any.
        pub engine_rpm: f64,
        /// The switch springs back.
        pub switch_impulse: bool,
    }
}

/// The figures of a source of power, by its kind.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum SourceDetails {
    /// It has none, or the original reads none.
    #[default]
    None,
    /// The power the vehicle has from within, or a source which isn't given.
    Internal(PowerKind),
    /// A transformer with its input voltage [V].
    Transducer {
        /// The input voltage [V].
        input_voltage: f64,
    },
    /// A generator.
    Generator(Generator),
    /// A battery.
    Accumulator {
        /// The capacity.
        capacity: f64,
        /// What charges it.
        recharged_by: SourceKind,
    },
    /// Pantographs or shoes.
    CurrentCollector(CurrentCollector),
    /// A cable or a pipe from another vehicle.
    PowerCable {
        /// What comes through it.
        power: PowerKind,
        /// The pressure of the steam [bar].
        steam_pressure: f64,
    },
}

impl PowerSource {
    /// The collector, if the source is one.
    pub fn collector(&self) -> Option<&CurrentCollector> {
        match &self.details {
            SourceDetails::CurrentCollector(collector) => Some(collector),
            _ => None,
        }
    }

    /// Reads the kind from its key and the figures from the keys with the prefix.
    fn read(&mut self, line: &Line, key: &str, prefix: &str) {
        self.kind = line.word(key).unwrap_or_default();
        let key = |name: &str| format!("{prefix}{name}");
        self.details = match self.kind {
            SourceKind::NotDefined | SourceKind::Internal => {
                SourceDetails::Internal(line.word(&key("PowerType")).unwrap_or_default())
            }
            SourceKind::Transducer => SourceDetails::Transducer {
                input_voltage: line.or(&key("TransducerInputV"), 0.0),
            },
            SourceKind::Generator => SourceDetails::Generator(Generator {
                on_main_engine: line.word(&key("GeneratorEngine")) == Some(EngineKind::Main),
                min_voltage: line.or(&key("GeneratorMinVoltage"), 0.0),
                max_voltage: line.or(&key("GeneratorMaxVoltage"), 0.0),
                min_revolutions: line.or(&key("GeneratorMinRPM"), 0.0) / 60.0,
                max_revolutions: line.or(&key("GeneratorMaxRPM"), 0.0) / 60.0,
            }),
            SourceKind::Accumulator => SourceDetails::Accumulator {
                capacity: line.or(&key("Cap"), 0.0),
                recharged_by: line.word(&key("RS")).unwrap_or_default(),
            },
            // the keys of a collector have no prefix
            SourceKind::CurrentCollector => SourceDetails::CurrentCollector(CurrentCollector::read(line)),
            SourceKind::PowerCable => {
                let power = line.word(&key("PowerTrans")).unwrap_or_default();
                SourceDetails::PowerCable {
                    power,
                    steam_pressure: if power == PowerKind::Steam {
                        line.or(&key("SteamPress"), 0.0)
                    } else {
                        0.0
                    },
                }
            }
            SourceKind::Heater | SourceKind::Main => SourceDetails::None,
        };
        let rating = ["MaxVoltage", "MaxCurrent", "IntR"].map(key);
        if matches!(self.kind, SourceKind::Heater | SourceKind::Internal) {
            line.unused(
                &rating.each_ref().map(String::as_str),
                "a source of this kind has none",
            );
        } else {
            line.set(&mut self.max_voltage, &rating[0]);
            line.set(&mut self.max_current, &rating[1]);
            line.set(&mut self.internal_resistance, &rating[2]);
        }
    }
}

impl CurrentCollector {
    fn read(line: &Line) -> Self {
        let max_voltage = line.or("MaxVoltage", 0.0);
        let kind = match line.text("PantType") {
            Some(name) if name.starts_with("DSA") => PantographKind::Dsa,
            Some(_) => line.word("PantType").unwrap_or_default(),
            None => PantographKind::Akp4e,
        };
        let layout: Option<i32> = line.get("PhysicalLayout");
        Self {
            count: match layout {
                Some(layout) => {
                    line.unused(&["CollectorsNo"], "PhysicalLayout says how many there are");
                    layout.min(2)
                }
                None => line.or("CollectorsNo", 0),
            },
            min_height: line.or("MinH", 0.0),
            max_height: line.or("MaxH", 0.0),
            contact_width: line.or("CSW", 0.0),
            max_voltage,
            overvoltage_relay: line.or("OverVoltProt", false),
            min_voltage: line.or("MinV", 0.5 * max_voltage),
            inset_voltage: line.or("InsetV", 0.6 * max_voltage),
            min_pressure: line.or("MinPress", 3.5),
            max_pressure: line.or("MaxPress", 5.0),
            fake_power: line.or("FakePower", false),
            layout: layout.unwrap_or(3),
            kind,
        }
    }
}

/// `Light:`
pub(super) fn light(def: &mut FizDef, line: &Line) {
    let power = &mut def.power;
    power.light.read(line, "Light", "L");
    power.alternative_light.read(line, "AlterLight", "AlterL");
    line.set(&mut power.nominal_voltage, "Volt");
    line.set(&mut power.battery_voltage, "LMaxVoltage");
}

/// `Clima:`
pub(super) fn climate(def: &mut FizDef, line: &Line) {
    def.power.heating.read(line, "Heating", "H");
    def.power.alternative_heating.read(line, "AlterHeating", "AlterH");
}

/// `Power:`
pub(super) fn power(def: &mut FizDef, line: &Line) {
    line.set(&mut def.induction.traction_cut.genset_speed, "GensetVmax");
    let power = &mut def.power;
    power.engine.read(line, "EnginePower", "");
    line.positive(&mut power.trip_voltage, "TripVoltage");
    let most = power
        .engine
        .collector()
        .map_or(0.0, |collector| collector.max_voltage);
    if power.trip_voltage > 0.0 && power.trip_voltage < most {
        line.at().warning(format!(
            "Power: TripVoltage={} ignored: it's under MaxVoltage={most}",
            power.trip_voltage
        ));
        power.trip_voltage = 0.0;
    }
    if def.body.power == 0.0 {
        // a car with a cab but no engine, whose lines were copied from the motor car
        power.engine.kind = SourceKind::NotDefined;
        line.unused(GENSET_KEYS, "the vehicle has no power");
    } else {
        genset(power, line);
    }
    power.system.read(line, "SystemPower", "");
}

const GENSET_KEYS: &[&str] = &[
    "GensetPower",
    "GensetVoltage",
    "GensetIdleRPM",
    "GensetMaxRPM",
    "GensetStartTime",
    "GensetSpinUpTime",
    "GensetPmaxRatio",
    "GensetNomFuelConsRate",
    "GensetFuelCapacity",
    "GensetHeating",
];

fn genset(power: &mut Power, line: &Line) {
    let mut genset = power.genset.take().unwrap_or_default();
    line.set(&mut genset.power, "GensetPower");
    if genset.power <= 0.0 {
        line.unused(
            GENSET_KEYS.get(1..).unwrap_or_default(),
            "GensetPower isn't over 0",
        );
        return;
    }
    line.set(&mut genset.voltage, "GensetVoltage");
    if genset.voltage <= 0.0 {
        let line_voltage = power.engine.max_voltage;
        genset.voltage = if line_voltage > 0.0 {
            0.65 * line_voltage
        } else {
            3000.0
        };
    }
    let idle = line.or("GensetIdleRPM", 600.0);
    genset.max_revolutions = line.or("GensetMaxRPM", 1800.0_f64).max(1.0) / 60.0;
    genset.idle_revolutions = (idle / 60.0_f64).max(1.0 / 60.0).min(genset.max_revolutions);
    genset.start_time = line.or("GensetStartTime", 8.0_f64).max(0.0);
    genset.spin_up_time = line.or("GensetSpinUpTime", 3.0_f64).max(0.01);
    genset.traction_share = line.or("GensetPmaxRatio", 1.0_f64).clamp(0.0, 1.0);
    genset.fuel_rate = line.or("GensetNomFuelConsRate", 250.0_f64).max(0.0);
    genset.fuel_capacity = line.or("GensetFuelCapacity", 0.0_f64).max(0.0);
    line.set(&mut genset.feeds_heating, "GensetHeating");
    power.genset = Some(genset);
}
