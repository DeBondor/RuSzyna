// SPDX-License-Identifier: MPL-2.0
//! What the game sets for the tracks, and how they find the events, the cells and the models of the scenery.

use rsz_core::{EventId, InstanceId, MemCellId};
use serde::{Deserialize, Serialize};

/// Which tracks buckle in the heat (`physics.trackbuckling`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Buckling {
    /// None.
    Off,
    /// Those the scenery has buckled, and those an event buckles.
    #[default]
    Scenery,
    /// By the temperature of the rails as well.
    Automatic,
}

fn yes() -> bool {
    true
}

/// The settings of the original which the tracks go by. The default is that of the original.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Raises tracks on a cant, so that the lower rail stays where it was.
    pub raise_cant: bool,
    /// The number of intervals curves are divided into, and with it the smoothness of what is drawn (`splinefidelity`).
    pub fidelity: f32,
    /// Finds the events of a track by its name as well: `<track>:event1` and the like (`hiddenevents`).
    pub hidden_events: bool,
    /// Buckling in the heat.
    pub buckling: Buckling,
    /// The seed of the session, for what is drawn by lot.
    pub seed: u32,
    /// Jointed track has its joints where they are drawn (`gfx.railjoints`), see [`crate::rail_joints`].
    #[serde(default = "yes")]
    pub rail_joints: bool,
    /// Switches have theirs by the distance of their entry. Only for who hands on that distance: a switch read with 10 m, whatever its
    /// entry says, would have some it shouldn't.
    #[serde(default)]
    pub switch_joints: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            raise_cant: true,
            fidelity: 1.0,
            hidden_events: true,
            buckling: Buckling::Scenery,
            seed: 0,
            rail_joints: true,
            switch_joints: false,
        }
    }
}

/// Where the names of a scenery lead. Names are in lower case.
pub trait Names {
    /// An event.
    fn event(&self, name: &str) -> Option<EventId>;

    /// Whether the event is set off by a vehicle standing on its track too: its delay is -1 or less.
    fn for_standing(&self, event: EventId) -> bool {
        let _ = event;
        false
    }

    /// A memory cell.
    fn cell(&self, name: &str) -> Option<MemCellId> {
        let _ = name;
        None
    }

    /// A model placed in the scenery. A turntable without a model of its name derails and is joined to nothing.
    fn model(&self, name: &str) -> Option<InstanceId> {
        let _ = name;
        None
    }
}

/// No events, no cells and no models: for tracks alone.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoNames;

impl Names for NoNames {
    fn event(&self, _name: &str) -> Option<EventId> {
        None
    }
}
