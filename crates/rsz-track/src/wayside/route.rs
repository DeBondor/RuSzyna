// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/etcsroute.h, vehicle/etcsroute.cpp
//! The movement authority of the ETCS, as the track side makes it of what lies along the route set ahead of a train.

use rsz_core::glam::DVec3;
use rsz_protection::etcs::{
    AreaMode, EtcsMessage, GradientStep, LevelCrossing, ModeArea, MovementAuthority, SpeedStep,
    curves::values,
};

/// A signal so near a balise group is the one it belongs to, metres.
pub const SIGNAL_NEAR: f64 = 100.0;
/// How far along the route, past an end of the track of its event, the place of a signal is looked for, metres.
pub const SIGNAL_SEARCH: f64 = 150.0;
/// No limit: a speed no train reaches, km/h.
const UNLIMITED: f64 = 500.0;

/// What is asked of the track side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ask {
    /// How far the head of the train is ahead of the place asked from, metres. The distances of a message are from the head.
    pub ahead: f64,
    /// The route is looked at so far, metres.
    pub reach: f64,
    /// The authority goes past so many signals showing proceed at most.
    pub signals: usize,
    /// Near the end of the authority, km/h.
    pub release_speed: f64,
    /// From the end of the authority to the danger point, metres.
    pub overlap: f64,
    /// The radio block centre asks: the authority goes on past a signal at stop which lets a train on after it stopped, on sight
    /// to the next signal; on a line with the stop markers of level 2 it ends at the last one before a track with a vehicle on
    /// it (Ie-1 W ETCS 10, 11).
    pub radio: bool,
    /// A balise group at a signal asks: its own signal, the first one within [`SIGNAL_NEAR`], at stop gives the authority ending
    /// at it, behind the head of the train too, and "stop if in staff responsible"; one which lets a train on after it stopped
    /// gives the authority to the next signal, on sight (Ir-1a 7.3, 7.7).
    pub group: bool,
}

impl Default for Ask {
    fn default() -> Self {
        Self {
            ahead: 0.0,
            reach: 4000.0,
            signals: 3,
            release_speed: values::RELEASE_SPEED,
            overlap: 50.0,
            radio: false,
            group: false,
        }
    }
}

/// What something along the route tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RouteSign {
    /// A signal.
    Signal {
        /// The speed it shows, km/h: 0 at stop, below 0 for none.
        speed: f64,
        /// At stop: the speed a train may go on at after it stopped, km/h. 0: it may not, below 0: any.
        after: f64,
        /// It lets a shunting movement on (Ms2), and no train.
        shunting: bool,
    },
    /// A speed from there on, km/h; none if not above 0.
    Speed(f64),
    /// A stop marker of the ETCS: the end of a block of level 2.
    Marker,
    /// A track with a vehicle on it begins.
    Occupied,
    /// A shunting disc at stop (Ms1), which binds the shunting movements only.
    ShuntingStop,
    /// A crossing warning disc (Osp).
    CrossingDisc {
        /// Over the crossing, km/h. Below 0: no limit, the crossing is protected. 0: to stop before it.
        speed: f64,
        /// From the disc to the crossing, metres.
        beyond: f64,
    },
}

/// Something the route goes past.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RouteEvent {
    /// From the place asked from, metres.
    pub at: f64,
    /// What it tells.
    pub sign: RouteSign,
}

impl RouteEvent {
    /// What the command of a sign or of a memory cell at a place makes of it. None: it isn't for the route.
    ///
    /// `ShuntVelocity` lets a shunting movement on, of a signal or a shunting disc. A train doesn't go past it, so it is a signal
    /// at stop for the authority. `ShuntVelocity 0` is a shunting disc at stop, which binds no train.
    pub fn of(command: &str, values: [f64; 2], at: f64) -> Option<Self> {
        let [first, second] = values;
        let sign = match command {
            "SetVelocity" => RouteSign::Signal {
                speed: first,
                after: second,
                shunting: false,
            },
            "SectionVelocity" | "RoadVelocity" => RouteSign::Speed(first),
            "ShuntVelocity" if first == 0.0 => RouteSign::ShuntingStop,
            "ShuntVelocity" => RouteSign::Signal {
                speed: 0.0,
                after: 0.0,
                shunting: true,
            },
            "PointVelocity" => RouteSign::CrossingDisc {
                speed: first,
                beyond: second,
            },
            "SetProximityVelocity" => RouteSign::CrossingDisc {
                speed: second,
                beyond: first,
            },
            _ => return None,
        };
        Some(Self { at, sign })
    }

    fn is_signal(&self) -> bool {
        matches!(self.sign, RouteSign::Signal { .. })
    }

    /// A signal at stop: the authority ends at it.
    pub fn at_stop(&self) -> bool {
        matches!(self.sign, RouteSign::Signal { speed: 0.0, .. })
    }

    /// A signal at stop which lets a train on after it stopped: an automatic block signal, a substitute signal.
    pub fn lets_on(&self) -> bool {
        matches!(self.sign, RouteSign::Signal { speed: 0.0, after, .. } if after != 0.0)
    }
}

/// What a walk along the route set ahead has found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteFacts {
    /// The speeds of the tracks; 0 for none.
    pub track_speeds: Vec<SpeedStep>,
    /// Where the route goes onto a switch along its branch, metres, in their order.
    pub diverging_switches: Vec<f64>,
    /// What stands along it, in the order of the places.
    pub events: Vec<RouteEvent>,
    /// The gradients.
    pub gradients: Vec<GradientStep>,
    /// How far was gone, metres: to the end of the tracks, or as far as was asked.
    pub length: f64,
}

/// The speed of a layer in force at a place.
fn speed_at(layer: &[SpeedStep], at: f64) -> f64 {
    (layer.iter().take_while(|step| step.start <= at).last())
        .map(|step| step.speed)
        .filter(|speed| *speed > 0.0)
        .unwrap_or(UNLIMITED)
}

/// The authority along the events of the route.
struct Walk<'a> {
    ask: &'a Ask,
    /// The number of the signal of the group among the events.
    own: Option<usize>,
    /// The line has the stop markers of level 2.
    marked: bool,
    end: f64,
    /// It ends at a signal at stop or at a marker before an occupied block: there is a danger point past it.
    at_danger: bool,
    signal_speeds: Vec<SpeedStep>,
    event_speeds: Vec<SpeedStep>,
    /// The areas of on sight, with their ends once they are known, and their speeds.
    on_sight: Vec<(f64, Option<f64>, f64)>,
    last_marker: Option<f64>,
    signals: usize,
}

impl Walk<'_> {
    /// False once the authority ends at the event.
    fn take(&mut self, index: usize, event: &RouteEvent) -> bool {
        match event.sign {
            RouteSign::Speed(speed) => self.event_speeds.push(SpeedStep {
                start: event.at,
                speed,
            }),
            RouteSign::Marker => self.last_marker = Some(event.at),
            RouteSign::Occupied if self.marked => {
                self.end = self.last_marker.unwrap_or(event.at);
                self.at_danger = true;
                return false;
            }
            RouteSign::Occupied | RouteSign::ShuntingStop | RouteSign::CrossingDisc { .. } => {}
            RouteSign::Signal { speed, after, .. } => {
                self.signals += 1;
                return self.take_signal(event, speed, after, self.own == Some(index));
            }
        }
        true
    }

    fn take_signal(&mut self, event: &RouteEvent, speed: f64, after: f64, own: bool) -> bool {
        // an area of on sight goes to the next signal
        if let Some((_, end @ None, _)) = self.on_sight.last_mut() {
            *end = Some(event.at);
        }
        let passable = event.lets_on() && (self.ask.radio || own);
        if (event.at_stop() && !passable) || self.signals > self.ask.signals {
            self.end = event.at;
            self.at_danger = event.at_stop();
            return false;
        }
        if passable {
            let speed = if after > 0.0 {
                after.min(values::ON_SIGHT_SPEED)
            } else {
                values::ON_SIGHT_SPEED
            };
            self.on_sight
                .push((if own { 0.0 } else { event.at }, None, speed));
        } else {
            self.signal_speeds.push(SpeedStep {
                start: event.at,
                speed: speed.max(0.0),
            });
        }
        true
    }
}

impl RouteFacts {
    /// Whether the route takes a switch along its branch between two places, and all it takes so give the tracks this speed or less.
    /// One which leaves the speed of its path open has the signal limit it.
    fn switches_give(&self, from: f64, to: f64, speed: f64) -> bool {
        let mut taken = self
            .diverging_switches
            .iter()
            .filter(|at| (from..to).contains(*at))
            .peekable();
        taken.peek().is_some() && taken.all(|at| speed_at(&self.track_speeds, *at) <= speed)
    }

    /// A signal shows a speed for the switches set behind it. Where all of them give it themselves, it holds from the switch on, as
    /// the static speed profile has it, and the signal limits nothing.
    fn yield_to_tracks(&self, signals: &mut [SpeedStep], end: f64) {
        for index in 0..signals.len() {
            let to = signals.get(index + 1).map_or(end, |next| next.start);
            let signal = &mut signals[index];
            if signal.speed > 0.0 && self.switches_give(signal.start, to, signal.speed) {
                signal.speed = 0.0;
            }
        }
    }

    /// The message made of them: the authority to the first signal at stop, to the end of the tracks or of what was looked at,
    /// and the speeds and the gradients up to there.
    pub fn message(&self, ask: &Ask) -> EtcsMessage {
        let from_head = |at: f64| (at - ask.ahead).max(0.0);
        let own = (self.events.iter().position(RouteEvent::is_signal))
            .filter(|index| ask.group && self.events[*index].at < SIGNAL_NEAR);
        let own_at_stop = ask.group && self.own_signal_at_stop().is_some();
        let mut walk = Walk {
            ask,
            own,
            marked: ask.radio && self.events.iter().any(|event| event.sign == RouteSign::Marker),
            end: self.length,
            at_danger: false,
            signal_speeds: Vec::new(),
            event_speeds: Vec::new(),
            on_sight: Vec::new(),
            last_marker: None,
            signals: 0,
        };
        // up to the one the authority ends at
        let _ = self
            .events
            .iter()
            .enumerate()
            .all(|(index, event)| walk.take(index, event));
        let end = walk.end;
        self.yield_to_tracks(&mut walk.signal_speeds, end);
        let layers = [&self.track_speeds, &walk.event_speeds, &walk.signal_speeds];
        let steps = layers.iter().flat_map(|layer| layer.iter());
        let mut places: Vec<f64> = steps
            .map(|step| step.start)
            .filter(|start| *start < end)
            .collect();
        places.push(0.0);
        places.sort_by(f64::total_cmp);
        let mut speed_profile: Vec<SpeedStep> = Vec::new();
        for place in places {
            let speed = layers
                .iter()
                .map(|layer| speed_at(layer, place))
                .fold(UNLIMITED, f64::min);
            if speed_profile.last().is_none_or(|last| last.speed != speed) {
                speed_profile.push(SpeedStep {
                    start: from_head(place),
                    speed,
                });
            }
        }
        EtcsMessage {
            stop_if_in_staff_responsible: own_at_stop,
            authority: Some(MovementAuthority {
                // at its own signal at stop it ends there, behind the head too: it takes back one an infill group gave past the
                // signal, and the train trips once its antenna is past the signal (3.13.10.2.7)
                end_of_authority: if own_at_stop {
                    end - ask.ahead
                } else {
                    from_head(end)
                },
                target_speed: 0.0,
                release_speed: ask.release_speed,
                danger_point: if walk.at_danger { ask.overlap } else { 0.0 },
            }),
            speed_profile,
            gradients: (self.gradients.iter())
                .map(|step| GradientStep {
                    start: from_head(step.start),
                    gradient: step.gradient,
                })
                .collect(),
            mode_areas: (walk.on_sight.iter())
                .map(|(from, to, speed)| {
                    let start = from_head(*from);
                    ModeArea {
                        mode: AreaMode::OnSight,
                        start,
                        length: (from_head(to.unwrap_or(end)) - start).max(0.0),
                        speed: *speed,
                    }
                })
                .collect(),
            ..EtcsMessage::default()
        }
    }

    /// How far the signal of a balise group is, metres, the first one within [`SIGNAL_NEAR`], while it shows stop and doesn't let a
    /// train on after it stopped.
    pub fn own_signal_at_stop(&self) -> Option<f64> {
        let own = self.events.iter().find(|event| event.is_signal())?;
        (own.at < SIGNAL_NEAR && own.at_stop() && !own.lets_on()).then_some(own.at)
    }

    /// Whether the signal of a balise group, the first signal or shunting disc near it, stops a shunting movement. None: there is no
    /// such.
    pub fn own_shunting_stop(&self) -> Option<bool> {
        let is_own = |event: &&RouteEvent| event.is_signal() || event.sign == RouteSign::ShuntingStop;
        let own = self
            .events
            .iter()
            .find(is_own)
            .filter(|own| own.at < SIGNAL_NEAR)?;
        Some(match own.sign {
            RouteSign::Signal { shunting, .. } => own.at_stop() && !shunting,
            _ => true,
        })
    }

    /// The level crossing of the crossing warning disc of a balise group, the first one near it, as its encoder reads the disc
    /// (Ir-1b § 2 ust. 6, 8): not protected at the speed of Osp1 or of the dark disc, protected at Osp2.
    pub fn own_crossing_disc(&self, id: i32) -> Option<LevelCrossing> {
        /// The road over the track, metres: the memory cell doesn't tell it.
        const LENGTH: f64 = 10.0;
        /// Before the crossing, metres.
        const STOP_AREA: f64 = 50.0;
        let (at, speed, beyond) = self.events.iter().find_map(|event| match event.sign {
            RouteSign::CrossingDisc { speed, beyond } => Some((event.at, speed, beyond)),
            _ => None,
        })?;
        if at >= SIGNAL_NEAR {
            return None;
        }
        let protected = speed < 0.0;
        let stops = speed == 0.0;
        Some(LevelCrossing {
            id,
            start: at + beyond.max(0.0),
            length: LENGTH,
            protected,
            // to stop before it, then over it at the release speed (Q_STOPLX)
            speed: if stops {
                values::RELEASE_SPEED
            } else {
                speed.max(0.0)
            },
            stop_area: stops.then_some(STOP_AREA),
        })
    }
}

/// Which of the points of a route is the place nearest to a point: from the one numbered `origin` on, the way the distance to the
/// point shrinks, for as long as it shrinks. A route which comes near the point again farther on doesn't take it.
pub fn nearest_sample(samples: &[DVec3], origin: usize, point: DVec3) -> usize {
    let far = |index: usize| samples[index].distance(point);
    let descend = |ahead: bool| {
        let mut at = origin;
        loop {
            let next = if ahead { at + 1 } else { at.wrapping_sub(1) };
            // false too for a point which isn't a number
            let nearer = next < samples.len() && far(next) < far(at);
            if !nearer {
                return at;
            }
            at = next;
        }
    };
    if origin >= samples.len() {
        return origin;
    }
    let (ahead, behind) = (descend(true), descend(false));
    if far(ahead) <= far(behind) { ahead } else { behind }
}

#[cfg(test)]
#[path = "route_tests.rs"]
mod tests;
