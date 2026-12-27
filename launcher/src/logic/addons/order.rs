// SPDX-License-Identifier: MPL-2.0
//! The order of the add-ons while it is changed: one is carried with the pointer, and the others make room for it.

use std::collections::HashMap;

use rsz_launcher_core::addons::{AddonView, OverlapView};

use crate::ui::motion::Spring;

/// Others are where they belong so many seconds after one was taken away from between them.
const SETTLE: f32 = 0.42;
/// The pointer moves so far before a press becomes carrying, so that a click with an unsteady hand stays a click.
const STILL: f32 = 4.0;

/// An add-on under a pressed button.
#[derive(Clone, Debug, PartialEq)]
struct Held {
    id: String,
    /// Where on the row it was taken, from its upper edge.
    grip: f32,
    /// Where the pointer was when it was pressed.
    from: f32,
    /// The pointer has gone far enough for carrying.
    carried: bool,
    /// The order before.
    before: Vec<String>,
}

/// The rows of the list from the top, where each of them is just now, and the one which is carried. Lengths are those of the
/// interface, before it is made larger.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    ids: Vec<String>,
    places: HashMap<String, Spring>,
    held: Option<Held>,
    /// The height of a row.
    row: f32,
}

impl Order {
    /// Nothing yet, with rows of this height.
    pub fn new(row: f32) -> Self {
        Self {
            row,
            ..Self::default()
        }
    }

    /// Takes what is there, from the top. Those which are new stand in their places at once; the others go to them.
    pub fn take(&mut self, ids: Vec<String>) {
        if self.ids == ids {
            return;
        }
        if self.held.as_ref().is_some_and(|held| !ids.contains(&held.id)) {
            self.held = None;
        }
        self.places.retain(|id, _| ids.contains(id));
        for (place, id) in ids.iter().enumerate() {
            let there = Spring::resting(place as f32 * self.row);
            self.places.entry(id.clone()).or_insert(there);
        }
        self.ids = ids;
    }

    /// The ids from the top.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    /// Which place an add-on has from the top.
    pub fn place(&self, id: &str) -> Option<usize> {
        self.ids.iter().position(|known| known == id)
    }

    /// How far below the top of the list a row is drawn.
    pub fn at(&self, id: &str) -> f32 {
        self.places.get(id).map_or(0.0, |spring| spring.at)
    }

    /// The one which is carried just now.
    pub fn carried(&self) -> Option<&str> {
        let held = self.held.as_ref().filter(|held| held.carried)?;
        Some(&held.id)
    }

    /// The button went down on a row, `at` below the top of the list.
    pub fn press(&mut self, id: &str, at: f32) {
        self.held = Some(Held {
            id: id.to_owned(),
            grip: at - self.at(id),
            from: at,
            carried: false,
            before: self.ids.clone(),
        });
    }

    /// Whether a button is down on a row.
    pub fn is_pressed(&self) -> bool {
        self.held.is_some()
    }

    /// The pointer went to `at` below the top of the list. Whether anything changed by it.
    pub fn move_to(&mut self, at: f32) -> bool {
        let Some(held) = &mut self.held else {
            return false;
        };
        held.carried |= (at - held.from).abs() > STILL;
        if !held.carried {
            return false;
        }
        let last = self.ids.len().saturating_sub(1);
        let lowest = last as f32 * self.row;
        // a little over the ends, so that it is felt that there is no more
        let over = |beyond: f32| self.row * 0.35 * (1.0 - (-beyond / self.row).exp());
        let free = at - held.grip;
        let place = if free < 0.0 {
            -over(-free)
        } else if free > lowest {
            lowest + over(free - lowest)
        } else {
            free
        };
        self.places.insert(held.id.clone(), Spring::resting(place));
        let to = ((place / self.row).round().max(0.0) as usize).min(last);
        let id = held.id.clone();
        if let Some(from) = self.place(&id) {
            let id = self.ids.remove(from);
            self.ids.insert(to, id);
        }
        true
    }

    /// The button went up. Whether something was carried, and the new order from the top if it is another one.
    pub fn drop(&mut self) -> (bool, Option<Vec<String>>) {
        match self.held.take() {
            Some(held) if held.carried => (true, (held.before != self.ids).then(|| self.ids.clone())),
            _ => (false, None),
        }
    }

    /// Lets go of what is carried, and everything goes back.
    pub fn give_up(&mut self) {
        if let Some(held) = self.held.take() {
            self.ids = held.before;
        }
    }

    /// Moves one by a place. The new order from the top, unless it is at the end already.
    pub fn step(&mut self, id: &str, up: bool) -> Option<Vec<String>> {
        let from = self.place(id)?;
        let to = if up { from.checked_sub(1)? } else { from + 1 };
        if to >= self.ids.len() {
            return None;
        }
        self.ids.swap(from, to);
        Some(self.ids.clone())
    }

    /// Lets the rows go on towards their places, or puts them there at once for whoever wants nothing to move. Whether any is still on
    /// its way.
    pub fn go(&mut self, seconds: f32, still: bool) -> bool {
        let carried = self.carried().map(str::to_owned);
        let mut moves = false;
        for (place, id) in self.ids.iter().enumerate() {
            if carried.as_ref() == Some(id) {
                continue;
            }
            let goal = place as f32 * self.row;
            let Some(spring) = self.places.get_mut(id) else {
                continue;
            };
            spring.go(goal, SETTLE, seconds);
            if still || spring.is_at(goal, 0.2) {
                *spring = Spring::resting(goal);
            } else {
                moves = true;
            }
        }
        moves
    }
}

/// How far a list is moved in a second while something is carried at its edge: the nearer the pointer is to it, the faster. `at` is
/// that of the pointer in what is seen of the list, which is so `high`.
pub fn drift(at: f32, high: f32) -> f32 {
    const EDGE: f32 = 44.0;
    const FAST: f32 = 620.0;
    let part = |near: f32| ((EDGE - near) / EDGE).clamp(0.0, 1.0);
    (part(high - at) - part(at)) * FAST
}

/// The order as the core keeps it: from the bottom to the top.
pub fn from_the_bottom(ids: &[String]) -> Vec<String> {
    ids.iter().rev().cloned().collect()
}

/// The add-ons whose files one of them hides, and those which hide files of it, each once. Files which are the same in all or are read
/// together hide nothing.
pub fn neighbours(overlaps: &[OverlapView], id: &str) -> (Vec<String>, Vec<String>) {
    let (mut under, mut over) = (Vec::new(), Vec::new());
    for overlap in overlaps.iter().filter(|overlap| !overlap.same && !overlap.merged) {
        let Some(place) = overlap.addons.iter().position(|other| other == id) else {
            continue;
        };
        let top = place + 1 == overlap.addons.len();
        // of those above it the game sees the uppermost only
        let others = if top {
            overlap.addons.get(..place)
        } else {
            overlap.addons.get(overlap.addons.len() - 1..)
        };
        let list = if top { &mut under } else { &mut over };
        for other in others.unwrap_or_default() {
            if !list.contains(other) {
                list.push(other.clone());
            }
        }
    }
    (under, over)
}

/// What becomes of a file which several add-ons have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Only that of the uppermost is seen.
    Hidden,
    /// It is the same in all.
    Same,
    /// All are read.
    Merged,
}

/// The files the same add-ons have in common, with the same outcome.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shared {
    /// The add-ons from the top.
    pub addons: Vec<String>,
    /// What becomes of the files.
    pub outcome: Outcome,
    /// Their paths.
    pub paths: Vec<String>,
}

/// Puts the files together which the same add-ons have, in the order they came.
pub fn shared(overlaps: &[OverlapView]) -> Vec<Shared> {
    let mut groups: Vec<Shared> = Vec::new();
    for overlap in overlaps {
        let outcome = match (overlap.merged, overlap.same) {
            (true, _) => Outcome::Merged,
            (_, true) => Outcome::Same,
            _ => Outcome::Hidden,
        };
        let addons = from_the_bottom(&overlap.addons);
        let same = |group: &&mut Shared| group.outcome == outcome && group.addons == addons;
        match groups.iter_mut().find(same) {
            Some(group) => group.paths.push(overlap.path.clone()),
            None => groups.push(Shared {
                addons,
                outcome,
                paths: vec![overlap.path.clone()],
            }),
        }
    }
    groups
}

/// The name of an add-on, or its id when it isn't known.
pub fn name_of<'a>(addons: &'a [AddonView], id: &'a str) -> &'a str {
    let addon = addons.iter().find(|addon| addon.id == id);
    addon.map_or(id, |addon| addon.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(all: &str) -> Vec<String> {
        all.chars().map(String::from).collect()
    }

    fn order(all: &str) -> Order {
        let mut order = Order::new(50.0);
        order.take(ids(all));
        order
    }

    #[test]
    fn a_click_carries_nothing() {
        let mut order = order("abc");
        order.press("b", 60.0);
        assert!(!order.move_to(63.0));
        assert_eq!(order.carried(), None);
        assert_eq!(order.drop(), (false, None));
        assert_eq!(order.ids(), ids("abc"));
    }

    #[test]
    fn the_others_make_room() {
        let mut order = order("abcd");
        order.press("a", 10.0);
        assert!(order.move_to(70.0));
        assert_eq!(order.carried(), Some("a"));
        // it is where the hand holds it, and has gone past the middle of the next one
        assert_eq!(order.at("a"), 60.0);
        assert_eq!(order.ids(), ids("bacd"));
        assert_eq!(order.at("b"), 50.0, "it doesn't jump");
        assert!(order.go(0.1, false));
        assert!(order.at("b") < 50.0 && order.at("b") > 0.0);
        assert_eq!(order.at("a"), 60.0, "the carried one stays under the pointer");
        (0..60).for_each(|_| _ = order.go(1.0 / 60.0, false));
        assert_eq!(order.at("b"), 0.0);
        order.move_to(170.0);
        assert_eq!(order.drop(), (true, Some(ids("bcda"))));
        (0..60).for_each(|_| _ = order.go(1.0 / 60.0, false));
        assert_eq!((order.at("a"), order.go(0.1, false)), (150.0, false));
    }

    #[test]
    fn put_back_where_it_was_nothing_changes() {
        let mut order = order("abc");
        order.press("a", 10.0);
        order.move_to(110.0);
        order.move_to(12.0);
        assert_eq!(order.drop(), (true, None));
        order.press("a", 10.0);
        order.move_to(110.0);
        order.give_up();
        assert_eq!(order.ids(), ids("abc"));
        assert_eq!(order.drop(), (false, None));
    }

    #[test]
    fn it_stays_in_the_list() {
        let mut order = order("abc");
        order.press("b", 60.0);
        order.move_to(-9000.0);
        assert!(order.at("b") >= -20.0 && order.at("b") < 0.0);
        assert_eq!(order.ids(), ids("bac"));
        order.move_to(9000.0);
        assert!(order.at("b") > 100.0 && order.at("b") <= 120.0);
        assert_eq!(order.ids(), ids("acb"));
    }

    #[test]
    fn a_step_is_a_place() {
        let mut order = order("abc");
        assert_eq!(order.step("b", true), Some(ids("bac")));
        assert_eq!(order.step("b", true), None);
        assert_eq!(order.step("b", false), Some(ids("abc")));
        assert_eq!(order.step("c", false), None);
        assert_eq!(order.step("x", false), None);
        assert!(!order.go(0.0, true), "nothing moves for whoever wants it so");
        assert_eq!(order.at("c"), 100.0);
    }

    #[test]
    fn what_is_gone_is_let_go_of() {
        let mut order = order("abc");
        order.press("b", 60.0);
        order.move_to(90.0);
        order.take(ids("ac"));
        assert!(!order.is_pressed());
        assert_eq!(order.at("c"), 100.0, "it goes up from where it was");
        order.take(ids("dac"));
        assert_eq!(order.at("d"), 0.0);
    }

    #[test]
    fn a_list_moves_at_its_edges_only() {
        assert_eq!(drift(200.0, 400.0), 0.0);
        assert!(drift(5.0, 400.0) < drift(30.0, 400.0) && drift(30.0, 400.0) < 0.0);
        assert!(drift(395.0, 400.0) > 0.0);
        assert_eq!(drift(-900.0, 400.0), -drift(1300.0, 400.0));
    }

    fn overlap(path: &str, addons: &str, same: bool, merged: bool) -> OverlapView {
        OverlapView {
            path: path.to_owned(),
            addons: ids(addons),
            same,
            merged,
        }
    }

    #[test]
    fn it_is_known_who_hides_whom() {
        let all = [
            overlap("1", "abc", false, false),
            overlap("2", "ab", false, false),
            overlap("3", "ad", true, false),
            overlap("4", "ad", false, true),
        ];
        assert_eq!(neighbours(&all, "a"), (vec![], ids("cb")));
        assert_eq!(neighbours(&all, "b"), (ids("a"), ids("c")));
        assert_eq!(neighbours(&all, "c"), (ids("ab"), vec![]));
        assert_eq!(neighbours(&all, "d"), (vec![], vec![]));
    }

    #[test]
    fn files_of_the_same_add_ons_stand_together() {
        let all = [
            overlap("1", "ab", false, false),
            overlap("2", "ac", false, false),
            overlap("3", "ab", false, false),
            overlap("4", "ab", true, false),
        ];
        let groups = shared(&all);
        assert_eq!(groups.len(), 3);
        assert_eq!((groups[0].paths.len(), &groups[0].addons), (2, &ids("ba")));
        assert_eq!(groups[2].outcome, Outcome::Same);
    }
}
