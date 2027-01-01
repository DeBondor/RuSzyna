// SPDX-License-Identifier: MPL-2.0
//! What of a vehicle smokes, sparks, whirls up snow and shines from inside: what the picture needs beside the submodels which move.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_scenery::Name;

/// What a vehicle does to the air and to the light around it. The same `Arc` as before means that nothing changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Works {
    /// The smoke of its engine.
    pub exhaust: ExhaustScene,
    /// The fire of a steam locomotive whose models have one.
    pub fire: Option<FireScene>,
    /// Its horn sounds.
    pub horn: bool,
    /// The physics lets the ice on the wires break its contacts.
    pub feels_ice: bool,
    /// How hard it throws up the snow it goes through, 0 to 1.
    pub snow: f32,
    /// The strips of its pantographs.
    pub strips: Vec<StripScene>,
    /// The sections of the simple interior, lit or not, by the names of their submodels.
    pub sections: Arc<[SectionScene]>,
    /// How full it is, 0 to 1, and how far its load is off its floor, metres.
    pub load: LoadScene,
    /// The light of the cabs: the middle one, the front one, the rear one, 0 to 1.
    pub cabs: [f32; 3],
    /// Where the wipers are: 0 parked, 1 at the far end, and whether they are on their way back.
    pub wipers: Vec<(f32, bool)>,
    /// It has wipers, and their switches are where nothing moves.
    pub wipers_stand: bool,
    /// Which cab it is driven from: 1 the front one, -1 the rear one, 0 none.
    pub driven_from: i32,
    /// It is in a tunnel by the word of its track.
    pub in_tunnel: bool,
    /// The board with its destination, where it has a light: the number of its submodel in the model of the vehicle, and whether it shines.
    pub sign: Option<(u32, bool)>,
    /// The adapters on its couplers.
    pub adapters: Vec<AdapterScene>,
}

/// An adapter on a coupler.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterScene {
    /// The name of its model, as the files have it.
    pub model: Name,
    /// Where it is in the frame of the vehicle, metres.
    pub place: DVec3,
}

impl Default for Works {
    fn default() -> Self {
        Self {
            exhaust: ExhaustScene::default(),
            fire: None,
            horn: false,
            feels_ice: false,
            snow: 0.0,
            strips: Vec::new(),
            sections: Arc::from([]),
            load: LoadScene::default(),
            cabs: [0.0; 3],
            wipers: Vec::new(),
            wipers_stand: false,
            driven_from: 0,
            in_tunnel: false,
            sign: None,
            adapters: Vec::new(),
        }
    }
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
    /// How black they are in place of the colour of the source: 0 white steam, 1 soot. Only a steam locomotive says it.
    pub darkness: Option<f32>,
}

impl Default for ExhaustScene {
    fn default() -> Self {
        Self {
            rate: 0.0,
            opacity: 1.0,
            speed: 1.0,
            darkness: None,
        }
    }
}

/// The fire of a steam locomotive.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireScene {
    /// How brightly it glows, 0 to 1.
    pub brightness: f32,
    /// How much of its light gets out by the firehole door, 0 to 1.
    pub light: f32,
}

/// What of the load is seen.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadScene {
    /// What it is, by the name in the definition. Nothing: the vehicle is empty.
    pub kind: Option<Name>,
    /// 0 empty, 1 full: so much of the people or the pieces in its model shows.
    pub share: f32,
    /// How far its model is over its place in the file, metres.
    pub offset: f32,
}

impl Default for LoadScene {
    fn default() -> Self {
        Self {
            kind: None,
            share: 1.0,
            offset: 0.0,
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
