// SPDX-License-Identifier: MPL-2.0
//! Names which are the same share their memory in what the reader gives. In what comes from a cache each has its own copy, until it
//! goes through here.

use std::collections::HashSet;

use crate::event::{Action, Animation};
use crate::{Item, Model, Name, Node, Track, Traction, Trainset, Vehicle};

/// How many different names are kept to be shared.
const MOST: usize = 1 << 20;

#[derive(Default)]
pub(super) struct Shared(HashSet<Name>);

/// What has names in it.
trait Names {
    fn share(&mut self, shared: &mut Shared);
}

impl Names for Name {
    fn share(&mut self, shared: &mut Shared) {
        if let Some(known) = shared.0.get(self) {
            *self = known.clone();
        } else if shared.0.len() < MOST {
            shared.0.insert(self.clone());
        }
    }
}

impl<T: Names> Names for Option<T> {
    fn share(&mut self, shared: &mut Shared) {
        self.iter_mut().for_each(|value| value.share(shared));
    }
}

impl<T: Names> Names for [T] {
    fn share(&mut self, shared: &mut Shared) {
        self.iter_mut().for_each(|value| value.share(shared));
    }
}

impl<T: Names> Names for Vec<T> {
    fn share(&mut self, shared: &mut Shared) {
        self.as_mut_slice().share(shared);
    }
}

impl<A: Names, B: Names> Names for (A, B) {
    fn share(&mut self, shared: &mut Shared) {
        self.0.share(shared);
        self.1.share(shared);
    }
}

macro_rules! names_of {
    ($($type:ty: $($field:ident).+ $(, $($more:ident).+)*;)*) => {
        $(impl Names for $type {
            fn share(&mut self, shared: &mut Shared) {
                self.$($field).+.share(shared);
                $(self.$($more).+.share(shared);)*
            }
        })*
    };
}

names_of! {
    Node: name;
    Model: node, model, skin;
    Traction: node, supply, parallel, line_type;
    crate::OwnTrack: track;
    crate::Load: kind;
    crate::Section: name, members;
    Trainset: name, track, vehicles;
    crate::MemoryCell: node, text, track;
    crate::Sound: node, files;
    crate::CellCheck: cell, text;
    crate::Launcher: node, event, shift_event, condition;
    crate::Child: event;
    crate::TrackLook: texture, side_texture;
    crate::Sleepers: model, skin;
    crate::TrackEvents: driven, any;
    Track: node, look, events, sections, switch.trackbed, rail_profile, timbers, buffer_stops, friction_cell, sleepers;
}

impl<const N: usize> Names for [Vec<Name>; N] {
    fn share(&mut self, shared: &mut Shared) {
        self.as_mut_slice().share(shared);
    }
}

impl<const N: usize> Names for [Option<Name>; N] {
    fn share(&mut self, shared: &mut Shared) {
        self.as_mut_slice().share(shared);
    }
}

impl Names for Vehicle {
    fn share(&mut self, shared: &mut Shared) {
        self.node.share(shared);
        for name in [
            &mut self.folder,
            &mut self.definition,
            &mut self.driver,
            &mut self.at.0,
        ] {
            name.share(shared);
        }
        for name in [&mut self.skin, &mut self.parameters, &mut self.destination] {
            name.share(shared);
        }
        self.own_track.share(shared);
        self.load.share(shared);
    }
}

impl Names for Action {
    fn share(&mut self, shared: &mut Shared) {
        match self {
            Self::UpdateValues { values, condition } | Self::AddValues { values, condition } => {
                values.text.share(shared);
                share_condition(condition, shared);
            }
            Self::Multiple {
                children, condition, ..
            } => {
                children.share(shared);
                share_condition(condition, shared);
            }
            Self::CopyValues { source, .. } => source.share(shared),
            Self::PutValues { text, .. } => text.share(shared),
            Self::Texture { skin, cell, .. } => {
                skin.share(shared);
                cell.share(shared);
            }
            Self::Animation(
                Animation::Rotate { submodel, .. }
                | Animation::Translate { submodel, .. }
                | Animation::Digital { submodel, .. },
            ) => submodel.share(shared),
            Self::Animation(Animation::File { file, submodel, .. }) => {
                file.share(shared);
                submodel.share(shared);
            }
            Self::Animation(Animation::Clip { name, .. } | Animation::Channel { name, .. }) => {
                name.share(shared);
            }
            _ => {}
        }
    }
}

fn share_condition(condition: &mut crate::Condition, shared: &mut Shared) {
    if let Some((_, text)) = &mut condition.cells.text {
        text.share(shared);
    }
}

impl Shared {
    /// Lets the names of the item share their memory with those before.
    pub fn share(&mut self, item: &mut Item) {
        match item {
            Item::Track(track) => track.share(self),
            Item::Traction(wire) => wire.share(self),
            Item::PowerSource(source) => source.node.share(self),
            Item::Model(model) => model.share(self),
            Item::Vehicle(vehicle) => vehicle.share(self),
            Item::Trainset(trainset) => trainset.share(self),
            Item::Sound(sound) => sound.share(self),
            Item::MemoryCell(cell) => cell.share(self),
            Item::Launcher(launcher) => launcher.share(self),
            Item::Event(event) => {
                event.name.share(self);
                event.targets.share(self);
                event.action.share(self);
            }
            Item::Isolated(section) | Item::Area(section) => section.share(self),
            Item::Catenary { file, .. } => file.share(self),
            Item::Other { kind, node, .. } => {
                kind.share(self);
                node.share(self);
            }
            Item::Signal(signal) => signal.node.share(self),
            Item::CatenarySkin(name)
            | Item::Lua(name)
            | Item::BinaryTerrain(name)
            | Item::HeightMap(name) => {
                name.share(self);
            }
            Item::Sky(_)
            | Item::Atmosphere(_)
            | Item::Time(_)
            | Item::Camera(_)
            | Item::Config(_)
            | Item::Weather(_)
            | Item::FirstInit => {}
        }
    }
}
