// SPDX-License-Identifier: MPL-2.0
//! What of a vehicle smokes, sparks, whirls up snow and shines from inside: what the picture needs beside the submodels which move.

use rsz_core::glam::DVec3;
use rsz_scenery::Name;

/// What a vehicle does to the air and to the light around it. The same `Arc` as before means that nothing changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Works {
    /// The smoke of its engine.
    pub exhaust: ExhaustScene,
    /// How hard it throws up the snow it goes through, 0 to 1.
    pub snow: f32,
    /// The strips of its pantographs.
    pub strips: Vec<StripScene>,
    /// Lit sections of the simple interior, by the names of their submodels, 0 to 1.
    pub sections: Vec<SectionScene>,
    /// The light of the cabs: the middle one, the front one, the rear one, 0 to 1.
    pub cabs: [f32; 3],
    /// Where the wipers are: 0 parked, 1 at the far end, and whether they are on their way back.
    pub wipers: Vec<(f32, bool)>,
    /// Which cab it is driven from: 1 the front one, -1 the rear one, 0 none.
    pub driven_from: i32,
    /// It is in a tunnel by the word of its track.
    pub in_tunnel: bool,
}

/// The smoke of an engine, for all sources in the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExhaustScene {
    /// Particles for each one the source gives by itself.
    pub rate: f32,
    /// What their opacity is multiplied by.
    pub opacity: f32,
    /// What the speed they come out with is multiplied by.
    pub speed: f32,
}

impl Default for ExhaustScene {
    fn default() -> Self {
        Self {
            rate: 0.0,
            opacity: 1.0,
            speed: 1.0,
        }
    }
}

/// The strip of a pantograph.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StripScene {
    /// In the frame of the vehicle, metres.
    pub place: DVec3,
    /// It is on a wire.
    pub touching: bool,
    /// The current through it, amperes.
    pub current: f64,
    /// The span over it and what feeds that.
    pub wire: Option<(u32, Option<u32>)>,
    /// The arc ice on the wire makes it draw, 0 to 1, where the physics reckons with the ice.
    pub arc: f32,
}

/// A lit section of the simple interior.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionScene {
    /// The name of its submodel.
    pub submodel: Name,
    /// 0 to 1.
    pub level: f32,
    /// It is a cab.
    pub is_cab: bool,
}
