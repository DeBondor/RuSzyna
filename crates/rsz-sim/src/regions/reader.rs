// SPDX-License-Identifier: MPL-2.0
//! The tracks, the wires and the models as the scenery has them, for whoever reads them beside the simulation.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_track::parted::Presence;
use rsz_track::{Network, Wires};

use crate::load::Models;

/// The copies which are read now.
#[derive(Debug)]
struct Copies {
    network: Arc<Network>,
    wires: Arc<Wires>,
    models: Arc<Models>,
}

/// Copies of the tracks, the wires and the models of the scenery which share what is packed. The regions come back in them as threads
/// read there, and go with the whole copy: nothing can be taken out of what several threads hold.
#[derive(Debug)]
pub(crate) struct Reader {
    /// With nothing but what is packed.
    network: Network,
    wires: Wires,
    models: Models,
    now: Mutex<Copies>,
}

/// Whether more is here than the first part, which always is.
fn was_read(presence: Presence) -> bool {
    presence.parts > presence.released + 1
}

impl Reader {
    /// Of tables all of whose regions are let go of.
    pub(crate) fn new(network: &Network, wires: &Wires, models: &Models) -> Self {
        Self {
            network: network.clone(),
            wires: wires.clone(),
            models: models.clone(),
            now: Mutex::new(Copies {
                network: Arc::new(network.clone()),
                wires: Arc::new(wires.clone()),
                models: Arc::new(models.clone()),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Copies> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tracks, to be held only for a while.
    pub(crate) fn network(&self) -> Arc<Network> {
        Arc::clone(&self.lock().network)
    }

    /// The wires, to be held only for a while.
    pub(crate) fn wires(&self) -> Arc<Wires> {
        Arc::clone(&self.lock().wires)
    }

    /// The models, to be held only for a while.
    pub(crate) fn models(&self) -> Arc<Models> {
        Arc::clone(&self.lock().models)
    }

    /// Lets go of what was read since the last time.
    pub(crate) fn renew(&self) {
        let mut now = self.lock();
        if was_read(now.network.tracks().presence()) {
            now.network = Arc::new(self.network.clone());
        }
        if was_read(now.wires.wires().presence()) {
            now.wires = Arc::new(self.wires.clone());
        }
        if was_read(now.models.presence()) {
            now.models = Arc::new(self.models.clone());
        }
    }
}
