// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/signalscope.h, vehicle/signalscope.cpp
//! Where the reduced speed of a signal ends: past the switches it protects, or at the next signal.

use rsz_events::signalling::{Authority, Head, Indication, Scope, SignalKind, SpeedLimit};
use serde::{Deserialize, Serialize};

/// Where the speed a signal gives ends (`SpeedEnd`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeedEnd {
    /// The signal doesn't tell: he goes by what lies ahead in his table.
    #[default]
    Unknown,
    /// Once the train has left the switches the signal protects.
    Switches,
    /// At the next signal, whatever lies in between.
    NextSignal,
}

/// Where the speed of a signal which tells this ends (`EndOf`).
pub fn end_of(told: &Indication, signal: &Head) -> SpeedEnd {
    if !matches!(told.train, Authority::Proceed | Authority::OnSight) {
        return SpeedEnd::Unknown;
    }
    // the speed of the line ends nowhere
    if matches!(told.speed, None | Some(SpeedLimit::Line)) {
        return SpeedEnd::Unknown;
    }
    // the substitute signal holds differently at an entry and at an exit signal (Ie-1 par. 4 ust. 13 pkt 18), and a statement
    // without its place doesn't tell which one it is
    let has_place = signal.entry || signal.exit || signal.exit_to_automatic_block;
    if told.train == Authority::OnSight && signal.kind == SignalKind::Main && !has_place {
        return SpeedEnd::Unknown;
    }
    if told.scope == Scope::UntilSwitchesCleared {
        SpeedEnd::Switches
    } else {
        SpeedEnd::NextSignal
    }
}

/// The switches between a signal the train has passed and the next one (`SwitchArea`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwitchArea {
    /// One was seen ahead since the signal.
    found: bool,
}

impl SwitchArea {
    /// The train passed a signal, whose switches weren't looked for yet.
    pub fn enter(&mut self) {
        self.found = false;
    }

    /// Takes what the table has of them now. Returns true once the train has left them all. An area where none was found yet has
    /// no end: there may be none, or he doesn't see as far as the first one.
    pub fn left(&mut self, switch_ahead: bool) -> bool {
        self.found |= switch_ahead;
        self.found && !switch_ahead
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_signal_scope.cpp`.

    use rsz_events::signalling::{Aspect, system};

    use super::*;

    fn end(aspect: &str, head: &Head) -> SpeedEnd {
        let polish = system("pl.ie1").expect("the Polish signals");
        let aspect = Aspect {
            name: aspect.into(),
            ..Aspect::default()
        };
        end_of(&polish.interpret(&aspect, head), head)
    }

    fn head() -> Head {
        Head {
            stripes: "z".to_owned(),
            ..Head::new(SignalKind::Main, "zpcpb")
        }
    }

    #[test]
    fn a_reduced_speed_ends_past_the_switches_and_that_of_the_line_nowhere() {
        for aspect in ["S6", "S9", "S10", "S13"] {
            assert_eq!(end(aspect, &head()), SpeedEnd::Switches, "{aspect}");
        }
        for aspect in ["S1", "S2", "S5", ""] {
            assert_eq!(end(aspect, &head()), SpeedEnd::Unknown, "{aspect}");
        }
    }

    #[test]
    fn the_substitute_signal_holds_by_the_place_of_its_signal() {
        let entry = Head {
            entry: true,
            ..head()
        };
        assert_eq!(end("Sz", &entry), SpeedEnd::NextSignal);
        let exit = Head { exit: true, ..head() };
        assert_eq!(end("Sz", &exit), SpeedEnd::Switches);
        assert_eq!(end("S10", &exit), SpeedEnd::Switches);
        // the head doesn't tell which one it is
        assert_eq!(end("Sz", &head()), SpeedEnd::Unknown);
    }

    #[test]
    fn the_switches_are_left_once_none_of_those_found_is_ahead() {
        let mut area = SwitchArea::default();
        area.enter();
        // none in sight yet
        assert!(!area.left(false));
        assert!(!area.left(true));
        assert!(!area.left(true));
        assert!(area.left(false));
        // the next signal has switches of its own
        area.enter();
        assert!(!area.left(false));
    }
}
