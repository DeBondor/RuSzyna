// SPDX-License-Identifier: MPL-2.0
//! How much rail there is for a train at the place where a scenery puts it: a longer one than its author meant hangs over the
//! end of a siding, and derails as soon as the drive begins.

use std::collections::HashSet;

use rsz_core::{EventId, InstanceId, MemCellId, TrackId, VehicleId};
use rsz_scenery::world::{Packages, When};
use rsz_scenery::{Entry, Item, Lines, Name, Options, Triangles, Visitor, Way, read_packaged};
use rsz_text::Diagnostics;
use rsz_track::{Follower, Names, Network, Run, Settings, Train};
use rsz_vfs::Vfs;

/// Nobody wants to know of more rail than this \[m\].
const MOST: f64 = 2000.0;
/// So far an axle goes at once, and so exactly the end is found \[m\].
const STRIDE: f64 = 5.0;
const EXACT: f64 = 0.1;
/// A train which stands on a track with an event for standing trains, and doesn't reach far enough onto it, is put here \[m\], as
/// `rsz_vehicle::world::placing` has it.
const REACH_EVENT: f32 = 8.0;

/// Where a scenery puts a train.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place<'p> {
    /// The track.
    pub track: &'p str,
    /// Where its front is, metres from the start of the track.
    pub offset: f32,
    /// How fast it goes at the beginning, km/h.
    pub velocity: f32,
    /// It faces the start of the track.
    pub reversed: bool,
}

/// The rails of a scenery.
pub struct Rails {
    network: Network,
    /// So many tracks the scenery has. Where they end, those past the end are added by whoever runs off.
    own: usize,
}

/// What the tracks name.
#[derive(Default)]
struct Known {
    events: HashSet<String>,
    models: HashSet<Name>,
}

impl Names for Known {
    fn event(&self, name: &str) -> Option<EventId> {
        self.events.contains(&name.to_lowercase()).then_some(EventId(0))
    }

    fn cell(&self, _: &str) -> Option<MemCellId> {
        Some(MemCellId(0))
    }

    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.contains(name).then_some(InstanceId(0))
    }
}

#[derive(Default)]
struct Found {
    tracks: Vec<Entry>,
    known: Known,
}

impl Visitor for Found {
    fn entry(&mut self, entry: Entry) {
        match &entry.item {
            Item::Track(track) if track.way == Way::Rail => self.tracks.push(entry),
            Item::Event(event) => {
                self.known.events.insert(event.name.to_lowercase());
            }
            // a turntable is joined to its tracks only if there is a model of its name
            Item::Model(model) => self.known.models.extend(model.node.name.clone()),
            _ => {}
        }
    }

    fn triangles(&mut self, _: Triangles) {}

    fn lines(&mut self, _: Lines) {}
}

impl Rails {
    /// Reads those of a scenery, by its file in the folder `scenery/`. `None` when it can't be read. It takes a second or some for a
    /// large one.
    pub fn read(vfs: &Vfs, scenery: &str) -> Option<Self> {
        let options = Options {
            overhead_line: false,
            geometry: false,
            switch_trackbeds: false,
            ..Options::default()
        };
        // a map which is only there as a package isn't missing
        let packages = Packages {
            listing: vfs,
            when: When::Gone,
        };
        let mut found = Found::default();
        // its faults are the business of the check
        let faults = Diagnostics::default();
        read_packaged(vfs, scenery, &options, &packages, &faults, &mut found).ok()?;
        let network = Network::new(&found.tracks, &found.known, Settings::default(), &faults);
        Some(Self {
            own: network.tracks().len(),
            network,
        })
    }

    /// How long the rail is from the front of a train to where it ends behind the train \[m\], as the switches lie at the beginning. `None`
    /// when there is no such track, or its front isn't on it either. No more than 2000 is told.
    pub fn room(&mut self, place: &Place<'_>) -> Option<f64> {
        let track = self.network.find(place.track)?;
        let has_event = (self.network.track(track)).is_some_and(|track| !track.events.driven[0].is_empty());
        let waits = !place.reversed && has_event && place.velocity.abs() <= 1.0;
        let offset = match place.offset {
            offset if waits && (0.0..REACH_EVENT).contains(&offset) => REACH_EVENT,
            offset => offset,
        };
        let mut axle = Follower::default();
        if !self.go(&mut axle, Some(track), f64::from(offset)) {
            return None;
        }
        // the vehicles stand behind the front, and those of a reversed one towards the end of the track
        let back = if place.reversed { 1.0 } else { -1.0 };
        let mut room = 0.0;
        let mut stride = STRIDE;
        while room < MOST {
            let mut next = axle.clone();
            if self.go(&mut next, None, back * stride) {
                axle = next;
                room += stride;
            } else if stride > EXACT {
                stride = (0.5 * stride).max(EXACT);
            } else {
                break;
            }
        }
        Some(room)
    }

    /// Goes along the rails, from the start of a track if one is given. False past their end.
    fn go(&mut self, axle: &mut Follower, from: Option<TrackId>, distance: f64) -> bool {
        let mut effects = Vec::new();
        let mut wish = |_: &Network, _: TrackId| None;
        let mut run = Run {
            vehicle: VehicleId(0),
            train: Train {
                speed_kmh: 0.0,
                braking: false,
                pantographs: false,
            },
            primary: false,
            on_rails: false,
            driver: false,
            cab_occupied: false,
            intended: None,
            others: &[],
            wish: &mut wish,
        };
        if let Some(track) = from
            && !axle.put(&mut self.network, track, true, &mut run, &mut effects)
        {
            return false;
        }
        axle.advance(&mut self.network, distance, &mut run, &mut effects)
            && axle.track().is_some_and(|track| track.index() < self.own)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Game;

    /// Three tracks one after another, 50, 30 and 100 m long; the last one is written against the others.
    const LINE: &str = "node -1 0 one track normal 50 1.435 0.25 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1\n\
        0 0 0 0  0 0 0  0 0 0  0 0 50 0  0\nendtrack\n\
        node -1 0 two track normal 30 1.435 0.25 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1\n\
        0 0 50 0  0 0 0  0 0 0  0 0 80 0  0\nevent0 stands\nendtrack\n\
        node -1 0 three track normal 100 1.435 0.25 25 20 0 flat vis rail 4 bed 0.2 0.5 1.1\n\
        0 0 180 0  0 0 0  0 0 0  0 0 80 0  0\nendtrack\n\
        event stands multiple 0 none endevent\n";

    fn place(track: &str, offset: f32) -> Place<'_> {
        Place {
            track,
            offset,
            velocity: 0.0,
            reversed: false,
        }
    }

    fn rails() -> Rails {
        let game = Game::new(&[("scenery/line.scn", LINE)]);
        Rails::read(&game.vfs(), "line.scn").expect("it can be read")
    }

    fn is(found: Option<f64>, wanted: f64) {
        assert!(
            found.is_some_and(|found| (found - wanted).abs() < 0.2),
            "{found:?} and not {wanted}"
        );
    }

    #[test]
    fn the_rail_behind_a_train_goes_over_the_joints() {
        let mut rails = rails();
        is(rails.room(&place("one", 40.0)), 40.0);
        is(rails.room(&place("two", 20.0)), 70.0);
        // the last one begins at the other end: behind the front there is nothing but its own start
        is(rails.room(&place("three", 90.0)), 90.0);
        // asked once more, with the tracks past the end which the first ones ran onto
        is(rails.room(&place("one", 40.0)), 40.0);
        assert_eq!(rails.room(&place("nowhere", 0.0)), None);
        assert_eq!(rails.room(&place("one", 500.0)), None);
    }

    #[test]
    fn a_reversed_train_reaches_to_the_end() {
        let mut rails = rails();
        let turned = |track, offset| Place {
            reversed: true,
            ..place(track, offset)
        };
        is(rails.room(&turned("one", 10.0)), 170.0);
        is(rails.room(&turned("three", 60.0)), 120.0);
    }

    #[test]
    fn a_train_before_an_event_is_put_a_little_farther() {
        let mut rails = rails();
        is(rails.room(&place("two", 0.0)), 58.0);
        // not one which rolls, nor where there is no event
        let rolls = Place {
            velocity: 30.0,
            ..place("two", 0.0)
        };
        is(rails.room(&rolls), 50.0);
        is(rails.room(&place("one", 2.0)), 2.0);
    }

    #[test]
    fn a_scenery_which_isnt_there_has_no_rails() {
        let game = Game::new(&[("scenery/line.scn", "")]);
        assert!(Rails::read(&game.vfs(), "other.scn").is_none());
        assert_eq!(
            Rails::read(&game.vfs(), "line.scn").and_then(|mut rails| rails.room(&place("one", 0.0))),
            None
        );
    }
}
