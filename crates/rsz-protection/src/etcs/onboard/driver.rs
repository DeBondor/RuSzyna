// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.cpp
//! The requests of the driver: the data entered, the start of a mission, the acknowledgements, the override, the shunting.

use std::ops::RangeInclusive;

use super::*;
use crate::etcs::display::DriverRequest;

// the ranges of the train data the Vectron takes
const BRAKE_PERCENTAGES: RangeInclusive<f64> = 30.0..=200.0;
const LENGTHS: RangeInclusive<f64> = 20.0..=750.0;
const LEAST_SPEED: f64 = 10.0;
/// \[km/h\] the driver may enter for the staff responsible mode.
const LEAST_STAFF_RESPONSIBLE_SPEED: f64 = 5.0;

/// \[km/h\] the most the brake regime lets the train run at.
fn most_speed(regime: BrakeRegime) -> f64 {
    match regime {
        BrakeRegime::G => 120.0,
        BrakeRegime::P => 200.0,
    }
}

/// The value where it lies in the range, else 0 for one not entered.
fn entered_value(value: i32, range: &RangeInclusive<f64>) -> f64 {
    let value = f64::from(value);
    if range.contains(&value) { value } else { 0.0 }
}

impl EtcsOnboard {
    /// What the DMI hands over.
    pub fn request(&mut self, request: DriverRequest) {
        if !self.powered || self.mode == EtcsMode::NoPower {
            return;
        }
        let standing = self.standing();
        match request {
            DriverRequest::DriverId(id) => {
                self.driver_id = id;
                if self.start == StartStep::DriverId {
                    self.start = StartStep::Level;
                }
            }
            DriverRequest::Level(level) => self.request_level(level),
            DriverRequest::RadioBlockCentre(number) => self.request_radio_block_centre(number),
            DriverRequest::TrainRunningNumber(number) => {
                self.train_running_number = number;
                if self.start == StartStep::TrainRunningNumber {
                    self.start = StartStep::Start;
                }
            }
            DriverRequest::BrakePercentage(value) if standing => {
                self.entered.brake_percentage = entered_value(value, &BRAKE_PERCENTAGES);
                self.train_data_entered(self.entered.brake_percentage > 0.0);
            }
            DriverRequest::TrainLength(value) if standing => {
                self.entered.length = entered_value(value, &LENGTHS);
                self.train_data_entered(self.entered.length > 0.0);
            }
            DriverRequest::MaxSpeed(value) if standing => {
                self.entered.max_speed = entered_value(value, &(LEAST_SPEED..=most_speed(self.brake_regime)));
                self.train_data_entered(self.entered.max_speed > 0.0);
            }
            DriverRequest::BrakeRegime(regime) if standing => {
                self.brake_regime = regime;
                self.entered.category = match regime {
                    BrakeRegime::G => TrainCategory::FreightG,
                    BrakeRegime::P => TrainCategory::Passenger2,
                };
                self.train_data_entered(true);
            }
            DriverRequest::TrainCategory(category) if standing => {
                self.entered.category = category;
                self.brake_regime = regime_of(category);
                self.train_data_entered(true);
            }
            DriverRequest::ConfirmTrainData if standing => {
                if !self.confirm_train_data() {
                    self.say("data_invalid");
                }
            }
            DriverRequest::Start if standing => self.request_start(),
            DriverRequest::Acknowledge => self.acknowledge(),
            DriverRequest::Override => self.request_override(),
            DriverRequest::Shunting(enter) => self.request_shunting(enter),
            DriverRequest::NonLeading(true) if standing && self.mode == EtcsMode::StandBy => {
                self.enter_mode(EtcsMode::NonLeading);
            }
            DriverRequest::NonLeading(false) if standing && self.mode == EtcsMode::NonLeading => {
                self.enter_mode(EtcsMode::StandBy);
            }
            DriverRequest::BrakeTest => self.request_brake_test(),
            // the EVC restarts: the power up test again
            DriverRequest::Reboot if standing => self.power(false, 0.0),
            DriverRequest::StaffResponsibleSpeed(value) => self.set_staff_responsible_speed(value),
            DriverRequest::StaffResponsibleDistance(value) => self.set_staff_responsible_distance(value),
            // asked for while running, or nothing to do
            DriverRequest::BrakePercentage(_)
            | DriverRequest::TrainLength(_)
            | DriverRequest::MaxSpeed(_)
            | DriverRequest::BrakeRegime(_)
            | DriverRequest::TrainCategory(_)
            | DriverRequest::ConfirmTrainData
            | DriverRequest::Start
            | DriverRequest::NonLeading(_)
            | DriverRequest::Reboot
            | DriverRequest::KeyPressed => {}
        }
    }

    /// A value entered: the data is to be confirmed again (ERA_ERTMS_015560 10.6).
    fn train_data_entered(&mut self, valid: bool) {
        self.train_data_valid = false;
        if !valid {
            self.say("data_invalid");
        }
    }

    /// The train data entered confirmed: true where it's complete and consistent, the speed within the one of the regime. The
    /// supervision takes it then.
    fn confirm_train_data(&mut self) -> bool {
        self.train_data_valid =
            self.entered.is_valid() && self.entered.max_speed <= most_speed(self.brake_regime);
        if !self.train_data_valid {
            return false;
        }
        self.train = self.entered.clone();
        self.supervisor_dirty = true;
        if self.start == StartStep::TrainData {
            self.start = StartStep::TrainRunningNumber;
        }
        true
    }

    /// The train is fitted for the level: level 0 always.
    pub(super) fn is_fitted(&self, level: EtcsLevel) -> bool {
        match level {
            EtcsLevel::Level0 => true,
            EtcsLevel::Ntc => self.config.national_system,
            EtcsLevel::Level1 => self.config.level1,
            EtcsLevel::Level2 => self.config.level2,
        }
    }

    fn request_level(&mut self, level: Option<EtcsLevel>) {
        let Some(level) = level.filter(|level| self.is_fitted(*level)) else {
            self.say("level_unavailable");
            return;
        };
        if self.start == StartStep::Running {
            self.select_level(level);
            return;
        }
        self.stored_level = level;
        if self.start == StartStep::Level {
            self.start = if level == EtcsLevel::Level2 {
                StartStep::RadioBlockCentre
            } else {
                StartStep::TrainData
            };
        }
    }

    fn request_radio_block_centre(&mut self, number: i32) {
        self.radio_block_centre = number;
        self.radio_timer = 0.0;
        if number > 0 {
            self.radio = RadioState::Connecting;
            self.say("rbc_connecting");
        } else {
            self.radio = RadioState::Failed;
            self.say("rbc_failed");
        }
        if self.start == StartStep::RadioBlockCentre {
            self.start = StartStep::TrainData;
        }
    }

    fn request_start(&mut self) {
        match self.start {
            // the mission starts once the test of the emergency brake passed
            StartStep::Start if self.test.result == BrakeTest::Passed => self.start_mission(),
            StartStep::Start => self.say("brake_test_due"),
            StartStep::Running => self.restart(),
            _ => {}
        }
    }

    fn set_staff_responsible_speed(&mut self, value: i32) {
        let value = f64::from(value);
        let most = values::STAFF_RESPONSIBLE_SPEED_MOST.min(self.train_speed());
        let settable = self.standing() && self.mode == EtcsMode::StaffResponsible;
        if !settable || value < LEAST_STAFF_RESPONSIBLE_SPEED || value > most {
            self.say("data_invalid");
            return;
        }
        self.staff_responsible.speed = Some(value);
        self.supervisor_dirty = true;
    }

    fn set_staff_responsible_distance(&mut self, value: i32) {
        if !self.standing() || self.mode != EtcsMode::StaffResponsible {
            self.say("data_invalid");
            return;
        }
        self.staff_responsible.end = (value > 0).then(|| self.odometer + f64::from(value));
        self.supervisor_dirty = true;
    }

    fn start_mission(&mut self) {
        self.level = Some(self.stored_level);
        self.start = StartStep::Running;
        self.acks.clear();
        match self.stored_level {
            EtcsLevel::Level0 => self.ask(Acknowledgement::Unfitted),
            EtcsLevel::Ntc => self.ask(Acknowledgement::NationalSystem),
            EtcsLevel::Level1 => self.ask(Acknowledgement::StaffResponsible),
            EtcsLevel::Level2 => {
                // the authority asked for: it takes the train into full supervision, the staff responsible mode is offered meanwhile
                self.authority_requested = true;
                if self.radio_session() && self.authority.is_some() {
                    self.authority_requested = false;
                    self.enter_mode(EtcsMode::FullSupervision);
                } else {
                    self.ask(Acknowledgement::StaffResponsible);
                }
            }
        }
    }

    /// Start pressed in a started mission: in level 1 from the post trip the staff responsible mode, in level 2 a request of an
    /// authority the radio block centre answers (4.4.11.1.6, 4.4.14.1.6).
    fn restart(&mut self) {
        let level = self.level;
        if level == Some(EtcsLevel::Level2)
            && matches!(self.mode, EtcsMode::StaffResponsible | EtcsMode::PostTrip)
        {
            self.authority_requested = true;
            self.say_for_a_while("authority_requested", false);
        } else if level == Some(EtcsLevel::Level1) && self.mode == EtcsMode::PostTrip {
            self.ask(Acknowledgement::StaffResponsible);
        }
    }

    /// A level the driver selects at a standstill in a started mission.
    fn select_level(&mut self, level: EtcsLevel) {
        if !self.standing() || Some(level) == self.level {
            return;
        }
        // the mission goes on in the level selected, as a mission started in it: its mode acknowledged
        self.has_transition = false;
        self.transition_ack_from = None;
        self.drop_ack(Acknowledgement::LevelTransition);
        self.unsay(&announcement_of(self.transition.level));
        self.enter_mode(EtcsMode::StandBy);
        self.stored_level = level;
        if level == EtcsLevel::Level2 && self.radio != RadioState::Connected {
            self.call_radio_block_centre(None);
        }
        self.start_mission();
        self.say_for_a_while(&format!("level_{}", level.name()), false);
    }

    /// Opens a session with the radio block centre, with the one the train has where none is given.
    pub(super) fn call_radio_block_centre(&mut self, number: Option<i32>) {
        self.radio_block_centre = number.unwrap_or(self.radio_block_centre.max(1));
        self.radio = RadioState::Connecting;
        self.radio_timer = 0.0;
        self.say("rbc_connecting");
    }

    fn acknowledge(&mut self) {
        if self.acks.is_empty() {
            return;
        }
        match self.acks.remove(0).kind {
            Acknowledgement::Unfitted => self.enter_mode(EtcsMode::Unfitted),
            Acknowledgement::NationalSystem => self.enter_mode(EtcsMode::NationalSystem),
            Acknowledgement::StaffResponsible => self.enter_mode(EtcsMode::StaffResponsible),
            Acknowledgement::Shunting => self.enter_mode(EtcsMode::Shunting),
            Acknowledgement::Trip => {
                self.brakes.emergency = false;
                self.enter_mode(EtcsMode::PostTrip);
            }
            Acknowledgement::Runaway => {
                self.runaway = false;
                self.brakes.emergency = false;
                self.farthest = self.odometer;
                self.unsay("runaway_movement");
            }
            Acknowledgement::Text => {
                // the text goes on as one not to be acknowledged, without the sound, till its end (8.2.3.4.8)
                let until = self.clock + values::MESSAGE_TIME;
                if let Some(text) = self.messages.iter_mut().find(|stored| stored.shown.acknowledge) {
                    text.shown.acknowledge = false;
                    if text.end_at.is_none() {
                        text.until = Some(until);
                    }
                }
            }
            // acknowledged, the brake of a late one released
            Acknowledgement::OnSight
            | Acknowledgement::LimitedSupervision
            | Acknowledgement::LevelTransition => {}
        }
    }

    fn request_override(&mut self) {
        let allowed = self.standing()
            && matches!(self.level, Some(EtcsLevel::Level1 | EtcsLevel::Level2))
            && (self.supervises_authority()
                || matches!(self.mode, EtcsMode::StaffResponsible | EtcsMode::PostTrip));
        if !allowed {
            self.say("override_refused");
            return;
        }
        self.overriding = Some(Override {
            from: self.odometer,
            timer: 0.0,
        });
        self.enter_mode(EtcsMode::StaffResponsible);
        // the values of the staff responsible mode the driver entered give way to the national ones (4.4.11.1.6.5)
        self.staff_responsible = StaffResponsible::default();
        self.say("override_active");
    }

    fn request_shunting(&mut self, enter: bool) {
        if !self.standing() {
            return;
        }
        if enter {
            if self.mode != EtcsMode::StandBy && !running(self.mode) {
                return;
            }
            self.enter_mode(EtcsMode::Shunting);
            if self.level == Some(EtcsLevel::Level2) {
                // the end of the mission closes the session
                self.radio = RadioState::None;
            }
            return;
        }
        if self.mode != EtcsMode::Shunting {
            return;
        }
        self.enter_mode(EtcsMode::StandBy);
        self.start = if self.train_data_valid {
            StartStep::Start
        } else {
            StartStep::TrainData
        };
    }

    /// Starts a mission directly in the level with the train data given, acknowledged: for tests and for sceneries which start
    /// with a train on its way.
    pub fn start_directly(&mut self, level: EtcsLevel, train: TrainData) {
        self.powered = true;
        self.mode = EtcsMode::StandBy;
        self.brake_regime = regime_of(train.category);
        self.train_data_valid = train.is_valid();
        self.entered = train.clone();
        self.train = train;
        self.supervisor_dirty = true;
        self.driver_id = 1;
        self.stored_level = level;
        if level == EtcsLevel::Level2 {
            self.radio_block_centre = 1;
            self.radio = RadioState::Connected;
        }
        self.start = StartStep::Start;
        self.start_mission();
        self.acknowledge();
    }
}

fn regime_of(category: TrainCategory) -> BrakeRegime {
    if category == TrainCategory::FreightG {
        BrakeRegime::G
    } else {
        BrakeRegime::P
    }
}
