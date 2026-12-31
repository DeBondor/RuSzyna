// SPDX-License-Identifier: MPL-2.0
//! A scenery which asks for routes: it has a memory cell of the name [`ASKING_CELL`] and writes into it what it wants.
//!
//! ```text
//! node -1 0 __dispatch.route memcell 0 0 0 none 0 0 none endmemcell
//! event entry updatevalues 0 __dispatch.route train:st_a:st_b 0 0 endevent
//! ```
//!
//! The words are `train:<signal>:<signal>`, `shunt:<signal>:<signal>`, where a track may stand for the second signal, and `back:<signal>`
//! for the route from a signal. In the next step the cell has the answer: `done` with the number of the first route, or `refused:` with
//! the reason, as the end of the key of its text ([`Refusal::key`]).

use rsz_core::MemCellId;
use rsz_scenery::Name;

use super::{RouteGoal, RouteKind};
use crate::action::Refusal;
use crate::sim::Simulation;

/// The name of the memory cell.
pub const ASKING_CELL: &str = "__dispatch.route";

/// What a text asks for.
enum Asked<'a> {
    Set(RouteKind, &'a str, &'a str),
    Back(&'a str),
}

fn read(text: &str) -> Option<Asked<'_>> {
    let mut words = text.split(':');
    let asked = match (words.next()?, words.next()?, words.next()) {
        ("train", from, Some(to)) => Asked::Set(RouteKind::Train, from, to),
        ("shunt", from, Some(to)) => Asked::Set(RouteKind::Shunting, from, to),
        ("back", from, None) => Asked::Back(from),
        _ => return None,
    };
    words.next().is_none().then_some(asked)
}

impl Simulation {
    /// Does what the scenery has written into its cell.
    pub(crate) fn hear_scenery(&mut self) {
        let Some(cell) = self.asking_cell else { return };
        let Some(text) = self.events.cell(cell).map(|cell| cell.text.to_lowercase()) else {
            return;
        };
        let Some(asked) = read(&text) else { return };
        let done = match asked {
            Asked::Set(kind, from, to) => self.set_asked(kind, from, to),
            Asked::Back(from) => self.take_asked_back(from),
        };
        let (text, number) = match done {
            Ok(number) => ("done".to_owned(), f64::from(number)),
            Err(why) => {
                let key = why.key();
                let reason = key.rsplit('.').next().unwrap_or(key);
                tracing::debug!("the scenery asks for a route, which isn't set: {why:?}");
                (format!("refused:{reason}"), 0.0)
            }
        };
        let text = Name::from(text);
        self.events
            .write_cell(cell, Some(&text), [Some(number), Some(0.0)]);
    }

    fn cell_of_signal(&self, name: &str) -> Result<MemCellId, Refusal> {
        let signals = self.signals();
        let signal = signals.find(name).and_then(|signal| signals.get(signal));
        signal.and_then(|signal| signal.cell).ok_or(Refusal::NoSuchThing)
    }

    fn set_asked(&mut self, kind: RouteKind, from: &str, to: &str) -> Result<u32, Refusal> {
        let from = self.cell_of_signal(from)?;
        let goal = match self.cell_of_signal(to) {
            Ok(signal) => RouteGoal::Signal(signal),
            Err(why) => RouteGoal::Track(self.rail.network.find(to).ok_or(why)?),
        };
        let numbers = self.set_route(kind, from, goal, None)?;
        Ok(numbers.first().copied().unwrap_or_default())
    }

    fn take_asked_back(&mut self, from: &str) -> Result<u32, Refusal> {
        let from = self.cell_of_signal(from)?;
        let mut routes = self.dispatch.routes().iter();
        let number = routes.find(|route| route.from == from).map(|route| route.number);
        let number = number.ok_or(Refusal::NothingToDo)?;
        self.route(&super::RouteOrder::Cancel(number))?;
        Ok(number)
    }
}
