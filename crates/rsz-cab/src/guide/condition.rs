// SPDX-License-Identifier: MPL-2.0
//! What a control or a needle is at now, in words.

use rsz_brakes::HandlePosition;
use rsz_input::Language;
use rsz_physics::Fleet;
use rsz_vehicle_def::cab::Control;

use super::text::pick;
use crate::cab::Cab;
use crate::gauge::Gauge;

/// The unit of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Kilometres an hour.
    KilometresPerHour,
    /// Bars.
    Bars,
    /// Volts.
    Volts,
    /// Amperes.
    Amperes,
    /// Degrees Celsius.
    Celsius,
    /// Litres.
    Litres,
    /// Revolutions a minute.
    Revolutions,
    /// Kilometres.
    Kilometres,
    /// Megahertz.
    Megahertz,
    /// Megapascals.
    Megapascals,
    /// Kelvins.
    Kelvins,
    /// Tonnes, of a number of kilograms.
    Tonnes,
    /// None.
    Plain,
}

impl Unit {
    /// Its sign and how many decimals its numbers have.
    fn sign(self, language: Language) -> (&'static str, usize) {
        match self {
            Self::KilometresPerHour => ("km/h", 0),
            Self::Bars => ("bar", 1),
            Self::Volts => ("V", 0),
            Self::Amperes => ("A", 0),
            Self::Celsius => ("°C", 0),
            Self::Litres => ("l", 0),
            Self::Revolutions => (pick(language, "rpm", "obr./min"), 0),
            Self::Kilometres => ("km", 1),
            Self::Megahertz => ("MHz", 1),
            Self::Megapascals => ("MPa", 2),
            Self::Kelvins => ("K", 0),
            Self::Tonnes => ("t", 1),
            Self::Plain => ("", 1),
        }
    }
}

/// What a control is at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Condition {
    /// The cab hasn't got it.
    Missing,
    /// On.
    On,
    /// Off.
    Off,
    /// A button held down.
    Pressed,
    /// A button at rest.
    AtRest,
    /// A position of so many.
    Position(i32, i32),
    /// Braking with a part of its strength \[%\].
    Braking(i32),
    /// A part of the way \[%\].
    Percent(i32),
    /// The reverser forward.
    Forward,
    /// Forward, with the higher current of the start.
    ForwardHigh,
    /// The reverser in neutral.
    Neutral,
    /// The reverser back.
    Backward,
    /// The brake handle fills the pipe quickly.
    Filling,
    /// The brakes are being released.
    Released,
    /// The brake handle is cut off: another vehicle leads.
    CutOff,
    /// The emergency brake.
    Emergency,
    /// Joined with the main reservoir.
    MainReservoir,
    /// Joined with the small compressor.
    SmallCompressor,
    /// A needle.
    Reading(f64, Unit),
}

impl Condition {
    /// The key of its text for the translations; the numbers go into it in their order.
    pub fn key(self) -> &'static str {
        match self {
            Self::Missing => "cab.condition.missing",
            Self::On => "cab.condition.on",
            Self::Off => "cab.condition.off",
            Self::Pressed => "cab.condition.pressed",
            Self::AtRest => "cab.condition.at_rest",
            Self::Position(..) => "cab.condition.position",
            Self::Braking(_) => "cab.condition.braking",
            Self::Percent(_) => "cab.condition.percent",
            Self::Forward => "cab.condition.forward",
            Self::ForwardHigh => "cab.condition.forward_high",
            Self::Neutral => "cab.condition.neutral",
            Self::Backward => "cab.condition.backward",
            Self::Filling => "cab.condition.filling",
            Self::Released => "cab.condition.released",
            Self::CutOff => "cab.condition.cut_off",
            Self::Emergency => "cab.condition.emergency",
            Self::MainReservoir => "cab.condition.main_reservoir",
            Self::SmallCompressor => "cab.condition.small_compressor",
            Self::Reading(..) => "cab.condition.reading",
        }
    }

    /// The words for it.
    pub fn text(self, language: Language) -> String {
        let (english, polish) = match self {
            Self::Position(at, last) => {
                let of = pick(language, "of", "z");
                return format!("{} {at} {of} {last}", pick(language, "position", "pozycja"));
            }
            Self::Braking(percent) => {
                return format!("{} {percent}%", pick(language, "braking", "hamuje na"));
            }
            Self::Percent(percent) => return format!("{percent}%"),
            Self::Reading(value, unit) => {
                let (sign, decimals) = unit.sign(language);
                let number = format!("{value:.decimals$}");
                // the decimals of a Polish number stand after a comma, and a zero has no minus
                let number = match number.strip_prefix('-') {
                    Some(zero) if zero.chars().all(|digit| matches!(digit, '0' | '.')) => zero.to_owned(),
                    _ => number,
                };
                let number = match language {
                    Language::English => number,
                    Language::Polish => number.replace('.', ","),
                };
                return format!("{number} {sign}").trim_end().to_owned();
            }
            Self::Missing => ("not in this cab", "brak w tej kabinie"),
            Self::On => ("on", "włączone"),
            Self::Off => ("off", "wyłączone"),
            Self::Pressed => ("pressed", "wciśnięty"),
            Self::AtRest => ("not pressed", "niewciśnięty"),
            Self::Forward => ("forward", "do przodu"),
            Self::ForwardHigh => ("forward, high start", "do przodu, wysoki rozruch"),
            Self::Neutral => ("neutral", "neutralny"),
            Self::Backward => ("backward", "do tyłu"),
            Self::Filling => ("filling the pipe quickly", "szybkie napełnianie przewodu"),
            Self::Released => ("releasing the brakes", "luzowanie hamulców"),
            Self::CutOff => ("cut off", "odcięty"),
            Self::Emergency => ("emergency braking", "hamowanie nagłe"),
            Self::MainReservoir => ("main reservoir", "zbiornik główny"),
            Self::SmallCompressor => ("small compressor", "mała sprężarka"),
        };
        pick(language, english, polish).to_owned()
    }
}

/// A share as a whole number of hundredths.
fn percent(share: f64) -> i32 {
    (share * 100.0).round() as i32
}

fn state(on: bool) -> Condition {
    if on { Condition::On } else { Condition::Off }
}

impl Cab {
    /// What a control or a needle is at.
    pub fn condition(&self, control: Control, fleet: &Fleet) -> Condition {
        use Control as C;
        let Some(gauge) = self.panel.gauge(control).filter(|gauge| gauge.is_seen()) else {
            return Condition::Missing;
        };
        let (Some(occupied), Some(controlled)) = (
            fleet.vehicle(self.units.occupied),
            fleet.vehicle(self.units.controlled),
        ) else {
            return Condition::Missing;
        };
        if let Some(unit) = unit_of(control) {
            let value = f64::from(gauge.value());
            return match control {
                C::EngineRevolutions1 | C::EngineRevolutions2 | C::EngineRevolutions3 => {
                    Condition::Reading(value * 60.0, unit)
                }
                C::FmRadioTuneSwitch | C::FmRadioScale => {
                    Condition::Reading(self.receiver.frequency().into(), unit)
                }
                C::TenderWater | C::TenderCoal => Condition::Reading(value / 1000.0, unit),
                _ => Condition::Reading(value, unit),
            };
        }
        let (kind, of_controlled) = (&occupied.definition().fiz, &controlled.definition().fiz.control);
        let position = |last: i32| Condition::Position(gauge.target().round() as i32, last);
        match control {
            // the levers of a steam locomotive stand anywhere on their way
            C::SteamReverser if gauge.target() == 0.0 => Condition::Neutral,
            C::SteamCocks | C::SteamRake | C::SteamFiremanSwitch => switch_condition(gauge),
            _ if crate::commands::steam_lever(control).is_some() => {
                Condition::Percent(percent(gauge.target().into()))
            }
            C::DirKey => match gauge.target().round() as i32 {
                ..=-1 => Condition::Backward,
                0 => Condition::Neutral,
                1 => Condition::Forward,
                _ => Condition::ForwardHigh,
            },
            C::BrakeCtrl => {
                let brakes = &occupied.state.air.brakes;
                brake_condition(&brakes.handle, brakes.levers.handle_smooth)
            }
            C::LocalBrake => match percent(occupied.state.air.brakes.levers.independent) {
                0 => Condition::Released,
                share => Condition::Braking(share),
            },
            C::JointCtrl if gauge.target() < 0.0 => {
                Condition::Braking((-10.0 * gauge.target()).round() as i32)
            }
            C::MainCtrl | C::JointCtrl => {
                let second = if of_controlled.coupled {
                    of_controlled.second_positions
                } else {
                    0
                };
                position(of_controlled.main_positions + second)
            }
            C::MainCtrlAct => position(of_controlled.main_positions),
            C::ScndCtrl if !gauge.is_push() => position(of_controlled.second_positions),
            C::ManualBrake => position(rsz_physics::types::HAND_BRAKE_NOTCHES),
            C::BrakeProfileSwitch => Condition::Position(gauge.target().round() as i32 + 1, 3),
            C::LightsSwitch => Condition::Position(
                occupied.state.electrics.lights.position,
                kind.lights.preset_positions,
            ),
            C::ModernDimmerSwitch => {
                let count = i32::try_from(kind.lights.dimmer.len()).unwrap_or(i32::MAX);
                Condition::Position(gauge.target().round() as i32 + 1, count)
            }
            C::WipersSwitch | C::WiperSwitch(_) => position(kind.wipers.positions),
            C::CompressorListSwitch => Condition::Position(
                gauge.target().round() as i32 + 1,
                kind.air.compressor.preset_positions,
            ),
            C::PantSelectSwitch | C::DoorPermitPresetSwitch => {
                let count = if control == C::PantSelectSwitch {
                    kind.control.switches.pantograph_presets.len()
                } else {
                    kind.doors.permit_presets.len()
                };
                Condition::Position(
                    gauge.target().round() as i32 + 1,
                    i32::try_from(count).unwrap_or(i32::MAX),
                )
            }
            C::RadioChannelSwitch => Condition::Position(self.radio_channel, 10),
            C::RadioVolumeSwitch
            | C::FmRadioVolumeSwitch
            | C::ShuntModePower
            | C::WiperDrive(_)
            | C::WiperReducer(_) => Condition::Percent(percent(gauge.target().into())),
            C::Universal(_) => match percent(gauge.target().into()) {
                0 => Condition::Off,
                100 => Condition::On,
                share => Condition::Percent(share),
            },
            C::PantCompressorValveSwitch if gauge.target() > 0.5 => Condition::SmallCompressor,
            C::PantCompressorValveSwitch => Condition::MainReservoir,
            _ => switch_condition(gauge),
        }
    }
}

/// A switch or a button.
fn switch_condition(gauge: &Gauge) -> Condition {
    let value = gauge.target();
    if gauge.is_push() {
        // one with its rest in the middle is pressed at both of its ends
        let is_pressed = value > 0.9 || value < -0.5;
        if is_pressed {
            Condition::Pressed
        } else {
            Condition::AtRest
        }
    } else {
        state(value > 0.5 || value < -0.5)
    }
}

fn brake_condition(handle: &rsz_brakes::AnyHandle, position: f64) -> Condition {
    let at = |wanted: HandlePosition| handle.position(wanted);
    let is_at = |wanted: HandlePosition| (position - at(wanted)).abs() < 0.2;
    let (first, full) = (at(HandlePosition::FirstStep), at(HandlePosition::FullService));
    if is_at(HandlePosition::Running) {
        Condition::Released
    } else if is_at(HandlePosition::CutOff) {
        Condition::CutOff
    } else if is_at(HandlePosition::FillingStroke) || position < at(HandlePosition::Running) {
        Condition::Filling
    } else if is_at(HandlePosition::Emergency) && at(HandlePosition::Emergency) > full {
        Condition::Emergency
    } else {
        // from the first step on
        let range = (full - first).max(1.0);
        Condition::Braking(percent((0.2 + 0.8 * (position - first) / range).clamp(0.0, 1.0)))
    }
}

/// The unit a needle shows. None for a control.
fn unit_of(control: Control) -> Option<Unit> {
    use Control as C;
    Some(match control {
        C::Tachometer | C::TachometerB | C::TachometerSteady | C::TachometerDigital => {
            Unit::KilometresPerHour
        }
        C::TotalCurrent
        | C::TotalCurrentB
        | C::Current1
        | C::Current1B
        | C::Current2
        | C::Current2B
        | C::Current3
        | C::Current3B
        | C::SecondUnitCurrent1
        | C::SecondUnitCurrent2
        | C::SecondUnitCurrent3
        | C::SecondUnitTotalCurrent
        | C::HeatingCurrent => Unit::Amperes,
        C::HighVoltage | C::LowVoltage | C::EngineVoltage | C::HeatingVoltage => Unit::Volts,
        // the pressures of the oil and of the clutch are kept in other units than those of the brakes
        C::OilPressure | C::OilPressB => Unit::Megapascals,
        C::ClutchPressure | C::MainGearStatus | C::ClockSeconds | C::HelperButton => Unit::Plain,
        C::OilTemperature | C::Water1Temperature | C::Water2Temperature | C::Water1TempB => Unit::Celsius,
        C::EngineRevolutions1 | C::EngineRevolutions2 | C::EngineRevolutions3 => Unit::Revolutions,
        C::GensetFuelLevel => Unit::Litres,
        C::SteamTemperature => Unit::Celsius,
        C::Superheat => Unit::Kelvins,
        C::TenderWater | C::TenderCoal => Unit::Tonnes,
        C::Odometer => Unit::Kilometres,
        C::FmRadioTuneSwitch | C::FmRadioScale => Unit::Megahertz,
        control if control.is_pressure() => Unit::Bars,
        _ => return None,
    })
}
