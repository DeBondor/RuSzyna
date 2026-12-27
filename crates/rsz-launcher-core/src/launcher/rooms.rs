// SPDX-License-Identifier: MPL-2.0
//! How much rail there is for the trains of a scenery at their places.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::Duration;

use rsz_check::room::{Place, Rails};

use super::{Content, lock};
use crate::library::Scenery;
use crate::train::TrainPlace;

/// Nobody waits longer for the drive to begin because of this.
const PATIENCE: Duration = Duration::from_secs(4);

/// The metres of rail for each train of a scenery, by its file and its first line there.
pub(super) type Rooms = HashMap<(String, u32), f64>;

impl Content {
    /// How much rail there is for a train where it begins \[m\]. The first time the rails of its scenery are read, and all its trains
    /// looked at.
    pub fn room(&self, file: &str, train: &TrainPlace) -> Option<f64> {
        let scenery = self.library.scenery(file)?;
        let mut kept = lock(&self.rooms);
        let rooms = kept
            .entry(scenery.file.to_lowercase())
            .or_insert_with(|| Arc::new(self.rooms_of(scenery)));
        rooms.get(&(train.file.to_lowercase(), train.lines.0)).copied()
    }

    /// The same for a player who waits for the drive to begin. A few sceneries take half a minute to read: then nothing is said about them,
    /// unless the editor of trains has asked before.
    pub fn room_soon(self: &Arc<Self>, file: &str, train: &TrainPlace) -> Option<f64> {
        let (tell, told) = channel();
        let (content, file, train) = (Arc::clone(self), file.to_owned(), train.clone());
        let look = move || {
            // whoever asked may have gone on without it
            let _too_late = tell.send(content.room(&file, &train));
        };
        std::thread::Builder::new()
            .name("rails".into())
            .spawn(look)
            .ok()?;
        told.recv_timeout(PATIENCE).ok().flatten()
    }

    fn rooms_of(&self, scenery: &Scenery) -> Rooms {
        let Some(mut rails) = Rails::read(&self.vfs, &scenery.file) else {
            return Rooms::default();
        };
        let trains = scenery.trains.iter().filter_map(|train| {
            let room = rails.room(&Place {
                track: &train.track,
                offset: train.offset,
                velocity: train.velocity,
                reversed: train.reversed,
            })?;
            Some(((train.file.to_lowercase(), train.lines.0), room))
        });
        trains.collect()
    }
}
