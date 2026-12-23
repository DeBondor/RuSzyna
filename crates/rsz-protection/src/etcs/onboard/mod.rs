// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcsonboard.h, physics/etcs/etcsonboard.cpp
//! The ETCS on board: its state and the step of the simulation. The requests of the driver are in `driver`, what the track
//! tells in `track`, the speed and distance monitoring in `supervise`, the messages and the display in `messages`.

mod brake_test;
mod driver;
mod messages;
mod supervise;
mod track;

use rsz_core::End;
use serde::{Deserialize, Serialize};

use super::conditions::{TrackConditions, TrainPlace};
use super::curves::{Supervision, Supervisor, Target, lerp, values};
use super::display::{Acknowledgement, BrakeTest, RadioState, StartStep};
use super::types::*;
use crate::atp::{AtpDemand, AtpInputs};
use brake_test::{TestPhase, TestState};
use messages::{Asked, StoredMessage};

/// \[s\] of the power up test.
const POWER_UP_TIME: f64 = 8.0;
/// \[s\] to open a session with the radio block centre.
const RADIO_CONNECT_TIME: f64 = 3.0;
/// \[km/h\] below the train stands.
const STANDSTILL: f64 = 0.1;
/// \[s\] of each of the two lags the estimate of the acceleration goes through.
const ACCELERATION_LAG: f64 = 1.0;
/// \[m\] past the end of the authority before the train trips.
const TRIP_TOLERANCE: f64 = 1.0;

/// What the unit is fitted with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EtcsConfig {
    /// Fitted for level 1.
    pub level1: bool,
    /// Fitted for level 2.
    pub level2: bool,
    /// SHP, run as the specific transmission module.
    pub national_system: bool,
    /// \[s\] of the vehicle, from the command of the brake to the traction gone.
    pub traction_cut_off: f64,
    /// \[km/h\] of the vehicle, offered at the train data.
    pub max_speed: f64,
    /// The vehicle lowers the pantographs over a powerless section by itself.
    pub train_interface: bool,
    /// \[m\] the Eurobalise antenna behind the head of the train.
    pub antenna: f64,
}

impl Default for EtcsConfig {
    fn default() -> Self {
        Self {
            level1: false,
            level2: false,
            national_system: false,
            traction_cut_off: 1.0,
            max_speed: 160.0,
            train_interface: false,
            antenna: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Brakes {
    service: bool,
    emergency: bool,
    traction_cut_off: bool,
    /// Of the speed and distance monitoring, till the speed is back at the permitted one.
    supervision_service: bool,
}

/// A level crossing not protected ahead, on the odometer: its start an end of the authority and a supervised location, till
/// the speed of the crossing takes over from where the train is (SUBSET-026 5.16).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Crossing {
    crossing: LevelCrossing,
    /// \[m\] on the odometer the speed of the crossing is in force from.
    passing_from: Option<f64>,
}

/// The staff responsible mode as the driver set it (SUBSET-026 4.4.11.1.5).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct StaffResponsible {
    /// \[km/h\] entered by the driver; `None` for the national value.
    speed: Option<f64>,
    /// \[m\] on the odometer the distance the driver entered ends at.
    end: Option<f64>,
}

/// The override of the end of the authority.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Override {
    /// \[m\] on the odometer.
    from: f64,
    timer: f64,
}

/// The ETCS on board (the EVC): its levels and modes, the start of a mission, the level transitions, the supervision of the
/// speed and the distance, the trip, the override, the shunting and the test of its emergency brake.
///
/// It reads the balise groups of level 1 ([`Self::read`]) and gets the messages of the radio block centre of level 2
/// ([`Self::radio`]). The driver talks to it through a DMI, which hands it what was entered ([`Self::request`]) and shows
/// what it tells ([`Self::display`]). The national system SHP runs as its specific transmission module: in the mode SN, and
/// in level 0, the SHP unit of the vehicle acts, otherwise it is left out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EtcsOnboard {
    config: EtcsConfig,
    powered: bool,
    power_up_timer: f64,
    /// \[s\] since powered.
    clock: f64,
    mode: EtcsMode,
    level: Option<EtcsLevel>,
    stored_level: EtcsLevel,
    start: StartStep,
    /// What the driver is asked to acknowledge, in the order asked (ERA_ERTMS_015560 5.4.1.9).
    acks: Vec<Asked>,
    driver_id: i32,
    train_running_number: i32,
    /// As validated, the one the supervision takes.
    train: TrainData,
    /// As the driver enters it, taken once confirmed (ERA_ERTMS_015560 10.6).
    entered: TrainData,
    brake_regime: BrakeRegime,
    train_data_valid: bool,
    radio_block_centre: i32,
    radio: RadioState,
    radio_timer: f64,
    /// Level 2: an authority asked for by Start, out of the staff responsible mode or the post trip.
    authority_requested: bool,
    staff_responsible: StaffResponsible,
    // what the track gave, on the odometer
    odometer: f64,
    /// \[km/h\]
    speed: f64,
    /// \[m/s2\] of the change of the speed, smoothed once.
    measured_acceleration: f64,
    /// \[m/s2\] smoothed again, for the supervision.
    acceleration: f64,
    /// Driven from, as the last update had it.
    cab: Option<End>,
    authority: Option<MovementAuthority>,
    static_profile: Vec<SpeedStep>,
    gradients: Vec<GradientStep>,
    mode_areas: Vec<ModeArea>,
    restrictions: Vec<SpeedRestriction>,
    crossings: Vec<Crossing>,
    track_conditions: TrackConditions,
    /// The transition below is still ahead.
    has_transition: bool,
    /// The last transition announced.
    transition: LevelTransition,
    /// A transition which needs the acknowledgement: it's asked for once the head passes this place \[m\] on the odometer.
    transition_ack_from: Option<f64>,
    overriding: Option<Override>,
    post_trip_from: f64,
    /// \[m\] on the odometer the head reached farthest in the mode: the reverse movement protection supervises a movement back
    /// from it.
    farthest: f64,
    /// The emergency brake of a movement back, till the driver acknowledges it at a standstill.
    runaway: bool,
    /// The post trip: the distance allowed back overpassed, the service brake.
    post_trip_back: bool,
    // the curves are made again from the rest of the state after it is read back
    #[serde(skip)]
    supervisor: Supervisor,
    #[serde(skip, default = "dirty")]
    supervisor_dirty: bool,
    #[serde(skip)]
    prepared_targets: Vec<Target>,
    supervision: Supervision,
    brakes: Brakes,
    /// A level transition, a mode of the mode profile or a text not acknowledged in time.
    service_for_acknowledgement: bool,
    /// A text of the track not acknowledged, which asks for the emergency brake.
    emergency_for_acknowledgement: bool,
    /// \[s\] of the clock the last message of the radio block centre came at, or the session was opened.
    last_radio: f64,
    /// T_NVCONTACT ran out: the service brake till a message comes (3.16.3.4).
    contact_lost: bool,
    /// An unconditional emergency stop of the radio block centre not revoked yet.
    emergency_stopped: bool,
    /// \[m\] the start of the area of the mode profile its mode was asked for.
    mode_area_asked: Option<f64>,
    test: TestState,
    messages: Vec<StoredMessage>,
    message_counter: i32,
    information_sound: i32,
    /// \[m\] on the odometer, of the target whose time to indication sounded.
    time_to_indication_target: Option<f64>,
}

fn dirty() -> bool {
    true
}

impl Default for EtcsOnboard {
    fn default() -> Self {
        Self::new(EtcsConfig::default())
    }
}

impl EtcsOnboard {
    /// A unit powered off.
    pub fn new(config: EtcsConfig) -> Self {
        Self {
            config,
            powered: false,
            power_up_timer: 0.0,
            clock: 0.0,
            mode: EtcsMode::NoPower,
            level: None,
            stored_level: EtcsLevel::Level1,
            start: StartStep::NotStarted,
            acks: Vec::new(),
            driver_id: 0,
            train_running_number: 0,
            train: TrainData::default(),
            entered: TrainData::default(),
            brake_regime: BrakeRegime::P,
            train_data_valid: false,
            radio_block_centre: 0,
            radio: RadioState::None,
            radio_timer: 0.0,
            authority_requested: false,
            staff_responsible: StaffResponsible::default(),
            odometer: 0.0,
            speed: 0.0,
            measured_acceleration: 0.0,
            acceleration: 0.0,
            cab: None,
            authority: None,
            static_profile: Vec::new(),
            gradients: Vec::new(),
            mode_areas: Vec::new(),
            restrictions: Vec::new(),
            crossings: Vec::new(),
            track_conditions: TrackConditions::default(),
            has_transition: false,
            transition: LevelTransition::default(),
            transition_ack_from: None,
            overriding: None,
            post_trip_from: 0.0,
            farthest: 0.0,
            runaway: false,
            post_trip_back: false,
            supervisor: Supervisor::default(),
            supervisor_dirty: true,
            prepared_targets: Vec::new(),
            supervision: Supervision::default(),
            brakes: Brakes::default(),
            service_for_acknowledgement: false,
            emergency_for_acknowledgement: false,
            last_radio: 0.0,
            contact_lost: false,
            emergency_stopped: false,
            mode_area_asked: None,
            test: TestState::default(),
            messages: Vec::new(),
            message_counter: 0,
            information_sound: 0,
            time_to_indication_target: None,
        }
    }

    /// What the unit is fitted with.
    pub fn config(&self) -> &EtcsConfig {
        &self.config
    }

    /// The unit fitted otherwise, its state kept.
    pub fn set_config(&mut self, config: EtcsConfig) {
        self.config = config;
        self.supervisor_dirty = true;
    }

    /// The unit has a level of the ETCS at all.
    pub fn is_equipped(&self) -> bool {
        self.config.level1 || self.config.level2
    }

    /// The mode it is in.
    pub fn mode(&self) -> EtcsMode {
        self.mode
    }

    /// The level of the last mission, `None` before the first.
    pub fn level(&self) -> Option<EtcsLevel> {
        self.level
    }

    /// The national system acts: the train runs in the mode SN or in level 0, where SHP works beside the ETCS (Ir-1b 2.24),
    /// or the ETCS is out of the way.
    pub fn national_system_active(&self) -> bool {
        matches!(
            self.mode,
            EtcsMode::NationalSystem
                | EtcsMode::Unfitted
                // the ETCS which doesn't supervise the train leaves it to the national system, as the Vectron with its ETCS cut
                // off does
                | EtcsMode::NoPower
                | EtcsMode::StandBy
                | EtcsMode::Isolation
                | EtcsMode::SystemFailure
        )
    }

    /// The number of the radio block centre called.
    pub fn radio_block_centre(&self) -> i32 {
        self.radio_block_centre
    }

    /// \[m\] the head of the train on the odometer.
    pub fn odometer(&self) -> f64 {
        self.odometer
    }

    /// Grows by each event the information sound goes with: a new message, a request refused.
    pub fn information_sound(&self) -> i32 {
        self.information_sound
    }

    /// The outcome of the last step of the speed and distance monitoring.
    pub fn supervision(&self) -> &Supervision {
        &self.supervision
    }

    /// The track conditions the train knows.
    pub fn track_conditions(&self) -> &TrackConditions {
        &self.track_conditions
    }

    /// A step of the simulation, `dt` \[s\] long: what the unit asks of the vehicle.
    pub fn update(&mut self, inputs: &AtpInputs, dt: f64) -> AtpDemand {
        self.power(inputs.powered, dt);
        if !self.powered || self.mode == EtcsMode::NoPower {
            return AtpDemand::default();
        }
        self.move_on(inputs, dt);
        self.protect_movement(inputs);
        self.run_brake_test(inputs, dt);
        self.transitions(dt);
        self.supervise();
        self.expire_messages();
        self.demand()
    }

    fn power(&mut self, supplied: bool, dt: f64) {
        if !supplied {
            if self.powered {
                self.switch_off();
            }
            return;
        }
        if !self.powered {
            self.powered = true;
            self.power_up_timer = 0.0;
            self.clock = 0.0;
            self.say("power_up_test");
        }
        self.clock += dt;
        if self.mode != EtcsMode::NoPower {
            return;
        }
        self.power_up_timer += dt;
        if self.power_up_timer < POWER_UP_TIME {
            return;
        }
        // the test passed: stand by, the driver id is asked for, and the test of the brakes is due after the restart
        self.unsay("power_up_test");
        self.enter_mode(EtcsMode::StandBy);
        self.start = StartStep::DriverId;
        self.test.result = BrakeTest::Due;
        self.say("brake_test_due");
    }

    /// The mission ends with the power: what was entered of the train stays, as the EVC stores it.
    fn switch_off(&mut self) {
        self.powered = false;
        self.mode = EtcsMode::NoPower;
        self.start = StartStep::NotStarted;
        self.acks.clear();
        self.radio = RadioState::None;
        self.authority_requested = false;
        self.driver_id = 0;
        self.train_running_number = 0;
        self.overriding = None;
        self.staff_responsible = StaffResponsible::default();
        self.has_transition = false;
        self.transition_ack_from = None;
        self.runaway = false;
        self.post_trip_back = false;
        self.contact_lost = false;
        self.emergency_stopped = false;
        self.brakes = Brakes::default();
        self.test = TestState::default();
        self.messages.clear();
        self.drop_authority();
        self.restrictions.clear();
        self.track_conditions.clear();
    }

    fn move_on(&mut self, inputs: &AtpInputs, dt: f64) {
        self.odometer += inputs.moved;
        if dt > 0.0 {
            // the speed of a step swings with the train on its couplers, and its change over a step all the more: smoothed twice
            // over the time, not over the steps, so that the compensation of the acceleration doesn't throw the limits about
            let share = dt / (ACCELERATION_LAG + dt);
            let measured = (inputs.velocity - self.speed) / 3.6 / dt;
            self.measured_acceleration = lerp(self.measured_acceleration, measured, share);
            self.acceleration = lerp(self.acceleration, self.measured_acceleration, share);
        }
        self.speed = inputs.velocity;
        if inputs.cab != self.cab {
            // driven from the other cab the train faces the other way: the movement it supervises starts anew
            let closed = self.cab.is_some();
            self.cab = inputs.cab;
            self.farthest = self.odometer;
            if closed {
                self.close_desk();
            }
        }
        self.track_conditions.update(&TrainPlace {
            front: self.odometer,
            length: self.train.length,
            speed: self.speed,
            clock: self.clock,
        });
        let rear = self.odometer - self.train.length;
        let known = self.restrictions.len() + self.crossings.len();
        self.restrictions
            .retain(|restriction| restriction.start + restriction.length >= rear);
        self.crossings
            .retain(|stored| stored.crossing.start + stored.crossing.length >= rear);
        if self.restrictions.len() + self.crossings.len() < known {
            self.supervisor_dirty = true;
        }
    }

    /// The desk of the cab closed: the mission ends and the system stands by (SUBSET-026 4.6.3, transition 29). What it was
    /// given lies along the odometer, which runs the other way from the other cab; the train data stays, as the EVC stores it.
    fn close_desk(&mut self) {
        if matches!(
            self.mode,
            EtcsMode::Isolation | EtcsMode::SystemFailure | EtcsMode::NonLeading
        ) {
            return;
        }
        self.enter_mode(EtcsMode::StandBy);
        if self.start != StartStep::NotStarted {
            self.start = StartStep::DriverId;
        }
        self.acks.clear();
        self.authority_requested = false;
        self.overriding = None;
        self.staff_responsible = StaffResponsible::default();
        self.has_transition = false;
        self.transition_ack_from = None;
        self.post_trip_back = false;
        self.restrictions.clear();
        self.track_conditions.clear();
        self.supervisor_dirty = true;
    }

    /// The protections against a movement the mode doesn't allow: backwards, or beyond the distance of the post trip (3.14).
    fn protect_movement(&mut self, inputs: &AtpInputs) {
        // the post trip: back over the distance allowed the service brake, for each further movement back (4.4.14.1.3)
        self.post_trip_back = self.mode == EtcsMode::PostTrip
            && inputs.moved < 0.0
            && self.odometer < self.post_trip_from - values::POST_TRIP_DISTANCE;
        // the standstill supervision of the stand by mode, of a train a person drives working the DMI (3.14.2)
        let standing_by = self.mode == EtcsMode::StandBy && inputs.person_driving;
        let guarded =
            self.cab.is_some() && (self.mode == EtcsMode::PostTrip || forward_only(self.mode) || standing_by);
        if !guarded || self.runaway {
            self.farthest = self.odometer;
            return;
        }
        // the movement against the way allowed, over D_NVROLL from the farthest place reached the allowed way: forward in the post
        // trip, back otherwise (3.14.3); standing by, either way from where the train stood
        let against = if standing_by {
            (self.odometer - self.farthest).abs()
        } else if self.mode == EtcsMode::PostTrip {
            self.farthest = self.farthest.min(self.odometer);
            self.odometer - self.farthest
        } else {
            self.farthest = self.farthest.max(self.odometer);
            self.farthest - self.odometer
        };
        if against <= values::ROLL_AWAY_DISTANCE {
            return;
        }
        self.runaway = true;
        self.say_important("runaway_movement");
    }

    fn transitions(&mut self, dt: f64) {
        self.connect_radio(dt);
        self.supervise_contact();
        self.ask_transition_acknowledgement();
        if self.has_transition && self.odometer >= self.transition.at {
            self.has_transition = false;
            self.change_level(self.transition.level);
        }
        self.mode_profile();
        self.supervise_acknowledgements();
        if let Some(active) = &mut self.overriding {
            active.timer += dt;
            if self.odometer - active.from > values::OVERRIDE_DISTANCE || active.timer > values::OVERRIDE_TIME
            {
                self.overriding = None;
                self.unsay("override_active");
            }
        }
        // in level 1 the train trips once its antenna is past the end, so it reads the group at the signal before (3.13.10.2.7); in
        // level 2 once its head is (3.13.10.2.6)
        let passing = if self.level == Some(EtcsLevel::Level1) {
            self.odometer - self.config.antenna
        } else {
            self.odometer
        };
        if let Some(authority) = self.authority
            && self.supervises_authority()
            && self.overriding.is_none()
            && passing > authority.end_of_authority + TRIP_TOLERANCE
        {
            self.trip("trip_end_of_authority");
        }
        self.pass_crossings();
        let past_crossing = |stored: &Crossing| {
            stored.passing_from.is_none() && self.odometer > stored.crossing.start + TRIP_TOLERANCE
        };
        if self.supervises_authority()
            && self.overriding.is_none()
            && self.crossings.iter().any(past_crossing)
        {
            self.trip("trip_end_of_authority");
        }
        // the distance of the staff responsible mode overpassed (4.4.11.1.3 b)
        if let Some(end) = self.staff_responsible_end()
            && self.overriding.is_none()
            && self.odometer > end + TRIP_TOLERANCE
        {
            self.trip("trip_staff_responsible_distance");
        }
        let standing = self.standing();
        if self.mode == EtcsMode::Trip && standing {
            self.ask(Acknowledgement::Trip);
        }
        // the emergency brake of a movement the mode doesn't allow is released at a standstill, acknowledged (3.14.1.5)
        if self.runaway && standing {
            self.ask(Acknowledgement::Runaway);
        }
    }

    /// The radio block centre connected once the time of connecting is over.
    fn connect_radio(&mut self, dt: f64) {
        if self.radio != RadioState::Connecting {
            return;
        }
        self.radio_timer += dt;
        if self.radio_timer >= RADIO_CONNECT_TIME {
            self.radio = RadioState::Connected;
            self.unsay("rbc_connecting");
            self.say_for_a_while("rbc_connected", false);
        }
    }

    /// The brakes for what is not acknowledged in time: a level transition, the mode of an area, a text of the track.
    fn supervise_acknowledgements(&mut self) {
        // a transition which needs it not acknowledged within the time after the border: the service brake until it is (5.10.4.2);
        // the same for the mode of an area of the mode profile reached (4.6.3)
        let late = |kind| {
            self.asked_since(kind)
                .is_some_and(|since| self.clock - since > values::ACKNOWLEDGE_TIME)
        };
        let transition_late = !self.has_transition && late(Acknowledgement::LevelTransition);
        let mode_late = late(Acknowledgement::OnSight)
            || late(Acknowledgement::Shunting)
            || late(Acknowledgement::LimitedSupervision);
        // a text of the track to be acknowledged, its end reached without it: the brake it asks for (3.14.1.7.5)
        let text_brake = self
            .messages
            .iter()
            .filter(|message| {
                message.shown.acknowledge && message.end_at.is_some_and(|end| self.odometer >= end)
            })
            .map(|message| message.confirm)
            .max();
        self.service_for_acknowledgement =
            transition_late || mode_late || text_brake == Some(TextConfirm::ServiceBrake);
        self.emergency_for_acknowledgement = text_brake == Some(TextConfirm::EmergencyBrake);
    }

    /// The safe radio connection: no message of the radio block centre for T_NVCONTACT, the service brake.
    fn supervise_contact(&mut self) {
        // the time runs while the train has a session of level 2 out of a radio hole (3.16.3.4.1)
        let supervised = self.radio_session()
            && self.level == Some(EtcsLevel::Level2)
            && running(self.mode)
            && self.mode != EtcsMode::PostTrip;
        if !supervised {
            self.last_radio = self.clock;
            return;
        }
        if self.contact_lost || self.clock - self.last_radio <= values::CONTACT_TIME {
            return;
        }
        self.contact_lost = true;
        self.say_important("communication_error");
    }

    /// The level crossings passed at their speed once the train stopped before them, or slowed down to it (5.16.2, 5.16.3).
    fn pass_crossings(&mut self) {
        let standing = self.standing();
        for stored in &mut self.crossings {
            let crossing = &stored.crossing;
            if stored.passing_from.is_some() || self.odometer > crossing.start {
                continue;
            }
            let passes = match crossing.stop_area {
                Some(area) => standing && self.odometer >= crossing.start - area,
                None => self.speed <= crossing.speed && self.supervision.permitted <= crossing.speed + 0.5,
            };
            if passes {
                stored.passing_from = Some(self.odometer);
                self.supervisor_dirty = true;
            }
        }
    }

    fn demand(&self) -> AtpDemand {
        let applies = self.test.phase.applies();
        AtpDemand {
            emergency_brake: self.brakes.emergency || applies,
            service_brake: self.brakes.service,
            traction_cut_off: self.brakes.traction_cut_off
                || applies
                || self.test.phase == TestPhase::Traction,
            // the vehicle lowers the pantographs by itself; a neutral section only tells the driver to open the main circuit
            // breaker
            lower_pantographs: self.config.train_interface
                && running(self.mode)
                && self.track_conditions.orders().lower_pantographs,
        }
    }

    fn standing(&self) -> bool {
        self.speed < STANDSTILL
    }

    /// The modes which supervise a movement authority.
    fn supervises_authority(&self) -> bool {
        matches!(
            self.mode,
            EtcsMode::FullSupervision | EtcsMode::OnSight | EtcsMode::LimitedSupervision
        )
    }

    /// \[m\] on the odometer, the end of the distance of the staff responsible mode; none without one.
    fn staff_responsible_end(&self) -> Option<f64> {
        self.staff_responsible
            .end
            .filter(|_| self.mode == EtcsMode::StaffResponsible)
    }

    fn change_level(&mut self, level: EtcsLevel) {
        self.level = Some(level);
        self.stored_level = level;
        self.unsay(&announcement_of(level));
        self.say_for_a_while(&format!("level_{}", level.name()), false);
        // the time to acknowledge runs from the border
        let clock = self.clock;
        for ack in &mut self.acks {
            if ack.kind == Acknowledgement::LevelTransition {
                ack.since = clock;
            }
        }
        match level {
            EtcsLevel::Level0 => {
                self.drop_authority();
                self.enter_mode(EtcsMode::Unfitted);
            }
            EtcsLevel::Ntc => {
                self.drop_authority();
                self.enter_mode(EtcsMode::NationalSystem);
            }
            EtcsLevel::Level1 | EtcsLevel::Level2 => {
                if level == EtcsLevel::Level2 && self.radio != RadioState::Connected {
                    self.say_important("rbc_failed");
                }
                if self.authority.is_some() {
                    self.enter_mode(EtcsMode::FullSupervision);
                } else {
                    self.enter_mode(EtcsMode::StaffResponsible);
                    self.say_important("no_authority_at_border");
                }
            }
        }
    }

    fn enter_mode(&mut self, mode: EtcsMode) {
        if mode == self.mode {
            return;
        }
        let left = std::mem::replace(&mut self.mode, mode);
        self.supervisor_dirty = true;
        self.farthest = self.odometer;
        if matches!(
            mode,
            EtcsMode::StaffResponsible | EtcsMode::StandBy | EtcsMode::Shunting | EtcsMode::PostTrip
        ) {
            self.drop_authority();
        }
        // the staff responsible mode starts with the national values (4.4.11.1.6.2)
        if mode == EtcsMode::StaffResponsible {
            self.staff_responsible = StaffResponsible::default();
        }
        if mode == EtcsMode::PostTrip {
            self.post_trip_from = self.odometer;
        }
        // the reason of the trip is told till the post trip is left (ERA_ERTMS_015560 table 68)
        if left == EtcsMode::PostTrip {
            self.messages
                .retain(|stored| !stored.shown.code.starts_with("trip_"));
            self.drop_ack(Acknowledgement::Trip);
        }
        // the modes the system status messages tell (table 68); the symbol of a mode tells the others
        match mode {
            EtcsMode::FullSupervision => self.say_for_a_while("entering_fs", true),
            EtcsMode::OnSight => self.say_for_a_while("entering_os", true),
            _ => {}
        }
    }

    fn trip(&mut self, code: &str) {
        self.enter_mode(EtcsMode::Trip);
        self.brakes.emergency = true;
        self.overriding = None;
        self.authority_requested = false;
        self.drop_authority();
        self.say_important(code);
    }

    fn drop_authority(&mut self) {
        self.authority = None;
        self.static_profile.clear();
        self.mode_areas.clear();
        self.crossings.clear();
        self.supervisor_dirty = true;
    }
}

/// The code of the message announcing the level.
fn announcement_of(level: EtcsLevel) -> String {
    format!("announce_level_{}", level.name())
}

/// The modes in which the ETCS runs the train on a line.
fn running(mode: EtcsMode) -> bool {
    matches!(
        mode,
        EtcsMode::StaffResponsible
            | EtcsMode::FullSupervision
            | EtcsMode::OnSight
            | EtcsMode::LimitedSupervision
            | EtcsMode::Unfitted
            | EtcsMode::NationalSystem
            | EtcsMode::PostTrip
    )
}

/// The modes the unauthorised direction movement protection keeps the train going forward in (SUBSET-026 3.14.3).
fn forward_only(mode: EtcsMode) -> bool {
    matches!(
        mode,
        EtcsMode::StaffResponsible
            | EtcsMode::FullSupervision
            | EtcsMode::OnSight
            | EtcsMode::LimitedSupervision
    )
}
