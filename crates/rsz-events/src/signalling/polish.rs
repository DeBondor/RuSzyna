// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/systems/plie1.h, signalling/systems/plie1.cpp
//! The signals of the Polish railways after the instruction Ie-1 in force from 17 January 2026. The paragraphs named here
//! are those of the instruction.

use super::indication::{
    Aspect, Authority, Expectation, Head, Hump, Indication, Intent, IntentKind, LampState, Lamps, Scope,
    ShuntOrder, Shunting, SignalKind, SpeedLimit,
};
use super::polish_table::{AspectSpec, Column, Family, SpeedClass, lamps_of};
use super::system::{Day, SignallingSystem};

/// The Polish signals: the lights S1 to S13a and Sz, the semaphores Sr1 to Sr3, the repeaters Sp, the warning discs Os, Od,
/// Ot, On and Osp, the shunting discs Ms and M, the hump discs Rt, the blocking discs Z, with the indicators W18 to W24 and
/// W31 where they change what a signal means, and the hand signals of the shunting.
#[derive(Clone, Copy, Debug, Default)]
pub struct PolishSignals;

/// The hand signals of the shunting (§ 12).
const HAND_SIGNALS: [(&str, ShuntOrder); 6] = [
    ("Rm1", ShuntOrder::TowardsGiver),
    ("Rm2", ShuntOrder::AwayFromGiver),
    ("Rm3", ShuntOrder::SlowDown),
    ("Rm4", ShuntOrder::Stop),
    ("Rm5", ShuntOrder::Release),
    ("Rm6", ShuntOrder::PressUp),
];

impl SignallingSystem for PolishSignals {
    fn id(&self) -> &str {
        "pl.ie1"
    }

    fn valid_from(&self) -> Day {
        Day(2026, 1, 17)
    }

    fn can_show(&self, name: &str, head: &Head) -> bool {
        AspectSpec::named(name).is_some_and(|spec| spec.fits(head))
    }

    fn interpret(&self, shown: &Aspect, head: &Head) -> Indication {
        // an aspect the head can't show is a doubtful one
        let spec = match AspectSpec::named(&shown.name) {
            Some(spec) if !head.cancelled && spec.fits(head) => spec,
            _ => return self.dark(head),
        };
        match spec.family {
            Family::Main | Family::Arm => proceed_indication(spec, shown, head),
            Family::Substitute => Indication {
                train: Authority::OnSight,
                speed: Some(SpeedLimit::Kmh(40)),
                scope: substitute_scope(head),
                shunting: Shunting::Forbidden,
                left_track: shown.left_track,
                ..Indication::default()
            },
            Family::Crossing => Indication {
                train: Authority::Proceed,
                crossing_speed: (spec.column == Column::Stop).then_some(20),
                ..Indication::default()
            },
            Family::Hump => hump_indication(spec.name, head),
            Family::Blocking if spec.column == Column::Stop => stop_indication(head),
            // Z2 speaks to the shunting: a train goes by the signal it is shown with (§ 10)
            Family::Blocking => Indication {
                train: Authority::None,
                shunting: Shunting::Permitted,
                ..Indication::default()
            },
            // § 18: on only with the signal off, when the dispatcher lets the train in
            Family::AbsoluteStop => Indication {
                shunting: Shunting::Forbidden,
                ..Indication::default()
            },
            Family::ShuntingPermitted => Indication {
                train: if head.kind == SignalKind::Shunting {
                    Authority::None
                } else {
                    Authority::Stop
                },
                shunting: Shunting::Permitted,
                ..Indication::default()
            },
            Family::Distant | Family::Repeater => Indication {
                train: Authority::Proceed,
                ahead: ahead_of(spec, shown, head),
                ..Indication::default()
            },
            Family::Stop | Family::ShuntingForbidden => stop_indication(head),
        }
    }

    fn compose(&self, asked: &Intent, next: Option<&Indication>, head: &Head) -> Option<Aspect> {
        match head.kind {
            SignalKind::Distant | SignalKind::Repeater => {
                return Some(self.repeat(&next.copied().unwrap_or_default(), head));
            }
            // § 7: Osp2 when the route goes over a crossing whose warning works
            SignalKind::Crossing => {
                let clear = || named("Osp2", head).filter(|_| asked.kind == IntentKind::Proceed);
                return Some(clear().unwrap_or_else(|| stop_aspect(head)));
            }
            _ => {}
        }
        match asked.kind {
            // W24 is lit with Sz too (§ 17)
            IntentKind::Substitute => named("Sz", head).map(|aspect| Aspect {
                left_track: asked.left_track && head.left_track_indicator,
                ..aspect
            }),
            IntentKind::Shunting => shunting_aspect(asked, head),
            IntentKind::Proceed if head.kind == SignalKind::Shunting => None,
            IntentKind::Proceed => Some(proceed_aspect(asked, next, head)),
            IntentKind::Stop => {
                let absolute = asked.absolute.then(|| named("S1a", head)).flatten();
                Some(absolute.unwrap_or_else(|| stop_aspect(head)))
            }
        }
    }

    fn repeat(&self, repeated: &Indication, head: &Head) -> Aspect {
        let (family, stop) = if head.kind == SignalKind::Repeater {
            (Family::Repeater, "Sp1")
        } else {
            (Family::Distant, "Os1")
        };
        let column = column_told(Expectation::of(repeated));
        let spec = AspectSpec::best(family, SpeedClass::Line, column, head);
        Aspect::named(spec.map_or(stop, |spec| spec.name))
    }

    fn dark(&self, head: &Head) -> Indication {
        // a cancelled signal doesn't apply (W31)
        if head.cancelled {
            return Indication {
                train: Authority::None,
                ..Indication::default()
            };
        }
        // the last signal of the automatic block: W18 bids a speed at which the train can stop before an obstacle or the
        // entry signal, without stopping at this one (§ 17)
        if head.kind == SignalKind::Block && head.last_automatic {
            return Indication {
                train: Authority::OnSight,
                ahead: Expectation::Stop,
                shunting: Shunting::Forbidden,
                ..Indication::default()
            };
        }
        stop_indication(head)
    }

    fn lamps_of(&self, shown: &Aspect, head: &Head) -> Lamps {
        let letters = lamps_of(head);
        let mut lit = Lamps {
            lamps: vec![LampState::Off; letters.len()],
            stripes: vec![LampState::Off; head.stripes.chars().count()],
        };
        let Some(spec) = AspectSpec::named(&shown.name).filter(|spec| spec.fits(head)) else {
            return lit;
        };
        for (role, state) in spec.lamps {
            if let Some(lamp) = role.place(&letters).and_then(|place| lit.lamps.get_mut(place)) {
                *lamp = *state;
            }
        }
        let stripes = head.stripes.chars().zip(&mut lit.stripes);
        if let Some((_, stripe)) = stripes
            .into_iter()
            .find(|(colour, _)| Some(*colour) == spec.stripe)
        {
            *stripe = LampState::On;
        }
        lit
    }

    fn hand_signal(&self, name: &str) -> Option<ShuntOrder> {
        let found = HAND_SIGNALS.iter().find(|signal| signal.0 == name);
        found.map(|signal| signal.1)
    }

    fn hand_signal_of(&self, order: ShuntOrder) -> Option<&'static str> {
        let found = HAND_SIGNALS.iter().find(|signal| signal.1 == order);
        found.map(|signal| signal.0)
    }
}

fn class_of(speed: SpeedLimit) -> SpeedClass {
    match speed {
        SpeedLimit::Line => SpeedClass::Line,
        SpeedLimit::Kmh(100..) => SpeedClass::V100,
        SpeedLimit::Kmh(60..) => SpeedClass::V60,
        SpeedLimit::Kmh(_) => SpeedClass::V40,
    }
}

/// Whether S3 means that two blocks ahead are free, and not 100 km/h at the next signal (§ 4).
fn tells_of_blocks(head: &Head) -> bool {
    (head.kind == SignalKind::Block && !head.last_automatic) || head.exit_to_automatic_block
}

fn column_told(ahead: Expectation) -> Column {
    match ahead {
        Expectation::Speed(..100) => Column::V40Or60,
        Expectation::Speed(_) => Column::V100,
        Expectation::LineSpeed | Expectation::BlocksFree(_) => Column::Line,
        // the next one tells nothing of its speed, as a shunting disc or one which isn't interlocked: announce the stop
        Expectation::Stop | Expectation::Unknown | Expectation::Proceed => Column::Stop,
    }
}

/// The column of the next signal. A head which depends on one that isn't known announces the stop, and one which doesn't
/// leaves the telling to a warning disc.
fn column_of(next: Option<&Indication>, head: &Head) -> Column {
    let Some(next) = next else {
        return if head.dependent_on_next {
            Column::Stop
        } else {
            Column::Line
        };
    };
    let column = column_told(Expectation::of(next));
    // in the automatic block with four aspects S3 stands before S5
    let before_orange = next.ahead == Expectation::Stop;
    if column == Column::Line && head.four_aspect_block && tells_of_blocks(head) && before_orange {
        return Column::V100;
    }
    column
}

/// The speed indicator to light so that the train may go faster than the aspect says: the highest one within the speed of
/// the route (W21).
fn indicator_for(route: SpeedLimit, class: SpeedClass, head: &Head) -> Option<i32> {
    let SpeedLimit::Kmh(route) = route else {
        return None;
    };
    let useful = |speed: &i32| *speed > class.speed() && *speed <= route;
    let indicators = head.speed_indicators.iter().copied().filter(useful);
    indicators.max().filter(|_| class != SpeedClass::Line)
}

fn stop_aspect(head: &Head) -> Aspect {
    Aspect::named(match head.kind {
        SignalKind::Shunting if head.lamps.is_empty() => "M1",
        SignalKind::Shunting => "Ms1",
        SignalKind::Blocking => "Z1",
        SignalKind::Hump => "Rt1",
        SignalKind::Crossing => "Osp1",
        _ if head.arms > 0 => "Sr1",
        _ => "S1",
    })
}

/// The aspect of the name if the head can show it.
fn named(name: &str, head: &Head) -> Option<Aspect> {
    let spec = AspectSpec::named(name).filter(|spec| spec.fits(head));
    spec.map(|spec| Aspect::named(spec.name))
}

fn proceed_aspect(asked: &Intent, next: Option<&Indication>, head: &Head) -> Aspect {
    let (family, column) = if head.arms > 0 {
        // the arms don't tell what the next signal shows
        (Family::Arm, Column::Line)
    } else {
        (Family::Main, column_of(next, head))
    };
    match AspectSpec::best(family, class_of(asked.speed), column, head) {
        Some(spec) => Aspect {
            speed_indicator: indicator_for(asked.speed, spec.speed, head),
            left_track: asked.left_track && head.left_track_indicator,
            ..Aspect::named(spec.name)
        },
        None => stop_aspect(head),
    }
}

fn hump_aspect(bids: Hump, head: &Head) -> Option<Aspect> {
    match bids {
        Hump::PushForbidden => Some(Aspect::named("Rt1")),
        Hump::PushSlowly => named("Rt2", head),
        // where the disc can't bid the moderate speed the slow one is the safe one
        Hump::PushModerately => named("Rt3", head).or_else(|| named("Rt2", head)),
        Hump::PullBack => named("Rt4", head),
        Hump::CloseUp => named("Rt5", head),
    }
}

fn shunting_aspect(asked: &Intent, head: &Head) -> Option<Aspect> {
    match head.kind {
        SignalKind::Blocking => named("Z2", head),
        SignalKind::Hump => hump_aspect(asked.hump?, head),
        SignalKind::Shunting if head.lamps.is_empty() => named("M2", head),
        _ => named("Ms2", head),
    }
}

fn stop_indication(head: &Head) -> Indication {
    let shunting_forbidden = Indication {
        shunting: Shunting::Forbidden,
        ..Indication::default()
    };
    match head.kind {
        SignalKind::Shunting => Indication {
            train: Authority::None,
            ..shunting_forbidden
        },
        SignalKind::Distant | SignalKind::Repeater => Indication {
            train: Authority::Proceed,
            ahead: Expectation::Stop,
            ..Indication::default()
        },
        // § 7: a dark one counts as Osp1 until the head has passed
        SignalKind::Crossing => Indication {
            train: Authority::Proceed,
            crossing_speed: Some(20),
            ..Indication::default()
        },
        SignalKind::Hump => Indication {
            train: Authority::None,
            hump: Some(Hump::PushForbidden),
            ..shunting_forbidden
        },
        // § 4 and Ir-1 § 32: stop, then on sight at 40 km/h until a signal at proceed
        SignalKind::Block => Indication {
            train: Authority::StopThenOnSight,
            speed: Some(SpeedLimit::Kmh(40)),
            scope: Scope::UntilSignalPassedAtProceed,
            freight_may_pass_at_stop: head.freight_may_pass_at_stop,
            ..shunting_forbidden
        },
        SignalKind::Main | SignalKind::Blocking => shunting_forbidden,
    }
}

fn ahead_of(spec: &AspectSpec, shown: &Aspect, head: &Head) -> Expectation {
    // a signal which isn't interlocked with the next one doesn't tell of it, its warning disc does (§ 4)
    let silent = spec.column == Column::Line && spec.family == Family::Main && !head.dependent_on_next;
    if spec.family == Family::Arm || silent {
        return Expectation::Unknown;
    }
    match spec.column {
        Column::Stop => Expectation::Stop,
        Column::V100 if spec.name == "S3" && tells_of_blocks(head) => Expectation::BlocksFree(2),
        Column::V100 => Expectation::Speed(shown.speed_indicator_ahead.unwrap_or(100)),
        // 40 or 60 km/h: the lower one
        Column::V40Or60 => Expectation::Speed(shown.speed_indicator_ahead.unwrap_or(40)),
        Column::Proceed => Expectation::Proceed,
        Column::Line => Expectation::LineSpeed,
    }
}

fn proceed_indication(spec: &AspectSpec, shown: &Aspect, head: &Head) -> Indication {
    let indication = Indication {
        train: Authority::Proceed,
        speed: Some(SpeedLimit::Line),
        ahead: ahead_of(spec, shown, head),
        shunting: Shunting::Forbidden,
        left_track: shown.left_track,
        short_block: head.short_block,
        short_block_after_next: head.short_block_after_next,
        ..Indication::default()
    };
    if spec.speed == SpeedClass::Line {
        return indication;
    }
    // W21, lit or as a plate, lets the train go faster than the aspect. The signal before still announces the aspect
    let speed = spec.speed.speed();
    let raised = shown.speed_indicator.max(head.speed_plate).unwrap_or(0);
    // Sr3 of an entry or a route signal holds over the whole route (§ 4)
    let whole_route = spec.family == Family::Arm && head.entry;
    Indication {
        speed: Some(SpeedLimit::Kmh(speed.max(raised))),
        announced: (raised > speed).then_some(SpeedLimit::Kmh(speed)),
        scope: if whole_route {
            Scope::WholeRoute
        } else {
            Scope::UntilSwitchesCleared
        },
        ..indication
    }
}

/// How far the substitute signal holds (§ 4, Ir-1 § 63): onto the automatic block until a signal at proceed, from an exit
/// signal onto another line until the end of the switches, else until the next signal.
fn substitute_scope(head: &Head) -> Scope {
    if head.exit_to_automatic_block || head.kind == SignalKind::Block {
        Scope::UntilSignalPassedAtProceed
    } else if head.exit {
        Scope::UntilSwitchesCleared
    } else {
        Scope::UntilNextSignal
    }
}

/// What a disc at a hump bids, and the speed of the pushing (§ 8).
fn hump_indication(name: &str, head: &Head) -> Indication {
    let (bids, speed) = match name {
        "Rt2" => (Hump::PushSlowly, Some(3)),
        "Rt3" => (Hump::PushModerately, Some(5)),
        "Rt4" => (Hump::PullBack, None),
        "Rt5" => (Hump::CloseUp, Some(15)),
        _ => return stop_indication(head),
    };
    Indication {
        train: Authority::None,
        shunting: Shunting::Permitted,
        hump: Some(bids),
        shunting_speed: speed,
        ..Indication::default()
    }
}

#[cfg(test)]
mod tests;
