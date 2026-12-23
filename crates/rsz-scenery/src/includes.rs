// SPDX-License-Identifier: MPL-2.0
//! The way of an entry from the main file: the include directives which led to it.

use std::fmt;
use std::sync::Arc;

use rsz_text::Location;

/// The include directives which led to a file, the nearest first. Empty for the main file. Those who come from the same file share
/// one, so it costs a pointer.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Includes(Option<Arc<Step>>);

#[derive(PartialEq, Eq)]
struct Step {
    at: Location,
    before: Includes,
}

impl Includes {
    /// From the nearest directive to the one in the main file.
    pub fn iter(&self) -> impl Iterator<Item = &Location> {
        let mut next = self;
        std::iter::from_fn(move || {
            let step = next.0.as_deref()?;
            next = &step.before;
            Some(&step.at)
        })
    }

    /// It is the main file.
    pub fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    /// The directive in the main file, where an author looks first.
    pub fn first(&self) -> Option<&Location> {
        self.iter().last()
    }

    /// One directive more, in a file these led to.
    #[must_use]
    pub fn then(&self, at: Location) -> Self {
        Self(Some(Arc::new(Step {
            at,
            before: self.clone(),
        })))
    }

    /// The nearest directive, and those before it.
    pub(crate) fn split(&self) -> Option<(&Location, &Includes)> {
        self.0.as_deref().map(|step| (&step.at, &step.before))
    }

    /// Tells one apart from another without looking inside.
    pub(crate) fn address(&self) -> usize {
        self.0.as_ref().map_or(0, |step| Arc::as_ptr(step) as usize)
    }
}

impl fmt::Debug for Includes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

/// Gives equal ways to those who came by the same one.
#[derive(Default)]
pub(crate) struct Ways {
    /// The last way, step by step from the main file.
    steps: Vec<Includes>,
}

impl Ways {
    /// `from` has the nearest directive first.
    pub fn of(&mut self, from: &[Location]) -> Includes {
        let mut kept = 0;
        for (at, step) in from.iter().rev().zip(&self.steps) {
            if step.split().is_none_or(|(known, _)| known != at) {
                break;
            }
            kept += 1;
        }
        self.steps.truncate(kept);
        for at in from.iter().rev().skip(kept) {
            let before = self.steps.last().cloned().unwrap_or_default();
            self.steps.push(before.then(at.clone()));
        }
        self.steps.last().cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn those_who_come_by_the_same_way_share_it() {
        let at = |line| Location::new("a.scm", line);
        let mut ways = Ways::default();
        let first = ways.of(&[at(3), at(2), at(1)]);
        let lines = |way: &Includes| way.iter().map(|at| at.line).collect::<Vec<_>>();
        assert_eq!(lines(&first), [3, 2, 1]);
        assert_eq!(first.first(), Some(&at(1)));
        assert_eq!(ways.of(&[at(3), at(2), at(1)]).address(), first.address());
        let second = ways.of(&[at(4), at(2), at(1)]);
        let before = |way: &Includes| way.split().unwrap().1.address();
        assert_eq!(before(&second), before(&first));
        assert_eq!(lines(&ways.of(&[at(2), at(7)])), [2, 7]);
        assert!(ways.of(&[]).is_empty() && ways.of(&[]).first().is_none());
        assert_eq!(format!("{second:?}").matches("line").count(), 3);
    }
}
