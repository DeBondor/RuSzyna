// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.cpp
//! The speed profile and the targets of what the train knows, supervised, and the brakes which follow.

use super::*;
use crate::etcs::curves::{
    BrakeModel, Monitoring, SupervisionInput, SupervisionStatus, TargetKind, next_status,
};

/// A speed in force over a stretch \[m\] on the odometer.
#[derive(Clone, Copy)]
struct SpeedSpan {
    start: f64,
    /// `f64::MAX` for one without an end.
    end: f64,
    speed: f64,
}

/// \[km/h\] the speed the head of a train `length` long at `front` may run at: the lowest of the spans the train is over.
fn speed_over(spans: &[SpeedSpan], front: f64, length: f64, ceiling: f64) -> f64 {
    spans
        .iter()
        .filter(|span| span.start <= front && span.end > front - length)
        .fold(ceiling, |speed, span| speed.min(span.speed))
}

impl EtcsOnboard {
    /// \[km/h\] the speed of the train as last confirmed, which the brake model takes too: data being entered anew doesn't
    /// change it.
    pub(super) fn train_speed(&self) -> f64 {
        if self.train.is_valid() {
            self.train.max_speed
        } else {
            self.config.max_speed
        }
    }

    /// \[km/h\] of the mode; `f64::MAX` for one without a speed of its own.
    pub(super) fn mode_speed(&self) -> f64 {
        if self.overriding.is_some() {
            return values::OVERRIDE_SPEED;
        }
        match self.mode {
            EtcsMode::StaffResponsible => self
                .staff_responsible
                .speed
                .unwrap_or(values::STAFF_RESPONSIBLE_SPEED),
            EtcsMode::Shunting => values::SHUNTING_SPEED,
            EtcsMode::OnSight => values::ON_SIGHT_SPEED,
            EtcsMode::LimitedSupervision => values::LIMITED_SUPERVISION_SPEED,
            EtcsMode::Unfitted => values::UNFITTED_SPEED,
            _ => f64::MAX,
        }
    }

    /// The speeds ahead of what the train knows, from its head on.
    pub(super) fn most_restrictive_profile(&self) -> Vec<SpeedStep> {
        let ceiling = self
            .train_speed()
            .min(self.config.max_speed)
            .min(self.mode_speed());
        if !self.supervises_authority() {
            return vec![SpeedStep {
                start: self.odometer,
                speed: ceiling,
            }];
        }
        // the static profile, the temporary restrictions and the areas of the mode profile: a higher speed is in force once the
        // whole train is past the lower one
        let mut spans = Vec::new();
        for (index, step) in self.static_profile.iter().enumerate() {
            spans.push(SpeedSpan {
                start: step.start,
                end: self
                    .static_profile
                    .get(index + 1)
                    .map_or(f64::MAX, |next| next.start),
                speed: step.speed,
            });
        }
        spans.extend(self.restrictions.iter().map(|restriction| SpeedSpan {
            start: restriction.start,
            end: restriction.start + restriction.length,
            speed: restriction.speed,
        }));
        spans.extend(self.crossings.iter().filter_map(|stored| {
            Some(SpeedSpan {
                start: stored.passing_from?,
                end: stored.crossing.start + stored.crossing.length,
                speed: stored.crossing.speed,
            })
        }));
        spans.extend(self.mode_areas.iter().map(|area| SpeedSpan {
            start: area.start,
            end: if area.mode == AreaMode::Shunting {
                f64::MAX
            } else {
                area.start + area.length
            },
            speed: area.speed,
        }));
        let mut places = vec![self.odometer];
        for span in &spans {
            places.push(span.start);
            if span.end < f64::MAX {
                places.push(span.end + self.train.length);
            }
        }
        // a place that is not a number is of no use
        places.retain(|place| *place >= self.odometer);
        places.sort_by(f64::total_cmp);
        let mut profile: Vec<SpeedStep> = Vec::new();
        for start in places {
            let speed = speed_over(&spans, start, self.train.length, ceiling);
            if profile.last().is_none_or(|last| last.speed != speed) {
                profile.push(SpeedStep { start, speed });
            }
        }
        profile
    }

    /// What the train is to brake to.
    fn targets_of(&self, profile: &[SpeedStep]) -> Vec<Target> {
        let stop = |kind, location, release| Target {
            kind,
            location,
            speed: 0.0,
            release,
        };
        let mut targets: Vec<Target> = profile
            .windows(2)
            .filter(|steps| steps[1].speed < steps[0].speed)
            .map(|steps| Target {
                kind: TargetKind::SpeedDecrease,
                location: steps[1].start,
                speed: steps[1].speed,
                release: false,
            })
            .collect();
        // the end of the distance of the staff responsible mode, braked to as to an end of an authority (4.4.11.1.3 b)
        if let Some(end) = self.staff_responsible_end() {
            targets.push(stop(TargetKind::EndOfAuthority, end, false));
            targets.push(stop(TargetKind::SupervisedLocation, end, false));
        }
        if !self.supervises_authority() {
            return targets;
        }
        // the start of a level crossing not protected: an end and a supervised location with no release speed (3.12.5.8)
        for stored in self
            .crossings
            .iter()
            .filter(|stored| stored.passing_from.is_none())
        {
            targets.push(stop(TargetKind::EndOfAuthority, stored.crossing.start, false));
            targets.push(stop(TargetKind::SupervisedLocation, stored.crossing.start, false));
        }
        let Some(authority) = &self.authority else {
            return targets;
        };
        if authority.target_speed > 0.0 {
            // the limit of the authority: a lower speed there, not an end
            targets.push(Target {
                kind: TargetKind::SpeedDecrease,
                location: authority.end_of_authority,
                speed: authority.target_speed,
                release: false,
            });
            return targets;
        }
        targets.push(stop(TargetKind::EndOfAuthority, authority.end_of_authority, true));
        targets.push(stop(
            TargetKind::SupervisedLocation,
            authority.end_of_authority + authority.danger_point,
            true,
        ));
        targets
    }

    pub(super) fn supervise(&mut self) {
        let moving = !self.standing();
        if !running(self.mode) || self.mode == EtcsMode::NationalSystem {
            self.supervision = Supervision::default();
            self.brakes.supervision_service = false;
            self.brakes.service = self.service_for_acknowledgement || self.contact_lost;
            self.brakes.emergency = self.mode == EtcsMode::Trip
                || self.runaway
                || (self.brakes.emergency && moving && self.mode != EtcsMode::StandBy);
            self.brakes.traction_cut_off = self.brakes.service || self.brakes.emergency;
            return;
        }
        let profile = self.most_restrictive_profile();
        let targets = self.targets_of(&profile);
        if self.supervisor_dirty || targets != self.prepared_targets {
            let model = BrakeModel {
                train: self.train.clone(),
                traction_cut_off: self.config.traction_cut_off,
            };
            self.supervisor.prepare(model, &targets, &self.gradients);
            self.prepared_targets = targets;
            self.supervisor_dirty = false;
        }
        // the release speed of the authority, or worked out on board from its danger point when it gives none (3.13.9.4.3)
        let release_speed = match &self.authority {
            Some(authority) if self.supervises_authority() && authority.target_speed <= 0.0 => {
                if authority.release_speed > 0.0 {
                    authority.release_speed
                } else {
                    self.supervisor.release_speed()
                }
            }
            _ => 0.0,
        };
        let previous = self.supervision;
        self.supervision = self.supervisor.supervise(&SupervisionInput {
            front: self.odometer,
            speed: self.speed,
            acceleration: self.acceleration,
            profile: &profile,
            release_speed,
        });
        self.follow_status(&previous);
        // the brakes: the emergency one until the train stands, the service one of the supervision until the speed is back under
        // the permitted one. the traction is cut off with a brake applied, not by the warning, which only sounds (3.13.10.3)
        let now = &mut self.supervision;
        let brakes = &mut self.brakes;
        brakes.emergency = now.emergency_brake
            || self.runaway
            || self.emergency_for_acknowledgement
            || (brakes.emergency && moving);
        brakes.supervision_service =
            now.service_brake || (brakes.supervision_service && self.speed > now.permitted);
        brakes.service = brakes.supervision_service
            || self.service_for_acknowledgement
            || self.post_trip_back
            || self.contact_lost;
        brakes.traction_cut_off = brakes.service || brakes.emergency;
        let commanded = brakes.supervision_service || brakes.emergency;
        now.status = next_status(previous.status, now, self.speed, commanded);
        // a brake intervention released without an acknowledgement: the information sound (ERA_ERTMS_015560 8.2.2.3.6)
        if previous.status == SupervisionStatus::Intervention && now.status != SupervisionStatus::Intervention
        {
            self.information_sound = self.information_sound.wrapping_add(1);
        }
    }

    /// The monitoring as it follows the last one, with the information sound of a new target.
    fn follow_status(&mut self, previous: &Supervision) {
        let now = &mut self.supervision;
        // the target speed monitoring lasts while its target is ahead: a train braking harder than the curve doesn't fall back to
        // the ceiling speed monitoring as its indication moves on with the lower speed (3.13.10.4)
        let same_target = (previous.target_location - now.target_location).abs() < 1.0
            && previous.target_speed == now.target_speed;
        if now.monitoring == Monitoring::Ceiling
            && previous.monitoring != Monitoring::Ceiling
            && same_target
            && now.target_distance.is_some_and(|distance| distance > 0.0)
        {
            now.monitoring = Monitoring::Target;
            now.target_monitoring = true;
            now.release_speed = previous.release_speed;
            now.time_to_indication = None;
        }
        // the time to indication shown in the full supervision: the information sound, once for a target (ERA_ERTMS_015560
        // 8.2.2.5.7)
        if self.mode == EtcsMode::FullSupervision
            && now.time_to_indication.is_some()
            && self
                .time_to_indication_target
                .is_none_or(|last| (now.target_location - last).abs() >= 1.0)
        {
            self.time_to_indication_target = Some(now.target_location);
            self.information_sound = self.information_sound.wrapping_add(1);
        }
        // the information sound as the train comes into the target or the release speed monitoring, and as the most restrictive
        // target changes in it; not in limited supervision (ERA_ERTMS_015560 7.4.1.1, 7.5.1.1)
        if self.mode == EtcsMode::LimitedSupervision {
            return;
        }
        let left_ceiling =
            previous.monitoring == Monitoring::Ceiling && now.monitoring != Monitoring::Ceiling;
        let new_target =
            previous.monitoring == Monitoring::Target && now.monitoring == Monitoring::Target && !same_target;
        if left_ceiling || new_target {
            self.information_sound = self.information_sound.wrapping_add(1);
        }
    }
}
