// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vr/openvr_imp.cpp
//! What a session goes through, apart from the calls into OpenXR: the runtime tells of its own state and of whether somebody wears the
//! headset, in any order, and both together are what the game sees.

use crate::types::SessionState;

/// The states a runtime tells of (`XrSessionState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RuntimeState {
    /// Nothing to do yet, or the runtime rests.
    Idle,
    /// The application should begin.
    Ready,
    /// Frames are wanted, but none of them is seen.
    Synchronized,
    /// Frames are seen.
    Visible,
    /// Frames are seen, and the controllers are ours.
    Focused,
    /// The application should end the session. It may be begun again later.
    Stopping,
    /// The runtime or the headset goes away.
    LossPending,
    /// The player wants the program to leave the headset.
    Exiting,
}

/// Something that happened to a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionEvent {
    /// The runtime went over to another state.
    State(RuntimeState),
    /// The headset was put on or taken off (`XR_EXT_user_presence`).
    Presence(bool),
    /// The whole runtime goes away.
    InstanceLoss,
}

/// What the runtime has to be told after an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SessionCall {
    /// `xrBeginSession`
    Begin,
    /// `xrEndSession`
    End,
}

/// Keeps what the runtime said last, and what follows from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lifecycle {
    runtime: RuntimeState,
    /// Whether somebody wears the headset, if the runtime ever said so.
    present: Option<bool>,
    /// It was seen at least once: a runtime without `XR_EXT_user_presence` goes back to `SYNCHRONIZED` when it is taken off.
    was_worn: bool,
    running: bool,
    lost: bool,
}

impl Default for Lifecycle {
    fn default() -> Self {
        Self {
            runtime: RuntimeState::Idle,
            present: None,
            was_worn: false,
            running: false,
            lost: false,
        }
    }
}

impl Lifecycle {
    /// Takes an event, and says what the runtime wants in answer.
    pub fn happen(&mut self, event: SessionEvent) -> Option<SessionCall> {
        match event {
            SessionEvent::State(state) => {
                self.runtime = state;
                match state {
                    RuntimeState::Ready if !self.running => {
                        self.running = true;
                        return Some(SessionCall::Begin);
                    }
                    RuntimeState::Stopping if self.running => {
                        self.running = false;
                        return Some(SessionCall::End);
                    }
                    RuntimeState::Visible | RuntimeState::Focused => self.was_worn = true,
                    RuntimeState::LossPending => self.lost = true,
                    _ => {}
                }
            }
            SessionEvent::Presence(present) => self.present = Some(present),
            SessionEvent::InstanceLoss => self.lost = true,
        }
        None
    }

    /// Whether the runtime takes frames.
    pub fn is_running(&self) -> bool {
        self.running && !self.lost
    }

    /// What it comes to for the game. Nothing of it is kept, so a headset which was put on again is worn again at once, whichever of the two
    /// the runtime tells of first.
    pub fn state(&self) -> SessionState {
        if self.lost {
            return SessionState::Lost;
        }
        let away = self.present == Some(false);
        match self.runtime {
            RuntimeState::Idle => SessionState::Idle,
            RuntimeState::Ready => SessionState::Ready,
            RuntimeState::Synchronized if away || (self.was_worn && self.present.is_none()) => {
                SessionState::TakenOff
            }
            RuntimeState::Synchronized => SessionState::Synchronized,
            RuntimeState::Visible | RuntimeState::Focused if away => SessionState::TakenOff,
            RuntimeState::Visible => SessionState::Visible,
            RuntimeState::Focused => SessionState::Focused,
            RuntimeState::Stopping => SessionState::Stopping,
            RuntimeState::LossPending => SessionState::Lost,
            RuntimeState::Exiting => SessionState::Exiting,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RuntimeState as R;
    use SessionEvent::{InstanceLoss, Presence, State};
    use SessionState as S;

    /// The state after each of `events`.
    fn run(life: &mut Lifecycle, events: &[SessionEvent]) -> Vec<SessionState> {
        let mut states = Vec::new();
        for event in events {
            life.happen(*event);
            states.push(life.state());
        }
        states
    }

    #[test]
    fn a_headset_taken_off_and_put_on_again_is_worn_again() {
        let mut life = Lifecycle::default();
        let begun = [
            State(R::Ready),
            State(R::Synchronized),
            State(R::Visible),
            State(R::Focused),
        ];
        assert_eq!(
            run(&mut life, &begun),
            [S::Ready, S::Synchronized, S::Visible, S::Focused]
        );
        // the runtime says nothing but that nobody is there, and then that somebody is
        assert_eq!(
            run(&mut life, &[Presence(false), Presence(true)]),
            [S::TakenOff, S::Focused]
        );
        // it goes back a state as well, and comes again in the other order
        let events = [
            Presence(false),
            State(R::Visible),
            State(R::Synchronized),
            State(R::Visible),
            State(R::Focused),
            Presence(true),
        ];
        assert_eq!(
            run(&mut life, &events),
            [
                S::TakenOff,
                S::TakenOff,
                S::TakenOff,
                S::TakenOff,
                S::TakenOff,
                S::Focused
            ]
        );
        // somebody is there, but something else covers the game: it isn't taken off
        assert_eq!(run(&mut life, &[State(R::Synchronized)]), [S::Synchronized]);
    }

    #[test]
    fn without_a_word_of_presence_going_back_means_taken_off() {
        let mut life = Lifecycle::default();
        let events = [
            State(R::Ready),
            State(R::Synchronized),
            State(R::Focused),
            State(R::Synchronized),
            State(R::Visible),
        ];
        assert_eq!(
            run(&mut life, &events),
            [S::Ready, S::Synchronized, S::Focused, S::TakenOff, S::Visible]
        );
    }

    #[test]
    fn a_session_which_was_stopped_begins_again() {
        let mut life = Lifecycle::default();
        assert!(!life.is_running());
        assert_eq!(life.happen(State(R::Ready)), Some(SessionCall::Begin));
        assert_eq!(life.happen(State(R::Focused)), None);
        assert!(life.is_running());
        assert_eq!(life.happen(State(R::Stopping)), Some(SessionCall::End));
        // told twice, ended once
        assert_eq!(life.happen(State(R::Stopping)), None);
        assert!(!life.is_running());
        assert!(!life.state().should_exit(), "it may come back");
        assert_eq!(life.happen(State(R::Idle)), None);
        assert_eq!(life.happen(State(R::Ready)), Some(SessionCall::Begin));
        assert!(life.is_running());
    }

    #[test]
    fn what_is_lost_stays_lost() {
        for loss in [State(R::LossPending), InstanceLoss] {
            let mut life = Lifecycle::default();
            run(&mut life, &[State(R::Ready), State(R::Focused), loss]);
            assert!(!life.is_running());
            assert_eq!(
                run(&mut life, &[State(R::Focused), Presence(true)]),
                [S::Lost, S::Lost]
            );
            assert!(life.state().should_exit());
        }
    }
}
