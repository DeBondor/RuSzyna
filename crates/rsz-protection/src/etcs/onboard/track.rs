// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.cpp
//! What the balise groups and the radio block centre tell, taken into what the train knows.

use super::messages::text_code;
use super::*;

/// \[m\] two areas of the mode profile which start so near each other are one.
const SAME_AREA: f64 = 1.0;

/// Of each kind, the most things of the track kept: MaSzyna has no bound, and a scenery stays far below it.
const MOST_KEPT: usize = 1000;

fn drop_oldest<T>(kept: &mut Vec<T>) {
    let over = kept.len().saturating_sub(MOST_KEPT);
    kept.drain(..over);
}

impl EtcsOnboard {
    /// The head, or the antenna, ran over a balise group. Returns whether the unit takes it.
    pub fn read(&mut self, message: &EtcsMessage) -> bool {
        use EtcsLevel::{Level1, Level2};
        // in shunting, with or without a mission, a balise group only trips the train by "stop if in shunting"; the rest isn't
        // taken (SUBSET-026 4.4.8.1.1, 4.4.8.1.5)
        if self.mode == EtcsMode::Shunting {
            if message.stop_if_in_shunting {
                self.trip("trip_stop_in_shunting");
            }
            return true;
        }
        if self.start != StartStep::Running || (!running(self.mode) && self.mode != EtcsMode::Trip) {
            return false;
        }
        if let Some(order) = &message.level_transition {
            self.announce(order);
        }
        let etcs_area = matches!(self.level, Some(Level1 | Level2))
            || self.transition_to(Level1)
            || self.transition_to(Level2);
        if etcs_area {
            self.take_announcements(message);
        }
        // the authority of level 1 is taken in level 1, and before its border, so the train runs on in full supervision past it
        let in_level1 = self.level == Some(Level1);
        if !in_level1 && !self.transition_to(Level1) {
            return true;
        }
        if in_level1
            && self.mode == EtcsMode::StaffResponsible
            && message.stop_if_in_staff_responsible
            && self.overriding.is_none()
        {
            self.trip("trip_stop_in_staff_responsible");
            return true;
        }
        // the post trip takes no authority of a balise group: Start takes the train into the staff responsible mode first
        // (4.4.14.1.6)
        if message.authority.is_none() || self.mode == EtcsMode::PostTrip {
            return true;
        }
        // the override lets the train past the signal at stop: the authority of its group, ending at the signal, isn't taken
        if self.overriding.is_some() && message.stop_if_in_staff_responsible {
            return true;
        }
        self.accept(message);
        // on sight and limited supervision last to the end of their area (mode_profile())
        if in_level1 && self.mode == EtcsMode::StaffResponsible {
            self.enter_mode(EtcsMode::FullSupervision);
        }
        true
    }

    /// The session with the radio block centre is open: the vehicle hands it its messages.
    pub fn radio_session(&self) -> bool {
        // the radio block centre sends the authority in level 2, and before its border; not in a radio hole (3.12.1.3)
        self.radio == RadioState::Connected
            && (self.level == Some(EtcsLevel::Level2) || self.transition_to(EtcsLevel::Level2))
            && !self.track_conditions.in_radio_hole()
    }

    /// A message of the radio block centre the train has a session with. Returns whether the unit takes it.
    pub fn radio(&mut self, message: &EtcsMessage) -> bool {
        let waiting_for_start = self.mode == EtcsMode::StandBy && self.start == StartStep::Running;
        if !self.radio_session() || (!running(self.mode) && !waiting_for_start) {
            return false;
        }
        self.last_radio = self.clock;
        if self.contact_lost {
            self.contact_lost = false;
            self.unsay("communication_error");
        }
        if self.stop_by_radio(message.emergency_stop) {
            return true;
        }
        if let Some(order) = &message.level_transition {
            self.announce(order);
        }
        self.take_announcements(message);
        if message.authority.is_none() {
            return true;
        }
        // in the staff responsible mode and the post trip the radio block centre gives an authority once Start asked for it (Ir-1b
        // 17.4): a train let past a signal by the dispatcher isn't taken back to the signal behind it
        let asked = waiting_for_start || matches!(self.mode, EtcsMode::StaffResponsible | EtcsMode::PostTrip);
        if asked && !self.authority_requested {
            return true;
        }
        self.accept(message);
        if self.level == Some(EtcsLevel::Level2) && asked {
            self.authority_requested = false;
            self.drop_ack(Acknowledgement::StaffResponsible);
            self.enter_mode(EtcsMode::FullSupervision);
        }
        true
    }

    /// An unconditional emergency stop of the radio block centre, or its revocation. Returns whether the train is stopped by
    /// it.
    fn stop_by_radio(&mut self, stop: bool) -> bool {
        if stop {
            // the unconditional emergency stop trips a train the system supervises (SUBSET-026 3.10, Ir-1b 20.1)
            let supervised = self.supervises_authority() || self.mode == EtcsMode::StaffResponsible;
            if !self.emergency_stopped && supervised {
                self.trip("trip_emergency_stop");
            }
            self.emergency_stopped = true;
            return true;
        }
        if self.emergency_stopped {
            self.emergency_stopped = false;
            self.say_for_a_while("emergency_stop_revoked", true);
        }
        false
    }

    /// A transition to the level is announced.
    fn transition_to(&self, level: EtcsLevel) -> bool {
        self.has_transition && self.transition.level == level
    }

    fn accept(&mut self, message: &EtcsMessage) {
        let base = self.odometer;
        if let Some(authority) = message.authority {
            self.authority = Some(MovementAuthority {
                end_of_authority: authority.end_of_authority + base,
                ..authority
            });
        }
        self.static_profile = message
            .speed_profile
            .iter()
            .map(|step| SpeedStep {
                start: base + step.start,
                speed: step.speed,
            })
            .collect();
        if !message.gradients.is_empty() {
            self.gradients = message
                .gradients
                .iter()
                .map(|step| GradientStep {
                    start: base + step.start,
                    gradient: step.gradient,
                })
                .collect();
        }
        self.supervisor_dirty = true;
    }

    /// What a message announces beside the authority: track conditions, temporary restrictions, mode areas, a text.
    fn take_announcements(&mut self, message: &EtcsMessage) {
        let base = self.odometer;
        self.track_conditions.take(&message.conditions, base);
        self.restrictions
            .retain(|stored| !message.revoked_restrictions.contains(&stored.id));
        for given in &message.restrictions {
            let restriction = SpeedRestriction {
                start: base + given.start,
                ..*given
            };
            // a restriction of the same number replaces the one stored; one without a number those over the same track (3.11.5)
            self.restrictions.retain(|stored| {
                if restriction.id != 0 {
                    stored.id != restriction.id
                } else {
                    !(stored.start < restriction.start + restriction.length
                        && restriction.start < stored.start + stored.length)
                }
            });
            self.restrictions.push(restriction);
        }
        for given in &message.mode_areas {
            let area = ModeArea {
                start: base + given.start,
                ..*given
            };
            self.mode_areas
                .retain(|stored| (stored.start - area.start).abs() >= SAME_AREA);
            self.mode_areas.push(area);
        }
        self.take_crossings(&message.level_crossings);
        self.take_text(&message.text);
        drop_oldest(&mut self.restrictions);
        drop_oldest(&mut self.mode_areas);
        drop_oldest(&mut self.crossings);
        drop_oldest(&mut self.messages);
        self.supervisor_dirty = true;
    }

    fn take_crossings(&mut self, given: &[LevelCrossing]) {
        for crossing in given {
            // a crossing of the same identity replaces the one stored; one protected is passed as the line (3.12.5.3)
            self.crossings.retain(|stored| stored.crossing.id != crossing.id);
            if crossing.protected {
                continue;
            }
            self.crossings.push(Crossing {
                crossing: LevelCrossing {
                    start: crossing.start + self.odometer,
                    ..*crossing
                },
                passing_from: None,
            });
        }
    }

    fn take_text(&mut self, text: &TrackText) {
        if text.text.is_empty() {
            return;
        }
        let code = text_code(&text.text);
        self.unsay(&code);
        let confirmed = text.confirm != TextConfirm::No;
        let end_at = text.length.map(|length| self.odometer + length);
        let until = (end_at.is_none() && !confirmed).then_some(self.clock + values::MESSAGE_TIME);
        let shown = self.new_message(code, text.important, confirmed);
        self.messages.push(StoredMessage {
            shown,
            until,
            end_at,
            confirm: text.confirm,
        });
        if confirmed {
            self.ask(Acknowledgement::Text);
        } else if text.important {
            // an auxiliary text comes without it (ERA_ERTMS_015560 8.2.3.4.7 h)
            self.information_sound = self.information_sound.wrapping_add(1);
        }
    }

    /// The areas of the mode profile the train reaches and leaves.
    pub(super) fn mode_profile(&mut self) {
        // reaching an area changes neither the list nor whether an authority is supervised: the areas are of the modes which do
        // supervise one, and shunting only comes with the acknowledgement
        for index in 0..self.mode_areas.len() {
            let Some(&area) = self.mode_areas.get(index) else {
                break;
            };
            let inside = self.odometer >= area.start
                && (area.mode == AreaMode::Shunting || self.odometer < area.start + area.length);
            if inside && self.supervises_authority() {
                self.reach_mode_area(&area);
            }
        }
        // an area of on sight or of limited supervision the whole train left: full supervision again, unless the train is in another
        let front = self.odometer;
        let rear = self.odometer - self.train.length;
        let left = |area: &ModeArea| area.mode != AreaMode::Shunting && rear > area.start + area.length;
        let within = |area: &ModeArea| front >= area.start && rear <= area.start + area.length;
        if matches!(self.mode, EtcsMode::OnSight | EtcsMode::LimitedSupervision)
            && self.authority.is_some()
            && self.mode_areas.iter().any(left)
            && !self.mode_areas.iter().any(within)
        {
            self.enter_mode(EtcsMode::FullSupervision);
        }
        let known = self.mode_areas.len();
        self.mode_areas.retain(|area| !left(area));
        if self.mode_areas.len() < known {
            self.supervisor_dirty = true;
        }
    }

    fn reach_mode_area(&mut self, area: &ModeArea) {
        // the head reached the area: on sight and limited supervision right away, shunting once the driver acknowledges it; the
        // service brake follows an acknowledgement late (SUBSET-026 4.6.3)
        if area.mode != AreaMode::Shunting {
            self.enter_mode(area.mode.into());
        }
        // each area is asked for once
        if self
            .mode_area_asked
            .is_some_and(|asked| (area.start - asked).abs() < SAME_AREA)
        {
            return;
        }
        self.mode_area_asked = Some(area.start);
        self.ask(match area.mode {
            AreaMode::OnSight => Acknowledgement::OnSight,
            AreaMode::Shunting => Acknowledgement::Shunting,
            AreaMode::LimitedSupervision => Acknowledgement::LimitedSupervision,
        });
    }

    fn announce(&mut self, order: &LevelTransition) {
        // the level of the highest priority the train is fitted for, as the table of packet 41 orders them; none: the order is left
        // as it is
        let Some(level) = std::iter::once(order.level)
            .chain(order.alternatives.iter().copied())
            .find(|level| self.is_fitted(*level))
        else {
            return;
        };
        if Some(level) == self.level || self.transition_to(level) {
            return;
        }
        self.has_transition = true;
        self.transition = LevelTransition {
            level,
            at: order.at + self.odometer,
            ..order.clone()
        };
        self.say(&announcement_of(level));
        // to level 0 and to the national system the driver acknowledges, not in the mode NL (5.10.4.1): asked for as the head passes
        // the place the track gave in rear of the border, or as the order comes
        let acknowledged =
            matches!(level, EtcsLevel::Level0 | EtcsLevel::Ntc) && self.mode != EtcsMode::NonLeading;
        self.transition_ack_from = acknowledged.then(|| match order.acknowledge_window {
            Some(window) => (self.transition.at - window).max(self.odometer),
            None => self.odometer,
        });
        self.ask_transition_acknowledgement();
        if level == EtcsLevel::Level2 && self.radio != RadioState::Connected {
            self.call_radio_block_centre(order.rbc);
        }
    }

    /// The acknowledgement of the transition announced asked for, once the head is in its window.
    pub(super) fn ask_transition_acknowledgement(&mut self) {
        if self.transition_ack_from.is_none_or(|from| self.odometer < from) {
            return;
        }
        self.transition_ack_from = None;
        self.ask(Acknowledgement::LevelTransition);
    }
}
