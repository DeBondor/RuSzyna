// SPDX-License-Identifier: MPL-2.0
//! Small layouts of tracks for the tests.

use rsz_core::EventId;
use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, Name, Node, Path, Stretch, TrackKind, Way};
use rsz_text::{Diagnostics, Location};
use rsz_track::{Names, Network, Settings};

/// A scenery being written.
#[derive(Default)]
pub(crate) struct Layout {
    pub entries: Vec<Entry>,
    /// The events there are, by their numbers.
    pub events: Vec<&'static str>,
}

impl Names for Layout {
    fn event(&self, name: &str) -> Option<EventId> {
        self.events
            .iter()
            .position(|event| *event == name)
            .map(EventId::from)
    }
}

pub(crate) fn at(x: f64, z: f64) -> DVec3 {
    DVec3::new(x, 0.0, z)
}

/// A way straight from one point to another.
pub(crate) fn line(start: DVec3, end: DVec3) -> Path {
    Path {
        whole: Stretch {
            start,
            end,
            ..Stretch::default()
        },
        pieces: Vec::new(),
    }
}

/// A way with two control points, given as places.
pub(crate) fn curve(start: DVec3, control1: DVec3, control2: DVec3, end: DVec3) -> Path {
    let mut path = line(start, end);
    path.whole.control1 = control1 - start;
    path.whole.control2 = control2 - end;
    path
}

impl Layout {
    pub fn item(&mut self, item: Item) {
        self.entries.push(Entry {
            at: Location::new("layout.scm", self.entries.len() as u32 + 1),
            from: Default::default(),
            template: None,
            group: None,
            item,
        });
    }

    pub fn track(&mut self, name: &str, kind: TrackKind, paths: Vec<Path>) -> &mut rsz_scenery::Track {
        self.item(Item::Track(Box::new(rsz_scenery::Track {
            node: Node {
                name: Some(Name::from(name)),
                ..Node::default()
            },
            kind,
            paths,
            width: 1.435,
            friction: 0.15,
            ..rsz_scenery::Track::default()
        })));
        match self.entries.last_mut().map(|entry| &mut entry.item) {
            Some(Item::Track(track)) => track,
            _ => unreachable!("it was put there just now"),
        }
    }

    pub fn plain(&mut self, name: &str, start: DVec3, end: DVec3) -> &mut rsz_scenery::Track {
        self.track(name, TrackKind::Plain, vec![line(start, end)])
    }

    pub fn road(&mut self, name: &str, start: DVec3, end: DVec3, width: f32) {
        let track = self.plain(name, start, end);
        (track.way, track.width) = (Way::Road, width);
    }

    /// A switch from a point along +z, 30 m, its branch 3 m to the left (+x).
    pub fn switch(&mut self, name: &str, start: DVec3) -> &mut rsz_scenery::Track {
        let branch = start + at(3.0, 30.0);
        let paths = vec![
            line(start, start + at(0.0, 30.0)),
            curve(start, start + at(0.0, 10.0), branch - at(1.0, 10.0), branch),
        ];
        self.track(name, TrackKind::Switch, paths)
    }

    pub fn build(&self) -> Network {
        let diagnostics = Diagnostics::default();
        let network = Network::new(&self.entries, self, Settings::default(), &diagnostics);
        let told: Vec<_> = diagnostics
            .list()
            .iter()
            .map(|told| told.message.clone())
            .collect();
        assert!(told.is_empty(), "{told:?}");
        network
    }
}
