// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/indication.h, signalling/signallingsystem.cpp, signalling/shunting.h
//! What a signal tells a train, in words which belong to no country. The examples in brackets are those of the Polish
//! instruction Ie-1.

use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

/// A speed which a signal or a restriction gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeedLimit {
    /// The highest the train is allowed on the line.
    #[default]
    Line,
    /// So many km/h.
    Kmh(i32),
}

impl SpeedLimit {
    /// The lower of the two. The speed of the line is above any number.
    pub fn lower(self, other: Self) -> Self {
        match (self, other) {
            (Self::Line, speed) | (speed, Self::Line) => speed,
            (Self::Kmh(a), Self::Kmh(b)) => Self::Kmh(a.min(b)),
        }
    }
}

/// What a signal lets a train do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Authority {
    /// It doesn't speak to trains: a shunting disc.
    None,
    /// Stop before it.
    #[default]
    Stop,
    /// Go on.
    Proceed,
    /// Go on at a speed at which the train can stop before an obstacle: the substitute signal.
    OnSight,
    /// Stop, then go on on sight: a signal of the automatic block at stop.
    StopThenOnSight,
}

/// How far the speed a signal gives holds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Scope {
    /// Until the next signal gives another.
    #[default]
    UntilNextSignal,
    /// Until the end of the train has left the switches the signal protects.
    UntilSwitchesCleared,
    /// Over the whole route the signal opens.
    WholeRoute,
    /// Until the head passes a signal at proceed.
    UntilSignalPassedAtProceed,
}

/// What the train is to expect at the next signal.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Expectation {
    /// The signal doesn't say.
    #[default]
    Unknown,
    /// It is at stop.
    Stop,
    /// It isn't at stop, and its speed isn't told.
    Proceed,
    /// It gives so many km/h.
    Speed(i32),
    /// It gives the speed of the line.
    LineSpeed,
    /// The same, and so many blocks ahead are free.
    BlocksFree(u8),
}

impl Expectation {
    /// What the signal before tells of one which shows this.
    pub fn of(next: &Indication) -> Self {
        match next.train {
            Authority::Stop | Authority::StopThenOnSight | Authority::OnSight => Self::Stop,
            Authority::Proceed => match next.announced.or(next.speed) {
                None => Self::Unknown,
                Some(SpeedLimit::Line) => Self::LineSpeed,
                Some(SpeedLimit::Kmh(speed)) => Self::Speed(speed),
            },
            Authority::None => Self::Unknown,
        }
    }
}

/// What a signal lets a shunting movement do. A signal may stop the trains and let the shunting go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shunting {
    /// It doesn't speak to shunting.
    #[default]
    NotApplicable,
    /// Stop.
    Forbidden,
    /// Go on.
    Permitted,
}

/// What a disc at a hump bids the movement which pushes wagons up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hump {
    /// No pushing beyond the disc (Rt1).
    PushForbidden,
    /// (Rt2).
    PushSlowly,
    /// (Rt3).
    PushModerately,
    /// Draw the wagons back off the hump (Rt4).
    PullBack,
    /// Close the next train up to the hump while another is pushed over it (Rt5).
    CloseUp,
}

/// All a signal tells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Indication {
    /// What a train may do.
    pub train: Authority,
    /// The speed from the signal on. Nothing where the signal doesn't change the speed in force: a warning disc.
    pub speed: Option<SpeedLimit>,
    /// The speed which the signals before announce, where an indicator raised the speed of the aspect without being
    /// announced itself (W21).
    pub announced: Option<SpeedLimit>,
    /// How far the speed holds.
    pub scope: Scope,
    /// What to expect at the next signal.
    pub ahead: Expectation,
    /// What a shunting movement may do.
    pub shunting: Shunting,
    /// The route leads onto the track of the other direction (W24).
    pub left_track: bool,
    /// A heavy freight train may pass the signal at stop without stopping (W22).
    pub freight_may_pass_at_stop: bool,
    /// The block from the signal on is shorter than the braking distance (W20).
    pub short_block: bool,
    /// The block after the next signal is shorter than the braking distance (W19).
    pub short_block_after_next: bool,
    /// The speed over the level crossing ahead until the head has passed it, km/h (Osp1).
    pub crossing_speed: Option<i32>,
    /// What a disc at a hump bids.
    pub hump: Option<Hump>,
    /// The highest speed of a shunting movement, km/h, where the signal gives it.
    pub shunting_speed: Option<i32>,
}

/// What the one who sets the signal asks of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntentKind {
    /// Stop everything.
    #[default]
    Stop,
    /// Let a train go.
    Proceed,
    /// The substitute signal (Sz).
    Substitute,
    /// Let a shunting movement go.
    Shunting,
}

/// What is asked of a signal. The system makes an aspect of it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    /// What it is to do.
    pub kind: IntentKind,
    /// Of proceed: the speed of the route set.
    pub speed: SpeedLimit,
    /// Of proceed: the route leads onto the track of the other direction.
    pub left_track: bool,
    /// Of stop: the signal may not be passed, not even on sight (S1a before a tunnel).
    pub absolute: bool,
    /// Of shunting at a hump: what the disc is to bid.
    pub hump: Option<Hump>,
}

impl Intent {
    /// To let a train go at the speed.
    pub fn proceed(speed: SpeedLimit) -> Self {
        Self {
            kind: IntentKind::Proceed,
            speed,
            ..Self::default()
        }
    }

    /// What was asked of a signal which shows this, but for what follows from the next signal.
    pub fn behind(shown: &Indication) -> Self {
        let mut intent = Self {
            left_track: shown.left_track,
            hump: shown.hump,
            ..Self::default()
        };
        if shown.shunting == Shunting::Permitted {
            intent.kind = IntentKind::Shunting;
        } else if shown.train == Authority::OnSight {
            intent.kind = IntentKind::Substitute;
        } else if shown.train == Authority::Proceed && shown.crossing_speed.is_none() {
            // the disc of a level crossing whose warning doesn't work lets trains go as well, slowly
            intent.kind = IntentKind::Proceed;
            intent.speed = shown.speed.unwrap_or_default();
        } else {
            intent.absolute = shown.train == Authority::Stop;
        }
        intent
    }
}

/// What a signal is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SignalKind {
    /// Of an entry, an exit, a route or a block worked by hand.
    #[default]
    Main,
    /// Of the automatic block.
    Block,
    /// The warning disc of a signal.
    Distant,
    /// The repeater of a signal.
    Repeater,
    /// A shunting disc.
    Shunting,
    /// The warning disc of a level crossing (Osp).
    Crossing,
    /// A disc which closes a track to everything (Z).
    Blocking,
    /// The disc at a hump (Rt).
    Hump,
}

impl SignalKind {
    /// Whether it tells of itself, and not of a signal or a level crossing farther on.
    pub fn stands_for_itself(self) -> bool {
        !matches!(self, Self::Distant | Self::Repeater | Self::Crossing)
    }

    /// Whether trains go by it from one to the next.
    pub fn is_for_trains(self) -> bool {
        matches!(self, Self::Main | Self::Block)
    }
}

/// What a signal can show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    /// What the signal is.
    pub kind: SignalKind,
    /// The lamps from the top, a letter for each in the colours of the system (z green, c red, p orange, b white, n blue, x
    /// a place without a lamp).
    pub lamps: String,
    /// The light stripes under the lamps in the same letters (z, p).
    pub stripes: String,
    /// The arms of a semaphore, 1 or 2. Of a shaped warning disc: 1 for two positions, 2 for three. Of another shaped disc:
    /// 1. 0 with lights, and for a disc which can't move.
    pub arms: u8,
    /// An entry or a route signal.
    pub entry: bool,
    /// An exit signal.
    pub exit: bool,
    /// An exit signal onto a line with the automatic block.
    pub exit_to_automatic_block: bool,
    /// The last signal of the automatic block before an entry signal (W18).
    pub last_automatic: bool,
    /// A signal of the automatic block with four aspects.
    pub four_aspect_block: bool,
    /// A main signal which gives the shunting signals too.
    pub shunting: bool,
    /// (W22).
    pub freight_may_pass_at_stop: bool,
    /// The speeds its speed indicator can show, km/h (W21).
    pub speed_indicators: Vec<i32>,
    /// A speed indicator which is a plate, km/h: it raises every aspect of a lower speed.
    pub speed_plate: Option<i32>,
    /// It has the indicator of the track of the other direction (W24).
    pub left_track_indicator: bool,
    /// It is interlocked with the next signal, so it tells what that one shows. If not, the warning disc of the next one
    /// tells it.
    pub dependent_on_next: bool,
    /// Out of use: it is dark and doesn't apply (W31).
    pub cancelled: bool,
    /// (W20).
    pub short_block: bool,
    /// (W19).
    pub short_block_after_next: bool,
}

impl Default for Head {
    fn default() -> Self {
        Self {
            kind: SignalKind::Main,
            lamps: String::new(),
            stripes: String::new(),
            arms: 0,
            entry: false,
            exit: false,
            exit_to_automatic_block: false,
            last_automatic: false,
            four_aspect_block: false,
            shunting: false,
            freight_may_pass_at_stop: false,
            speed_indicators: Vec::new(),
            speed_plate: None,
            left_track_indicator: false,
            dependent_on_next: true,
            cancelled: false,
            short_block: false,
            short_block_after_next: false,
        }
    }
}

impl Head {
    /// Of the kind with the lamps.
    pub fn new(kind: SignalKind, lamps: &str) -> Self {
        Self {
            kind,
            lamps: lamps.to_owned(),
            ..Self::default()
        }
    }
}

/// An aspect: its name in the system, and the indicators shown with it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Aspect {
    /// The name (S10a). Empty: the signal is dark.
    pub name: Name,
    /// The speed indicator lit with it, km/h (W21).
    pub speed_indicator: Option<i32>,
    /// The speed announced for the next signal, km/h (W21a).
    pub speed_indicator_ahead: Option<i32>,
    /// The indicator of the track of the other direction is lit (W24).
    pub left_track: bool,
}

impl Aspect {
    /// The aspect of the name without any indicator.
    pub fn named(name: &str) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

/// The state of a lamp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum LampState {
    #[default]
    Off,
    On,
    Blinking,
}

/// The lamps of a head which shows an aspect.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lamps {
    /// One for each lamp of the head; the places without one are left out.
    pub lamps: Vec<LampState>,
    /// One for each stripe.
    pub stripes: Vec<LampState>,
}

/// What the leader of the shunting orders by hand, by a whistle or by radio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShuntOrder {
    /// Move towards the one who gives the order (Rm1).
    TowardsGiver,
    /// Move away from him (Rm2).
    AwayFromGiver,
    /// (Rm3).
    SlowDown,
    /// (Rm4).
    Stop,
    /// Fling the uncoupled wagons off: stop, so that they roll on (Rm5).
    Release,
    /// Press on the vehicles to couple or uncouple them (Rm6).
    PressUp,
}

/// What a restriction of the speed is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionKind {
    /// The speed of the line from a place on (W27a).
    LineSpeed,
    /// A permanent one (W8 and W9).
    #[default]
    Permanent,
    /// A temporary one (D6 and W14, a written order).
    Temporary,
    /// A level crossing whose warning doesn't work (Osp1).
    Crossing,
}

/// A restriction of the speed along the route of a train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeedRestriction {
    /// Km/h.
    pub speed: i32,
    /// Where it begins, metres along the route.
    pub from: f64,
    /// Where it ends.
    pub to: f64,
    /// Where it is announced.
    pub announced_at: Option<f64>,
    /// What it is.
    pub kind: RestrictionKind,
    /// It ends when the head of the train is past it, and not its end (the letter C on W9 and W14).
    pub ends_by_head: bool,
}

impl SpeedRestriction {
    /// Whether it is in force for a train of the length whose head is at the place, metres.
    pub fn holds(&self, head: f64, length: f64) -> bool {
        let end = if self.ends_by_head { head } else { head - length };
        head >= self.from && end < self.to
    }
}

/// The speed in force for a train of the length whose head is at the place, metres: the lowest of the track, the
/// restrictions which hold there, the signal passed last and the timetable.
pub fn speed_in_force(
    track: SpeedLimit,
    restrictions: &[SpeedRestriction],
    head: f64,
    length: f64,
    signal: SpeedLimit,
    timetable: SpeedLimit,
) -> SpeedLimit {
    let holding = restrictions
        .iter()
        .filter(|restriction| restriction.holds(head, length));
    holding.fold(track.lower(signal).lower(timetable), |speed, restriction| {
        speed.lower(SpeedLimit::Kmh(restriction.speed))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: SpeedLimit = SpeedLimit::Line;
    fn kmh(speed: i32) -> SpeedLimit {
        SpeedLimit::Kmh(speed)
    }
    fn restriction(speed: i32, from: f64, to: f64) -> SpeedRestriction {
        SpeedRestriction {
            speed,
            from,
            to,
            ..SpeedRestriction::default()
        }
    }

    #[test]
    fn the_speed_of_the_line_is_above_any_number() {
        assert_eq!(LINE.lower(kmh(40)), kmh(40));
        assert_eq!(kmh(60).lower(LINE), kmh(60));
        assert_eq!(kmh(60).lower(kmh(40)), kmh(40));
        assert_eq!(LINE.lower(LINE), LINE);
    }

    #[test]
    fn a_restriction_holds_until_the_end_of_the_train_leaves_it() {
        let tail = restriction(60, 100.0, 200.0);
        // at 240 m the end of the train is at 190 m
        assert_eq!(
            [99.0, 100.0, 240.0, 250.0].map(|head| tail.holds(head, 50.0)),
            [false, true, true, false]
        );
        let head = SpeedRestriction {
            ends_by_head: true,
            ..tail
        };
        assert_eq!([199.0, 200.0].map(|at| head.holds(at, 50.0)), [true, false]);
    }

    #[test]
    fn the_lowest_speed_is_in_force() {
        let restrictions = [restriction(60, 100.0, 200.0), restriction(80, 150.0, 400.0)];
        let at = |head, timetable| speed_in_force(kmh(120), &restrictions, head, 100.0, kmh(100), timetable);
        assert_eq!(at(50.0, LINE), kmh(100));
        assert_eq!(at(160.0, LINE), kmh(60));
        assert_eq!(at(350.0, LINE), kmh(80));
        assert_eq!(at(600.0, kmh(90)), kmh(90));
        assert_eq!(speed_in_force(LINE, &[], 0.0, 100.0, LINE, LINE), LINE);
    }

    #[test]
    fn a_lower_sign_counts_from_the_head_and_a_higher_one_from_the_end_of_the_train() {
        let at = |signs: &[SpeedRestriction], head| speed_in_force(LINE, signs, head, 200.0, LINE, LINE);
        // 120, 60 and 100 along the line, each until the next one
        let line = [
            restriction(120, 0.0, 1000.0),
            restriction(60, 1000.0, 1100.0),
            restriction(100, 1100.0, 5000.0),
        ];
        assert_eq!(
            [999.0, 1000.0, 1299.0, 1300.0].map(|head| at(&line, head)),
            [120, 60, 60, 100].map(kmh)
        );
        let section = [restriction(40, 500.0, 800.0)];
        assert_eq!(
            [499.0, 999.0, 1000.0].map(|head| at(&section, head)),
            [LINE, kmh(40), LINE]
        );
    }
}
