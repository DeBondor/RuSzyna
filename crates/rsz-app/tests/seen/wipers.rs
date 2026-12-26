// SPDX-License-Identifier: MPL-2.0
//! Whether the driver sees out of the cab while it rains and snows: with the wipers on what is ahead has to look as through dry glass, and
//! without them it hasn't.
//!
//! The dry picture is taken in the same rain with the glass in a shelter, so nothing but the glass differs.

use std::path::PathBuf;

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::world::Act;
use rsz_app::world::scene::Scene;
use rsz_core::VehicleId;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::Command;
use rsz_launcher_core::settings::Quality;
use rsz_texture::Image;
use rsz_weather::Kind;

use crate::eye::{Area, Eye, Opening, turn};

/// The tangent of the angle around the middle of what the driver looks at which has to be clear.
const AROUND: f64 = 0.16;

/// The mean difference of two pictures in an area, 0 to 255.
pub fn difference(a: &Image, b: &Image, [low, high]: Area) -> f64 {
    let (low, high) = (low.as_uvec2(), high.as_uvec2());
    let (mut sum, mut count) = (0.0, 0.0);
    for row in low.y..high.y.min(a.height) {
        for column in low.x..high.x.min(a.width) {
            let at = ((row * a.width + column) * 4) as usize;
            for part in at..at + 3 {
                sum += f64::from(a.rgba[part].abs_diff(b.rgba[part]));
                count += 1.0;
            }
        }
    }
    sum / f64::max(count, 1.0)
}

/// What the driver sees of it, against dry glass.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    /// The mean difference with the wipers off.
    pub off: f64,
    /// The mean one of several moments with the wipers on.
    pub on: f64,
}

impl Sight {
    /// Most of what the weather takes away is given back, or it took nothing.
    pub fn is_clear(&self) -> bool {
        self.on < self.off * 0.45 || self.off < 4.0 && self.on < 5.0
    }
}

/// The part of the picture the driver looks at the track through, his head being straight.
fn ahead(eye: &mut Eye) -> Area {
    let shot = eye.play().shot();
    let way = shot.rotation * DVec3::NEG_Z;
    let level = DVec3::new(way.x, 0.0, way.z).normalize_or(DVec3::Z);
    let middle = shot.position + (level - DVec3::Y * 0.05) * 50.0;
    let side = level.cross(DVec3::Y) * AROUND * 50.0;
    let up = DVec3::Y * AROUND * 0.6 * 50.0;
    let corners = [middle - side - up, middle + side + up, middle - side + up, middle + side - up];
    let area = eye.area(&corners);
    area.unwrap_or([Vec2::ZERO, Vec2::ONE])
}

/// What is changed in the scene of a vehicle: whether its glass is in a shelter, and how fast the air comes at it, m/s.
fn around(eye: &mut Eye, id: VehicleId, is_dry: bool, speed: f64) {
    eye.change(Some(Box::new(move |scene: &mut Scene| {
        for vehicle in scene.vehicles.iter_mut().filter(|vehicle| vehicle.id == id) {
            let mut works = (*vehicle.works).clone();
            works.in_tunnel = is_dry;
            vehicle.works = works.into();
            if speed > 0.0 {
                let ahead = if vehicle.works.driven_from < 0 { -DVec3::Z } else { DVec3::Z };
                vehicle.motion.velocity = vehicle.motion.pose.rotation * ahead * speed;
            }
        }
    })));
}

/// Sits in the cab of the player's vehicle, lets it rain or snow, and looks out with the wipers off and on. `name` is for the pictures.
pub fn look_out(eye: &mut Eye, id: VehicleId, kind: Kind, speed: f64, name: &str) -> Sight {
    around(eye, id, true, 0.0);
    eye.play().act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(kind),
        seconds: 0.0,
    }));
    eye.play().camera.set_view(View::Eyes);
    // the clouds come, and the light goes with them
    eye.pass(30.0);
    eye.settle();
    // what is on the glass from before dries or melts
    eye.frames(120);
    let area = ahead(eye);
    let dry = eye.picture(&format!("{name}-dry"));
    around(eye, id, false, speed);
    let wet = |eye: &mut Eye, seconds: f64| {
        // the water is made by the card, picture by picture
        eye.frames((seconds * 60.0) as u32);
    };
    // snow takes longer to close it than rain
    wet(eye, if kind == Kind::Blizzard { 45.0 } else { 20.0 });
    let off = difference(&dry, &eye.picture(&format!("{name}-off")), area);
    for _ in 0..3 {
        eye.command(Command::WiperSwitchIncrease, 0.1);
    }
    wet(eye, 8.0);
    let mut on = 0.0;
    for moment in 0..4 {
        wet(eye, 0.37);
        on += difference(&dry, &eye.picture(&format!("{name}-on{moment}")), area) / 4.0;
    }
    for _ in 0..6 {
        eye.command(Command::WiperSwitchDecrease, 0.1);
    }
    eye.change(None);
    Sight { off, on }
}

#[test]
fn the_wipers_clear_the_view_of_the_driver_in_rain_and_snow() {
    let _turn = turn();
    let opening = Opening {
        // at the lowest one there is no water which runs
        quality: Quality::Medium,
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else {
        return;
    };
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    let id = eye.vehicle("TEK4-007").id;
    for kind in [Kind::Precipitation, Kind::Blizzard] {
        let sight = look_out(&mut eye, id, kind, 0.0, &format!("wipers-{kind:?}"));
        println!("{kind:?}: {sight:?}");
        assert!(sight.off > 5.0, "{kind:?} takes nothing of the view: {sight:?}");
        assert!(sight.is_clear(), "{kind:?}: {sight:?}");
    }
}

/// Pictures of real vehicles in a real scenery: `RSZ_SCENERY` is its file, `RSZ_VEHICLES` the names of the vehicles with commas between, each with `/2` after
/// it for its rear cab. With `RSZ_APP_PICTURES` they are kept.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn drivers_see_out_in_a_real_scenery() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let wanted = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let names = wanted("RSZ_VEHICLES", "45WE-019A,45WE-019E/2");
    let split = |name: &str| {
        let (name, cab) = name.split_once('/').unwrap_or((name, "1"));
        (name.trim().to_owned(), cab.parse::<u8>().unwrap_or(1))
    };
    let names: Vec<(String, u8)> = names.split(',').map(split).collect();
    let opening = Opening {
        wish: Wish {
            scenery: wanted("RSZ_SCENERY", "wrzosy_rpj69110.scn"),
            seed: 1,
            ..Wish::default()
        },
        installation: Some(game),
        vehicle: Some(names[0].0.clone()),
        quality: Quality::High,
        size: (960, 540),
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else { return };
    let mut faults = Vec::new();
    for (name, cab) in names {
        let id = eye.vehicle(&name).id;
        eye.play().sit(id, cab);
        eye.pass(1.0);
        eye.settle();
        for command in [Command::BatteryEnable, Command::CabActivationEnable] {
            eye.command(command, 1.0);
        }
        for (kind, speed) in [(Kind::Precipitation, 0.0), (Kind::Precipitation, 27.8), (Kind::Blizzard, 0.0), (Kind::Blizzard, 27.8)] {
            let label = format!("{name}-{cab}-{kind:?}-{speed:.0}");
            let sight = look_out(&mut eye, id, kind, speed, &label);
            println!("{label}: {sight:.1?}");
            if !sight.is_clear() {
                faults.push(format!("{label}: {sight:.1?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
