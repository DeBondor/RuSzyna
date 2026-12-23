// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_weather_characterisation.cpp, tests/unit/test_weather_update_characterisation.cpp

use super::*;
use crate::clock::Date;
use crate::clouds::{CloudLayer, Genus};
use crate::golden::{Mersenne, START, describe, describe_sky, fnv, number};
use crate::metar;
use crate::{Kind, Season};

mod golden;
mod life;

fn world(setup: &Setup) -> World {
    World::new(setup, Stations::builtin()).0
}

/// The world of the tests of the original: half past ten in January, 15 degrees, no overcast, a range of the fog of 2000 m.
fn bare(full: bool) -> World {
    let mut world = world(&Setup {
        full,
        seconds: 0.0,
        ground: 17.0,
        ..Setup::default()
    });
    world.state.clock = Clock::new(Date::new(2023, 1, 1).unwrap(), 10.5 * 3600.0);
    bare_air(&mut world);
    world
}

fn bare_air(world: &mut World) {
    (
        world.state.temperature,
        world.state.overcast,
        world.state.fog_range,
    ) = (15.0, 0.0, 2000.0);
}
