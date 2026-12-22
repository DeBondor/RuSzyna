// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/sound.cpp, audio/audiorenderer.cpp
//! The sources, the vehicles carrying them and the listener, and what the walls between them take.

use std::collections::HashMap;

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{Pose, VehicleId};

use crate::definition::Formula;
use crate::dsp::Speaker;
use crate::placement::{
    ListenerPlace, Placement, Proofing, ProofingTable, VARIANT_CROSSFADE, crossfade_start,
};
use crate::source::{Definition, LONG_AGO};
use crate::spatial::Cone;
use crate::voice::Bus;

/// The ears of the player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    /// In the world, metres.
    pub position: DVec3,
    /// Which way the listener looks.
    pub forward: Vec3,
    /// Which way is up for the listener.
    pub up: Vec3,
    /// The vehicle the listener sits in, or which the outside camera follows.
    pub vehicle: Option<VehicleId>,
    /// Where in or around the vehicle the listener is.
    pub place: ListenerPlace,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            forward: Vec3::Z,
            up: Vec3::Y,
            vehicle: None,
            place: ListenerPlace::FreeCamera,
        }
    }
}

impl Listener {
    pub(crate) fn right(&self) -> Vec3 {
        self.forward.cross(self.up).normalize_or(Vec3::NEG_X)
    }
}

/// What a source is besides its definition. Whatever the definition gives itself takes precedence.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceSetup {
    /// The vehicle carrying the source. The sound ends with the vehicle.
    pub owner: Option<VehicleId>,
    /// The folder of the vehicle, where its own samples are looked for first.
    pub folder: Option<String>,
    /// Where in the vehicle the source is.
    pub placement: Placement,
    /// Metres; -1 is heard everywhere, less than -1 is heard within that range, at the listener.
    pub range: f32,
    /// Place in the vehicle (x to the left, y up, z to the front), or in the world without one, metres.
    pub offset: DVec3,
    /// None for the one which suits the source: the vehicle's, or that of the scenery.
    pub bus: Option<Bus>,
    /// The loudspeaker the sound comes through, if any.
    pub speaker: Option<Speaker>,
    /// For a source louder one way than the others.
    pub cone: Option<Cone>,
}

impl Default for SourceSetup {
    fn default() -> Self {
        Self {
            owner: None,
            folder: None,
            placement: Placement::General,
            range: 50.0,
            offset: DVec3::ZERO,
            bus: None,
            speaker: None,
            cone: None,
        }
    }
}

impl SourceSetup {
    /// A source carried by a vehicle, with its samples looked for in the folder of the vehicle.
    pub fn on(vehicle: VehicleId, folder: &str, placement: Placement, range: f32) -> Self {
        Self {
            owner: Some(vehicle),
            folder: Some(folder.to_owned()),
            placement,
            range,
            ..Self::default()
        }
    }

    /// A source in the scenery.
    pub fn at(position: DVec3, range: f32) -> Self {
        Self {
            range,
            offset: position,
            ..Self::default()
        }
    }

    /// A sound of the interface, heard the same wherever the listener is.
    pub fn interface() -> Self {
        Self {
            range: -1.0,
            bus: Some(Bus::Interface),
            ..Self::default()
        }
    }
}

/// A sound source: its definition, the inside variant of it and what the simulation drives it with.
pub(crate) struct Source {
    pub outer: Definition,
    pub inside: Option<Definition>,
    pub owner: Option<VehicleId>,
    pub placement: Placement,
    pub range: f32,
    pub offset: DVec3,
    pub bus: Option<Bus>,
    pub speaker: Option<Speaker>,
    pub cone: Option<Cone>,
    /// The shift of the pitch both variants have, unless they give their own.
    pub variation: f32,
    pub gain: f32,
    pub pitch: f32,
    pub amplitude: Formula,
    pub frequency: Formula,
}

impl Source {
    pub fn definition(&self, inside: bool) -> &Definition {
        match &self.inside {
            Some(variant) if inside => variant,
            _ => &self.outer,
        }
    }

    pub fn definition_mut(&mut self, inside: bool) -> &mut Definition {
        match &mut self.inside {
            Some(variant) if inside => variant,
            _ => &mut self.outer,
        }
    }

    pub fn range(&self, inside: bool) -> f32 {
        let own = self.definition(inside).range;
        own.or(self.outer.range).unwrap_or(self.range)
    }

    pub fn placement(&self, inside: bool) -> Placement {
        let own = self.definition(inside).placement;
        own.or(self.outer.placement).unwrap_or(self.placement)
    }

    pub fn offset(&self, inside: bool) -> DVec3 {
        let own = self.definition(inside).offset;
        own.or(self.outer.offset).unwrap_or(self.offset)
    }

    pub fn proofing(&self, inside: bool) -> Option<Proofing> {
        self.definition(inside).proofing.or(self.outer.proofing)
    }

    pub fn variation(&self, inside: bool) -> f32 {
        let own = self.definition(inside).variation;
        own.or(self.outer.variation).unwrap_or(self.variation)
    }

    pub fn start(&self, inside: bool) -> f32 {
        let own = self.definition(inside).start;
        own.or(self.outer.start).unwrap_or(0.0)
    }

    pub fn bus(&self, inside: bool) -> Bus {
        self.bus.unwrap_or(match self.owner {
            Some(_) => Bus::Vehicle,
            None if self.range(inside) < 0.0 => Bus::Ambient,
            None => Bus::Environment,
        })
    }

    pub fn is_playing(&self) -> bool {
        self.outer.is_playing() || self.inside.as_ref().is_some_and(Definition::is_playing)
    }

    pub fn is_empty(&self) -> bool {
        self.outer.is_empty() && self.inside.as_ref().is_none_or(Definition::is_empty)
    }

    /// Changes which of the variants is the one to hear, when the listener went in or out.
    pub fn choose(&mut self, inside: bool, now: f64) {
        let Some(variant) = &mut self.inside else {
            return;
        };
        if variant.chosen == inside {
            return;
        }
        let (previous, next) = if inside {
            (&mut self.outer, variant)
        } else {
            (variant, &mut self.outer)
        };
        let playing = previous.is_playing();
        let switched = if playing {
            crossfade_start(now, previous.switched, VARIANT_CROSSFADE)
        } else {
            LONG_AGO
        };
        previous.chosen = false;
        previous.switched = switched;
        next.chosen = true;
        next.switched = switched;
        // it may have faded out a moment ago and wait to be stopped; it fades in again instead
        next.stop = false;
        // it goes on with a sound which has begun already
        if playing || !previous.play_beginning {
            next.play_beginning = false;
        }
    }
}

/// A vehicle which carries sounds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Carrier {
    pub pose: Pose,
    pub proofing: ProofingTable,
}

/// What the sources are heard with.
pub(crate) struct Scene {
    pub listener: Listener,
    pub velocity: Vec3,
    pub carriers: HashMap<VehicleId, Carrier>,
    pub doppler: f32,
    pub muffling: bool,
    pub air_absorption: f32,
    /// Seconds of the simulation, standing still while it's paused.
    pub time: f64,
}

impl Scene {
    /// The place of a source in the world. None for one on a vehicle which isn't there.
    pub fn position(&self, source: &Source, inside: bool) -> Option<DVec3> {
        let offset = source.offset(inside);
        match source.owner {
            None => Some(offset),
            Some(owner) => Some(self.carriers.get(&owner)?.pose.to_parent(offset)),
        }
    }

    /// How much of the sound the walls between it and the listener let through: 1 for all of it.
    pub fn proofing(&self, source: &Source, inside: bool) -> f32 {
        let placement = source.placement(inside);
        if placement == Placement::General {
            return 1.0;
        }
        let Listener { vehicle, place, .. } = self.listener;
        let ambient =
            placement == Placement::External && source.owner.is_none() && source.range(inside) < -1.0;
        let mut factor = 1.0;
        if let Some(owner) = source.owner {
            // out of the vehicle first, then into that of the listener
            let place = if vehicle == Some(owner) {
                place
            } else {
                ListenerPlace::FreeCamera
            };
            factor = match source.proofing(inside) {
                Some(own) => own[place.column()],
                None => self.table(owner).factor(placement, place),
            };
            if factor < 0.0 {
                // left undefined by the data
                factor = 1.0;
            }
        }
        if let Some(vehicle) = vehicle.filter(|v| Some(*v) != source.owner) {
            let through = if ambient {
                Placement::ExternalAmbient
            } else {
                Placement::External
            };
            factor *= self.table(vehicle).factor(through, place);
        }
        factor
    }

    fn table(&self, vehicle: VehicleId) -> ProofingTable {
        self.carriers
            .get(&vehicle)
            .map_or_else(ProofingTable::default, |c| c.proofing)
    }
}
