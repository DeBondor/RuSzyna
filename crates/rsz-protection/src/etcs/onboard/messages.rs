// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.cpp
//! The messages to the driver, the acknowledgements asked for, and what the display shows of it all.

use super::*;
use crate::etcs::display::{BrakeShown, EtcsDisplay, TextMessage};

const MESSAGES_KEPT: usize = 10;
/// \[m\] ahead the track conditions are shown to, as far as the planning area reaches.
const CONDITIONS_SHOWN: f64 = 8000.0;
/// \[m\] behind the head the gradients are shown from.
const GRADIENTS_BEHIND: f64 = 1000.0;

/// What the driver is asked to acknowledge.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Asked {
    pub kind: Acknowledgement,
    /// \[s\] of the clock.
    pub since: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct StoredMessage {
    pub shown: TextMessage,
    /// \[s\] of the clock it goes away at; `None`: when it is taken away.
    pub until: Option<f64>,
    /// \[m\] on the odometer, of a text of the track shown over a length.
    pub end_at: Option<f64>,
    pub confirm: TextConfirm,
}

/// The code of a text message of the track.
pub(super) fn text_code(text: &str) -> String {
    format!("text:{text}")
}

impl EtcsOnboard {
    /// An acknowledgement asked for: a new one at the end, with the information sound (ERA_ERTMS_015560 5.4.1.5).
    pub(super) fn ask(&mut self, kind: Acknowledgement) {
        if self.asked_since(kind).is_some() {
            return;
        }
        self.acks.push(Asked {
            kind,
            since: self.clock,
        });
        self.information_sound = self.information_sound.wrapping_add(1);
    }

    pub(super) fn drop_ack(&mut self, kind: Acknowledgement) {
        self.acks.retain(|asked| asked.kind != kind);
    }

    /// \[s\] of the clock the acknowledgement is asked for since.
    pub(super) fn asked_since(&self, kind: Acknowledgement) -> Option<f64> {
        self.acks
            .iter()
            .find(|asked| asked.kind == kind)
            .map(|asked| asked.since)
    }

    /// A message to the driver with the information sound, till it is taken away.
    pub(super) fn say(&mut self, code: &str) {
        self.say_until(code, false, None);
    }

    /// The same, shown in bold.
    pub(super) fn say_important(&mut self, code: &str) {
        self.say_until(code, true, None);
    }

    /// A system status message, which goes away by itself.
    pub(super) fn say_for_a_while(&mut self, code: &str, important: bool) {
        self.say_until(code, important, Some(self.clock + values::MESSAGE_TIME));
    }

    fn say_until(&mut self, code: &str, important: bool, until: Option<f64>) {
        self.unsay(code);
        let shown = self.new_message(code.to_owned(), important, false);
        self.messages.push(StoredMessage {
            shown,
            until,
            end_at: None,
            confirm: TextConfirm::No,
        });
        // the oldest goes first, a text to be acknowledged stays
        while self.messages.len() > MESSAGES_KEPT {
            let Some(oldest) = self.messages.iter().position(|stored| !stored.shown.acknowledge) else {
                break;
            };
            self.messages.remove(oldest);
        }
        self.information_sound = self.information_sound.wrapping_add(1);
    }

    pub(super) fn new_message(&mut self, code: String, important: bool, acknowledge: bool) -> TextMessage {
        self.message_counter = self.message_counter.wrapping_add(1);
        TextMessage {
            id: self.message_counter,
            code,
            important,
            acknowledge,
        }
    }

    pub(super) fn unsay(&mut self, code: &str) {
        self.messages.retain(|stored| stored.shown.code != code);
    }

    pub(super) fn expire_messages(&mut self) {
        let (clock, odometer) = (self.clock, self.odometer);
        self.messages.retain(|stored| {
            stored.shown.acknowledge
                || !(stored.until.is_some_and(|until| clock >= until)
                    || stored.end_at.is_some_and(|end| odometer >= end))
        });
        if !self.messages.iter().any(|stored| stored.shown.acknowledge) {
            self.drop_ack(Acknowledgement::Text);
        }
    }

    /// What the driver machine interface shows at the moment.
    pub fn display(&self) -> EtcsDisplay {
        let supervises = self.supervises_authority();
        let mut display = EtcsDisplay {
            powered: self.powered,
            mode: self.mode,
            level: self.level.filter(|_| self.start == StartStep::Running),
            stored_level: Some(self.stored_level),
            start: self.start,
            acknowledgement: self.acks.first().map(|asked| asked.kind),
            acknowledged_level: if self.has_transition {
                Some(self.transition.level)
            } else {
                self.level
            },
            supervision: self.supervision,
            planning: matches!(self.mode, EtcsMode::FullSupervision | EtcsMode::OnSight),
            brake: if self.brakes.emergency {
                BrakeShown::Emergency
            } else if self.brakes.service {
                BrakeShown::Service
            } else {
                BrakeShown::None
            },
            override_active: self.overriding.is_some(),
            radio: self.radio,
            radio_block_centre: self.radio_block_centre,
            driver_id: self.driver_id,
            train_running_number: self.train_running_number,
            train_data: self.entered.clone(),
            train_data_valid: self.train_data_valid,
            brake_regime: self.brake_regime,
            brake_test: self.test.result,
            information_sound: self.information_sound,
            conditions_automatic: self.config.train_interface,
            ..EtcsDisplay::default()
        };
        if self.has_transition {
            display.announced_level = Some(self.transition.level);
            display.announced_distance = Some((self.transition.at - self.odometer).max(0.0));
        }
        if supervises {
            self.show_profile(&mut display);
        }
        // a text to be acknowledged first
        display.messages = self.messages.iter().map(|stored| stored.shown.clone()).collect();
        display.messages.sort_by_key(|message| !message.acknowledge);
        if running(self.mode) {
            display.conditions = self.track_conditions.states(CONDITIONS_SHOWN);
        }
        if self.mode == EtcsMode::StaffResponsible {
            display.staff_responsible_speed = self.mode_speed();
        }
        display.staff_responsible_distance = self
            .staff_responsible_end()
            .map(|end| (end - self.odometer).max(0.0));
        // a crossing not protected told once its start is the target shown, or once its speed is in force, till the head leaves it
        // (5.16.1.5)
        display.level_crossing_not_protected = supervises
            && self.crossings.iter().any(|stored| {
                let shown = self.supervision.target_monitoring
                    && (self.supervision.target_location - stored.crossing.start).abs() < 1.0;
                (stored.passing_from.is_some() || shown)
                    && self.odometer < stored.crossing.start + stored.crossing.length
            });
        display
    }

    /// The speeds, the gradients and the end of the authority ahead shown on the planning area.
    fn show_profile(&self, display: &mut EtcsDisplay) {
        display.speeds = self
            .most_restrictive_profile()
            .iter()
            .map(|step| SpeedStep {
                start: (step.start - self.odometer).max(0.0),
                speed: step.speed,
            })
            .collect();
        display.gradients = self
            .gradients
            .iter()
            .filter(|step| step.start > self.odometer - GRADIENTS_BEHIND)
            .map(|step| GradientStep {
                start: step.start - self.odometer,
                gradient: step.gradient,
            })
            .collect();
        if let Some(authority) = &self.authority {
            display.speeds.push(SpeedStep {
                start: (authority.end_of_authority - self.odometer).max(0.0),
                speed: authority.target_speed,
            });
        }
    }
}
