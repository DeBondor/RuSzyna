// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackJoints.cpp (the gaps remade with the heat)
//! The joints of the rails open and close with the heat of them: the tracks are laid again on another thread once a gap differs enough,
//! and the chunks with joints near the camera are made anew. The original looks at its joints every tenth of a second; here the heat
//! is compared with a picture and the joints are only looked at when it has changed.

use std::sync::Arc;

use rsz_core::TrackId;
use rsz_sim::objects::Shown;
use rsz_track::State;
use rsz_track::buckle::rail_temperature;
use rsz_track::look::{ChunkId, Look};

use super::super::land;
use crate::content::{Content, look_of};
use crate::world::scene::WeatherScene;

/// The joints are looked at after so many kelvins: less than what opens the longest rails by a step.
const STEP: f64 = 0.4;

/// The heat of the rails as the picture of the joints follows it.
#[derive(Debug, Default)]
pub struct Warmth {
    /// What the joints were last looked at with. Nothing: no rail has a joint.
    seen: Option<f64>,
    /// They are being laid again.
    waits: bool,
}

/// The tracks laid again.
pub struct Laid {
    /// How they look.
    pub look: Arc<Look>,
    /// The chunks in which tracks have moved, or are hidden or shown.
    pub moved: Vec<ChunkId>,
    /// Those whose joints are open by another width.
    pub opened: Vec<ChunkId>,
}

impl Warmth {
    /// For the tracks of a scenery.
    pub fn of(look: &Look) -> Self {
        Self {
            seen: look.has_rail_joints().then(|| look.rail_temperature()),
            waits: false,
        }
    }

    /// Whether the joints have to be laid again in this weather.
    pub fn calls(&mut self, weather: &WeatherScene, look: &Look) -> bool {
        let Some(seen) = &mut self.seen else {
            return false;
        };
        let (sun, overcast) = (weather.air.sun.into(), weather.overcast.into());
        let heat = rail_temperature(weather.temperature.into(), sun, overcast);
        if self.waits || !heat.is_finite() || (heat - *seen).abs() < STEP {
            return false;
        }
        *seen = heat;
        self.waits = !look.opened_by(heat).is_empty();
        self.waits
    }

    /// The heat to lay the tracks with in place of these.
    pub fn asked_for(&self, before: &Look) -> f64 {
        self.seen.unwrap_or_else(|| before.rail_temperature())
    }

    /// What was asked for last is there.
    pub fn is_laid(&mut self) {
        self.waits = false;
    }
}

/// Lays the tracks again. `before`: how they look now. `tracks`: those which were bent or straightened, hidden or shown.
pub fn lay(
    content: &Content,
    before: &Look,
    state: Option<&State>,
    shown: &Shown,
    tracks: &[TrackId],
    heat: f64,
) -> Laid {
    let files = (&content.files, &content.along, &*content.diagnostics);
    let mut look = look_of(&content.network, &content.entries, &content.track_textures, files);
    let opened = before.opened_by(heat);
    look.set_rail_temperature(if opened.is_empty() {
        before.rail_temperature()
    } else {
        heat
    });
    let buckled = state.iter().flat_map(|state| &state.tracks);
    let buckled: Vec<TrackId> = (buckled.filter(|(_, state)| state.buckle.is_some()))
        .map(|(track, _)| *track)
        .collect();
    let mut moved = Vec::new();
    if !(buckled.is_empty() && tracks.is_empty()) {
        let mut network = content.network.clone();
        if let Some(state) = state {
            network.restore(state);
        }
        // it begins with tracks which lie as they were built: those bent earlier are still bent
        look.refresh(&network, &buckled);
        moved = look.refresh(&network, tracks);
    }
    look.leave_out(|track| !land::is_shown(shown, track));
    Laid {
        look: Arc::new(look),
        moved,
        opened,
    }
}

#[cfg(test)]
#[path = "warmth_tests.rs"]
mod tests;
