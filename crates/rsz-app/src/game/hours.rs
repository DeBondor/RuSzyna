// SPDX-License-Identifier: MPL-2.0
//! The time at Steam, as long as the player wants it counted.

use rsz_playtime::{Hours, Plan};

use super::{Event, Game};

/// Gives the plan anew each time the player turns the counting on.
type Planner = Box<dyn Fn() -> Option<Plan> + Send>;

/// The hours of this game. Without a planner nothing is ever counted.
#[derive(Default)]
pub(super) struct Counted {
    planner: Option<Planner>,
    hours: Option<Hours>,
}

impl Counted {
    /// Counts from now on, or doesn't any more.
    fn allow(&mut self, wanted: bool) {
        if !wanted {
            self.hours = None;
        } else if self.hours.is_none() {
            let plan = self.planner.as_ref().and_then(|planner| planner());
            self.hours = plan.and_then(|plan| {
                Hours::count(plan)
                    .inspect_err(|error| tracing::warn!("no thread for the hours: {error}"))
                    .ok()
            });
        }
    }
}

impl Game {
    /// Steam counts the time from now on, if the settings let it.
    pub fn count_hours(&mut self, planner: impl Fn() -> Option<Plan> + Send + 'static) {
        self.counted.planner = Some(Box::new(planner));
        self.allow_hours();
    }

    pub(super) fn allow_hours(&mut self) {
        self.counted.allow(self.settings.general.steam_hours);
    }

    /// *Stop* in Steam is the cross of the window: the player is asked before an unsaved drive is lost.
    pub(super) fn follow_hours(&mut self) {
        if self.counted.hours.as_ref().is_some_and(Hours::is_stopped) {
            tracing::info!("Steam was told to stop the game");
            self.event(Event::Close);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use super::*;

    #[test]
    fn it_is_counted_once_while_it_is_wanted() {
        let asked = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&asked);
        let mut counted = Counted {
            planner: Some(Box::new(move || {
                count.fetch_add(1, Ordering::SeqCst);
                Some(Plan {
                    helper: Box::new(|| Command::new("never-started")),
                    steam: Box::new(|| None),
                    look: Duration::from_millis(1),
                    pause: Duration::from_millis(1),
                })
            })),
            hours: None,
        };
        counted.allow(false);
        assert!(counted.hours.is_none());
        // every change of any setting comes here
        counted.allow(true);
        counted.allow(true);
        assert!(counted.hours.is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        counted.allow(false);
        assert!(counted.hours.is_none());
        counted.allow(true);
        assert_eq!(asked.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn without_a_planner_nothing_is_counted() {
        let mut counted = Counted::default();
        counted.allow(true);
        assert!(counted.hours.is_none());
    }
}
