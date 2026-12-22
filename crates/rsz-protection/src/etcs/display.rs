// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.h
//! What the driver machine interface (DMI) of the ETCS hands the unit and what it shows. Its windows and keys are the screen
//! of the vehicle.

use serde::{Deserialize, Serialize};

use super::conditions::ConditionState;
use super::curves::Supervision;
use super::types::{BrakeRegime, EtcsLevel, EtcsMode, GradientStep, SpeedStep, TrainCategory, TrainData};

/// A value entered at the DMI or a request of the driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DriverRequest {
    /// The number of the driver.
    DriverId(i32),
    /// The level to run in; `None` for a number of none, which the unit answers as a level it isn't fitted for.
    Level(Option<EtcsLevel>),
    /// The number of the train.
    TrainRunningNumber(i32),
    /// \[%\]
    BrakePercentage(i32),
    /// \[m\]
    TrainLength(i32),
    /// \[km/h\]
    MaxSpeed(i32),
    /// The position the brakes of the train are in.
    BrakeRegime(BrakeRegime),
    /// The train data entered is right: the supervision takes it.
    ConfirmTrainData,
    /// The number of the radio block centre to call.
    RadioBlockCentre(i32),
    /// The mission started, or an authority asked for in a started one.
    Start,
    /// What is asked for first is acknowledged.
    Acknowledge,
    /// Past the end of the authority.
    Override,
    /// Into the shunting, or out of it.
    Shunting(bool),
    /// Into the mode, or out of it.
    NonLeading(bool),
    /// The test of the emergency brake started.
    BrakeTest,
    /// The unit switched off and on.
    Reboot,
    /// The category of the train, which sets its brake regime.
    TrainCategory(TrainCategory),
    /// A key of the DMI pressed, for its click; nothing else.
    KeyPressed,
    /// \[km/h\] the speed of the staff responsible mode the driver enters at a standstill.
    StaffResponsibleSpeed(i32),
    /// \[m\] the distance of the staff responsible mode, 0 for none.
    StaffResponsibleDistance(i32),
}

impl DriverRequest {
    /// The request of the command of the screens (`etcsdmi;<request>;<value>`), whose numbers are kept as they are. `None` for
    /// a number of no request.
    pub fn from_command(request: i32, value: i32) -> Option<Self> {
        Some(match request {
            1 => Self::DriverId(value),
            2 => Self::Level(match value {
                0 => Some(EtcsLevel::Level0),
                1 => Some(EtcsLevel::Level1),
                2 => Some(EtcsLevel::Level2),
                3 => Some(EtcsLevel::Ntc),
                _ => None,
            }),
            3 => Self::TrainRunningNumber(value),
            4 => Self::BrakePercentage(value),
            5 => Self::TrainLength(value),
            6 => Self::MaxSpeed(value),
            7 => Self::BrakeRegime(if value == 0 {
                BrakeRegime::G
            } else {
                BrakeRegime::P
            }),
            8 => Self::ConfirmTrainData,
            9 => Self::RadioBlockCentre(value),
            10 => Self::Start,
            11 => Self::Acknowledge,
            12 => Self::Override,
            13 => Self::Shunting(value != 0),
            14 => Self::NonLeading(value != 0),
            15 => Self::BrakeTest,
            16 => Self::Reboot,
            17 => Self::TrainCategory(TrainCategory::ALL[value.clamp(0, 4) as usize]),
            18 => Self::KeyPressed,
            19 => Self::StaffResponsibleSpeed(value),
            20 => Self::StaffResponsibleDistance(value),
            _ => return None,
        })
    }
}

/// What the ETCS asks the driver to acknowledge. The numbers are those of the screens, 0 for nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Acknowledgement {
    /// The unfitted mode.
    Unfitted = 1,
    /// The mode of the national system.
    NationalSystem = 2,
    /// The staff responsible mode.
    StaffResponsible = 3,
    /// An area of on sight reached.
    OnSight = 4,
    /// The level announced, to a level which needs it.
    LevelTransition = 5,
    /// The train stands after a trip: the acknowledgement takes it to the post trip.
    Trip = 6,
    // 7, the brake test due, is never asked for: a message tells it
    /// A shunting area of the mode profile reached: the acknowledgement takes the train into SH.
    Shunting = 8,
    /// An area of limited supervision reached.
    LimitedSupervision = 9,
    /// A text message of the track: the first of [`EtcsDisplay::messages`] which is to be acknowledged.
    Text = 10,
    /// The emergency brake of a movement backwards, the train standing: the acknowledgement releases it.
    Runaway = 11,
}

/// Where the start of a mission is, in the order of the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StartStep {
    /// Powered off, or the power up test running.
    #[default]
    NotStarted,
    /// The number of the driver is waited for.
    DriverId,
    /// The level is waited for.
    Level,
    /// The number of the radio block centre is waited for, in level 2.
    RadioBlockCentre,
    /// After the train data (SUBSET-026 5.4.3.2 S12, S13).
    TrainRunningNumber,
    /// The data of the train is waited for.
    TrainData,
    /// Everything entered: Start is waited for.
    Start,
    /// The mission started.
    Running,
}

/// The state of the radio session with the radio block centre, in the order of the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RadioState {
    #[default]
    /// No session.
    None,
    /// Being opened.
    Connecting,
    /// Open.
    Connected,
    /// It couldn't be opened.
    Failed,
}

/// The test of the emergency brake of the ETCS: two applications through its two valves, the traction cut off. In the order of
/// the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrakeTest {
    #[default]
    /// Not asked for.
    None,
    /// After a restart, before the first test.
    Due,
    /// The valves or the traction cut off are being tried.
    Running,
    /// Both valves vented the pipe.
    Passed,
    /// One valve of the two.
    PartlyFailed,
    /// Neither valve vented the pipe.
    Failed,
    /// The train moved, or the pipe wasn't charged again.
    Aborted,
}

/// The brake the display shows applied, in the order of the numbers of the screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrakeShown {
    #[default]
    /// No brake.
    None,
    /// The service brake.
    Service,
    /// The emergency brake.
    Emergency,
}

/// A message to the driver, kept until it goes away.
///
/// The display words it by its code, a translation key: `power_up_test`, `brake_test_due`, `brake_test_running`,
/// `brake_test_charge`, `brake_test_passed`, `brake_test_partly_failed`, `brake_test_failed`, `brake_test_aborted`,
/// `brake_test_not_charged`, `brake_test_refused`, `runaway_movement`, `rbc_connecting`, `rbc_connected`, `rbc_failed`,
/// `communication_error`, `emergency_stop_revoked`, `trip_end_of_authority`, `trip_staff_responsible_distance`,
/// `trip_stop_in_shunting`, `trip_stop_in_staff_responsible`, `trip_emergency_stop`, `announce_level_<level>`,
/// `level_<level>`, `no_authority_at_border`, `level_unavailable`, `entering_fs`, `entering_os`, `data_invalid`,
/// `authority_requested`, `override_active`, `override_refused`; and `text:` before a text of the track, shown as it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextMessage {
    /// Growing, so the display knows a new one.
    pub id: i32,
    /// The translation key, or `text:` and a text.
    pub code: String,
    /// Shown in bold.
    pub important: bool,
    /// To be acknowledged: shown alone while it is.
    pub acknowledge: bool,
}

/// What the display shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EtcsDisplay {
    /// The unit has its power: the display is lit.
    pub powered: bool,
    /// The mode the unit is in.
    pub mode: EtcsMode,
    /// The level of the mission, once it started.
    pub level: Option<EtcsLevel>,
    /// The level the next mission starts in.
    pub stored_level: Option<EtcsLevel>,
    /// Where the start of the mission is: the window the display opens.
    pub start: StartStep,
    /// What the driver is asked to acknowledge first.
    pub acknowledgement: Option<Acknowledgement>,
    /// The level of a transition to acknowledge.
    pub acknowledged_level: Option<EtcsLevel>,
    /// The speeds, the target and the status of the monitoring.
    pub supervision: Supervision,
    /// The planning area is shown: FS, OS.
    pub planning: bool,
    /// The brake the unit applies.
    pub brake: BrakeShown,
    /// The override of the end of the authority runs.
    pub override_active: bool,
    /// The session with the radio block centre.
    pub radio: RadioState,
    /// Its number, 0 for none entered.
    pub radio_block_centre: i32,
    /// The number of the driver, 0 for none entered.
    pub driver_id: i32,
    /// The number of the train, 0 for none entered.
    pub train_running_number: i32,
    /// As the driver enters it.
    pub train_data: TrainData,
    /// It is confirmed.
    pub train_data_valid: bool,
    /// As the driver enters it.
    pub brake_regime: BrakeRegime,
    /// Where the test of the emergency brake is.
    pub brake_test: BrakeTest,
    /// The level a transition ahead goes to.
    pub announced_level: Option<EtcsLevel>,
    /// \[m\] to the border of the announced level.
    pub announced_distance: Option<f64>,
    /// The most restrictive speed profile ahead, \[m\] from the head.
    pub speeds: Vec<SpeedStep>,
    /// \[m\] from the head.
    pub gradients: Vec<GradientStep>,
    /// Those to be acknowledged first, then in the order they came.
    pub messages: Vec<TextMessage>,
    /// Grows by each event the sound S_information goes with.
    pub information_sound: i32,
    /// The track conditions announced, in force, ending, and ahead within the planning area, \[m\] from the head.
    pub conditions: Vec<ConditionState>,
    /// The train acts on them by itself: their symbols grey, not yellow.
    pub conditions_automatic: bool,
    /// \[km/h\] in force in SR.
    pub staff_responsible_speed: f64,
    /// \[m\] left of the SR distance.
    pub staff_responsible_distance: Option<f64>,
    /// LX01 (ERA_ERTMS_015560 8.2.3.8).
    pub level_crossing_not_protected: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_numbers_of_the_screens() {
        assert_eq!(
            DriverRequest::from_command(2, 3),
            Some(DriverRequest::Level(Some(EtcsLevel::Ntc)))
        );
        assert_eq!(
            DriverRequest::from_command(2, 9),
            Some(DriverRequest::Level(None))
        );
        assert_eq!(
            DriverRequest::from_command(17, 99),
            Some(DriverRequest::TrainCategory(TrainCategory::FreightG))
        );
        assert_eq!(DriverRequest::from_command(0, 0), None);
        assert_eq!(DriverRequest::from_command(21, 0), None);
        assert_eq!(StartStep::Running as i32, 7);
        assert_eq!(BrakeTest::Aborted as i32, 6);
    }
}
