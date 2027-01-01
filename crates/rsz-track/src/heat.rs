// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackBuckle.cpp
//! The heat buckling the tracks of the network, by themselves and under trains.

use rsz_core::TrackId;
use rsz_scenery::{TrackKind, Way};
use serde::{Deserialize, Serialize};

use crate::buckle::{self, CURVE_RADIUS, Limits, Lobes, Purpose, Verdict, draw, natural};
use crate::effect::Effect;
use crate::network::Network;
use crate::settings::Buckling;
use crate::switch::Train;

/// How often the temperature is looked at, seconds.
const INTERVAL: f64 = 60.0;

/// What the buckling keeps from step to step.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Heat {
    /// The temperature of the rails, degrees Celsius, as [`Network::set_rail_temperature`] gives it.
    pub rails: Option<f64>,
    /// The tracks the heat can buckle, looked for once.
    sites: Option<Vec<TrackId>>,
    clock: f64,
    /// The tracks to buckle under a train, in the next step.
    due: Vec<TrackId>,
}

impl Network {
    /// Tells how warm the rails are; see [`crate::buckle::rail_temperature`]. Until then the heat buckles nothing.
    pub fn set_rail_temperature(&mut self, celsius: f64) {
        self.heat.rails = Some(celsius);
    }

    /// How warm the rails are, degrees Celsius, as far as it was told.
    pub fn rail_temperature(&self) -> Option<f64> {
        self.heat.rails
    }

    /// The tracks the heat can buckle, once they have been looked for.
    pub fn weak_spots(&self) -> &[TrackId] {
        self.heat.sites.as_deref().unwrap_or_default()
    }

    /// The shape of the buckle the heat makes on a track in the middle of which it has this radius.
    fn natural_at(&self, index: usize) -> (f64, rsz_scenery::Buckle, bool) {
        let track = &self.tracks[index];
        let (radius, outward) = track.plan_radius(0.5 * track.paths[0].length());
        let curve = outward.is_some() && radius < CURVE_RADIUS;
        (radius, natural(curve), outward.is_some())
    }

    fn heat_can_buckle(&self, index: usize) -> bool {
        let track = &self.tracks[index];
        if track.kind != TrackKind::Plain
            || track.way != Way::Rail
            || track.portal
            || track.made
            || self.live[index].buckle.is_some()
        {
            return false;
        }
        let (radius, values, _) = self.natural_at(index);
        // welded rail is laid down to a radius of 190 m (PLK ST-T1-A8)
        if radius > 0.0 && radius < 190.0 {
            return false;
        }
        let length = track.paths[0].length();
        if length < buckle::room(values.length.map_or(0.0, f64::from)) {
            return false;
        }
        // a track lying across holds it. The original knows those only with the setting for cut rails
        buckle::weak_spot(
            track.buckle_key(),
            self.settings.seed,
            length,
            track.welded.worked,
        ) && self.rails_across(TrackId::from(index)).is_empty()
    }

    fn limits(&self, index: usize) -> Limits {
        let track = &self.tracks[index];
        let (radius, _, _) = self.natural_at(index);
        Limits::of(&track.welded, radius, track.declared(0).side)
    }

    pub(crate) fn update_heat(&mut self, dt: f64, effects: &mut Vec<Effect>) {
        let (Buckling::Automatic, Some(rails)) = (self.settings.buckling, self.heat.rails) else {
            return;
        };
        if self.heat.sites.is_none() {
            let sites = (0..self.tracks.len()).filter(|index| self.heat_can_buckle(*index));
            self.heat.sites = Some(sites.map(TrackId::from).collect());
            // a scenario can start in the heat
            self.heat.clock = INTERVAL;
        }
        for track in std::mem::take(&mut self.heat.due) {
            if self.state(track).buckle.is_none() {
                self.buckle_naturally(track, effects);
            }
        }
        self.heat.clock += dt;
        if self.heat.clock < INTERVAL {
            return;
        }
        self.heat.clock = 0.0;
        for track in self.weak_spots().to_vec() {
            let index = track.index();
            if index >= self.tracks.len() || self.live[index].buckle.is_some() {
                continue;
            }
            // kept, for this looks at tracks far from every train
            let known = self.weak_limits.get(&track).copied();
            let (neutral, limits) = known.unwrap_or_else(|| {
                let found = (f64::from(self.tracks[index].welded.neutral), self.limits(index));
                self.weak_limits.insert(track, found);
                found
            });
            if limits.decide(rails - neutral, false, 1.0) == Verdict::ByItself {
                self.buckle_naturally(track, effects);
            }
        }
    }

    fn buckle_naturally(&mut self, track: TrackId, effects: &mut Vec<Effect>) {
        let index = track.index();
        let Some(owner) = self.tracks.get(index) else {
            return;
        };
        let (radius, mut values, _) = self.natural_at(index);
        let (_, outward) = owner.plan_radius(0.5 * owner.paths[0].length());
        let place = draw(owner.buckle_key(), self.settings.seed, Purpose::Place, 0);
        let there = Lobes::resolve(&values, owner.paths[0].length(), outward, radius, place, 0.0);
        // where it doesn't fit, the original has the centre at 0
        values.centre = Some(there.map_or(0.0, |there| there.centre as f32));
        self.buckle(track, &values, effects);
    }

    /// The first vehicle of a train comes onto a track.
    pub(crate) fn heat_enters(&mut self, index: usize, train: &Train) {
        let (Buckling::Automatic, Some(rails)) = (self.settings.buckling, self.heat.rails) else {
            return;
        };
        let track = TrackId::from(index);
        // the sites are found in the order of the tracks
        if self.live[index].buckle.is_some() || self.weak_spots().binary_search(&track).is_err() {
            return;
        }
        let stirs = buckle::stirs(train.speed_kmh.abs(), train.braking);
        let rise = rails - f64::from(self.tracks[index].welded.neutral);
        let limits = self.limits(index);
        let key = self.tracks[index].buckle_key();
        let state = &mut self.live[index];
        state.passes += 1;
        let drawn = draw(key, self.settings.seed, Purpose::Pass, state.passes);
        state.armed = limits.decide(rise, stirs, drawn) != Verdict::Holds;
    }

    /// The head of a train leaves a track: if the pass was drawn to buckle it, it does so under the rest of the train, which
    /// lifts the track between its bogies.
    pub(crate) fn heat_leaves(&mut self, index: usize) {
        if std::mem::take(&mut self.live[index].armed) {
            self.heat.due.push(TrackId::from(index));
        }
    }
}
