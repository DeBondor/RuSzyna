// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/snowwake.cpp, vehicle/snowwake.h,
// vehicle/dynamic/weather.cpp
//! The snow which hangs in the air over the tracks after trains: slices of the air which vehicles stir as they go through loose
//! snow. It rises along the train, rolls up behind its last vehicle, drifts with the wind, thins and settles.

use std::collections::HashMap;

use glam::{DVec3, Vec2, Vec3};

/// Between the places of the grid, metres: no slice is closer to another one.
pub const SPACING: f64 = 2.5;
/// The most slices kept; past it none come until old ones have settled.
const MOST: usize = 6000;
/// Metres from the camera within which vehicles stir the haze at most: past the map, so that a train brings its cloud along.
const REACH: f64 = 900.0;
/// Seconds after which what hangs there is hardly seen, and metres for the length of a vehicle and the way of a frame.
const SEEN_FOR: f64 = 15.0;
const MARGIN: f64 = 50.0;

// what trains in dry powder look like: a smooth haze, thin under the first vehicle and up to the roofs at the end of a long train,
// a higher and wider cloud rolling up behind the last one, thick for 3 to 6 seconds, gone in 10 to 15
/// Metres of vehicles over which the cloud grows from the floor to the roofs.
const GROWTH_LENGTH: f32 = 80.0;
/// Metres over the rails it reaches under the first vehicle.
const FLOOR_HEIGHT: f32 = 1.2;
/// Extinction at the ground beside a long fast train in deep powder, in a metre.
const FULL_DENSITY: f32 = 0.12;
/// Seconds the air behind the last vehicle takes to roll the cloud up, and how much more snow it takes up with it.
const ROLL_TIME: f32 = 1.0;
const ROLL_GAIN: f32 = 2.2;
/// Seconds over which the snow in still air settles to 37 %.
const SETTLE_TIME: f32 = 6.5;
/// The least extinction worth drawing, and the longest a slice is kept, seconds.
const LEAST_DENSITY: f32 = 0.0015;
const LONGEST: f64 = 30.0;
/// Seconds after which a vehicle is a new train: the cloud grows from the floor again.
const NEW_PASSAGE: f64 = 1.5;
/// The haze of a slice fades out over so many of its widths.
const RADIUS_SHARE: f32 = 2.4;
/// From this width every other slice can be left out.
const THIN_WIDTH: f32 = 4.2;

/// A vehicle which goes through loose snow in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stir {
    /// Its middle at the heads of the rails, in the world.
    pub middle: DVec3,
    /// The way its front points, of length 1.
    pub front: Vec3,
    /// Its speed towards its front, metres per second.
    pub speed: f32,
    /// Its length, width and height, metres.
    pub size: Vec3,
    /// How much snow it throws up, 0 to 1.
    pub strength: f32,
}

/// A slice of the air over the track with the snow thrown up into it.
#[derive(Clone, Copy, Debug)]
struct Slice {
    place: DVec3,
    /// Of the vehicle which stirred it last.
    velocity: Vec3,
    /// The most snow a vehicle of the train threw up here.
    strength: f32,
    /// Metres of vehicles which went over it.
    passed: f32,
    height: f32,
    width: f32,
    /// When it was stirred last.
    stirred: f64,
    cell: [i32; 3],
    serial: u32,
    /// The last vehicle and frame which stirred it.
    pass: u32,
}

/// What a slice is like at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Cloud {
    /// At the heads of the rails, where the wind and the air the train drags along took it.
    pub centre: DVec3,
    /// The haze fades out over it, metres.
    pub radius: f32,
    /// Metres over the rails it reaches.
    pub top: f32,
    /// Extinction at the ground in its middle, in a metre.
    pub density: f32,
}

/// The snow in the air over the tracks. The application keeps it from frame to frame: [`SkyVolumeInput::snow`](super::SkyVolumeInput::snow).
#[derive(Clone, Debug, Default)]
pub struct SnowHaze {
    slices: Vec<Slice>,
    /// The slice of a place of the grid.
    cells: HashMap<[i32; 3], usize>,
    time: f64,
    wind: Vec3,
    serial: u32,
    pass: u32,
    version: u64,
}

fn smoothstep(low: f32, high: f32, value: f32) -> f32 {
    let t = ((value - low) / (high - low)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The place of the grid; a track over another one keeps its own slices.
fn cell_of(place: DVec3) -> [i32; 3] {
    [place.x / SPACING, place.y / 8.0, place.z / SPACING].map(|it| it.floor() as i32)
}

impl SnowHaze {
    /// Metres from the camera within which a vehicle is worth stirring for: as far as one sees, and as far beyond as the camera gets while
    /// the snow hangs there. `speed`: of the camera, metres per second.
    pub fn reach(sight: f64, speed: f64) -> f64 {
        let reach = sight + speed * SEEN_FOR + MARGIN;
        if reach >= 0.0 { reach.min(REACH) } else { REACH }
    }

    /// Nothing hangs in the air.
    pub fn is_empty(&self) -> bool {
        self.slices.is_empty()
    }

    /// Nothing hangs in the air any more: the vehicles were put elsewhere.
    pub fn clear(&mut self) {
        if !self.slices.is_empty() {
            self.slices.clear();
            self.cells.clear();
            self.version += 1;
        }
    }

    /// Goes on by `dt` seconds: what has settled goes, and the vehicles stir the air above their tracks. `wind`: at the ground, metres per
    /// second along `x` and `z`.
    pub fn step(&mut self, vehicles: &[Stir], wind: Vec2, dt: f32) {
        if dt.is_nan() || dt <= 0.0 || (self.slices.is_empty() && vehicles.is_empty()) {
            return;
        }
        self.time += f64::from(dt);
        self.wind = if wind.is_finite() {
            Vec3::new(wind.x, 0.0, wind.y)
        } else {
            Vec3::ZERO
        };
        for vehicle in vehicles {
            self.stir(vehicle, dt);
        }
        let mut index = 0;
        while let Some(slice) = self.slices.get(index) {
            if self.state(slice).is_some() {
                index += 1;
                continue;
            }
            self.cells.remove(&slice.cell);
            self.slices.swap_remove(index);
            if let Some(moved) = self.slices.get(index) {
                self.cells.insert(moved.cell, index);
            }
        }
        self.version += 1;
    }

    fn stir(&mut self, by: &Stir, dt: f32) {
        let sound =
            by.middle.is_finite() && by.front.is_finite() && by.speed.is_finite() && by.size.is_finite();
        if by.strength.is_nan() || by.strength <= 0.0 || !sound {
            return;
        }
        self.pass = self.pass.wrapping_add(1);
        let length = f64::from(by.size.x).clamp(1.0, 200.0);
        let steps = (length / SPACING).ceil().max(1.0) as u32;
        let front = by.front.as_dvec3();
        for step in 0..=steps {
            let along = length * (f64::from(step) / f64::from(steps) - 0.5);
            self.stir_at(by.middle + front * along, by, dt);
        }
    }

    fn stir_at(&mut self, place: DVec3, by: &Stir, dt: f32) {
        let cell = cell_of(place);
        let fresh = Slice {
            place,
            velocity: Vec3::ZERO,
            strength: 0.0,
            passed: 0.0,
            height: by.size.z,
            width: by.size.y,
            stirred: self.time,
            cell,
            serial: self.serial,
            pass: self.pass.wrapping_sub(1),
        };
        let index = match self.cells.get(&cell) {
            Some(&index) => index,
            None if self.slices.len() >= MOST => return,
            None => {
                self.serial = self.serial.wrapping_add(1);
                self.slices.push(fresh);
                self.cells.insert(cell, self.slices.len() - 1);
                self.slices.len() - 1
            }
        };
        let air = &mut self.slices[index];
        if self.time - air.stirred > NEW_PASSAGE {
            // what is left of the train before goes with it
            *air = Slice {
                serial: air.serial,
                ..fresh
            };
        }
        if air.pass != self.pass {
            air.passed += by.speed.abs() * dt;
            // a train which slows down throws up less: what it threw up before goes in a second or two
            air.strength *= (-dt / 1.5).exp();
        }
        air.pass = self.pass;
        air.strength = air.strength.max(by.strength.min(1.0));
        air.velocity = by.front * by.speed;
        air.height = air.height.max(by.size.z);
        air.width = air.width.max(by.size.y);
        air.stirred = self.time;
    }

    /// What the slice is like now, if anything is left of it.
    fn state(&self, of: &Slice) -> Option<Cloud> {
        cloud(of, self.time - of.stirred, self.wind)
    }

    /// All that hangs in the air, without every other one of the wide slices.
    pub(super) fn clouds(&self) -> impl Iterator<Item = Cloud> {
        self.slices.iter().filter_map(|slice| {
            let cloud = self.state(slice)?;
            let wide = cloud.radius > RADIUS_SHARE * THIN_WIDTH;
            (!wide || slice.serial.is_multiple_of(2)).then_some(cloud)
        })
    }

    /// Another number whenever something changed.
    pub(super) fn version(&self) -> u64 {
        self.version
    }
}

/// What a slice left alone for `age` seconds in the wind is like.
fn cloud(of: &Slice, age: f64, wind: Vec3) -> Option<Cloud> {
    if of.strength <= 0.0 || age > LONGEST {
        return None;
    }
    let age = age.max(0.0) as f32;
    let (height, width) = (of.height.clamp(2.5, 5.5), of.width.clamp(2.0, 3.5));
    // beside the train: from the floor of the first vehicle up to the roofs, wider and thicker along it
    let grown = 1.0 - (-of.passed / GROWTH_LENGTH).exp();
    let top = FLOOR_HEIGHT + (0.95 * height - FLOOR_HEIGHT) * grown;
    let spread = 0.3 * width + 1.0 + 0.55 * grown;
    let density = of.strength * FULL_DENSITY * (0.35 + 0.65 * grown);
    // behind it: the air closing in rolls the cloud up, then it widens, drifts, thins and settles
    let rolled = 1.0 - (-age / ROLL_TIME).exp();
    let blows = wind.length();
    let top_later = top + (top.max(height * (0.8 + 0.55 * grown)) - top) * rolled + 0.12 * age;
    let spread_later = spread * (1.0 + 0.35 * rolled) + (0.15 + 0.05 * blows) * age;
    let settled = (-age * (1.0 + 0.06 * blows) / SETTLE_TIME).exp();
    // the same snow in a wider and higher cloud is thinner
    let density =
        density * (1.0 + ROLL_GAIN * rolled) * (spread * top) / (spread_later * top_later) * settled;
    if density < LEAST_DENSITY {
        return None;
    }
    // the air the train drags along takes the cloud some way after it, the wind takes it all the time
    let dragged = 0.3 * smoothstep(5.0, 25.0, of.velocity.length()) * (1.0 - (-0.9 * age).exp()) / 0.9;
    Some(Cloud {
        centre: of.place + (of.velocity * dragged + wind * (0.9 * age)).as_dvec3(),
        radius: RADIUS_SHARE * spread_later,
        top: top_later,
        density,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A train of `vehicles` of 20 m going to +z at 30 m/s for `seconds`, its first vehicle at z = 0 in the end.
    fn after_a_train(vehicles: u32, seconds: f32) -> SnowHaze {
        let mut haze = SnowHaze::default();
        let frames = (seconds * 30.0) as i32;
        for frame in 1..=frames {
            let front = f64::from(frame - frames);
            let train: Vec<Stir> = (0..vehicles)
                .map(|number| Stir {
                    middle: DVec3::Z * (front - 10.0 - 20.0 * f64::from(number)),
                    front: Vec3::Z,
                    speed: 30.0,
                    size: Vec3::new(20.0, 3.0, 4.0),
                    strength: 1.0,
                })
                .collect();
            haze.step(&train, Vec2::ZERO, 1.0 / 30.0);
        }
        haze
    }

    fn near(haze: &SnowHaze, z: f64) -> Cloud {
        let away = |cloud: &Cloud| (cloud.centre.z - z).abs();
        let found = haze.clouds().min_by(|a, b| away(a).total_cmp(&away(b)));
        found.expect("snow hangs there")
    }

    #[test]
    fn it_rises_along_the_train_and_rolls_up_behind_it() {
        let haze = after_a_train(10, 15.0);
        let (first, last, behind) = (near(&haze, -2.0), near(&haze, -195.0), near(&haze, -230.0));
        assert!(
            first.top < 1.5 && (3.0..3.9).contains(&last.top),
            "{first:?} {last:?}"
        );
        assert!(first.density < 0.5 * last.density, "{first:?} {last:?}");
        assert!(
            behind.top > 4.0 && behind.density > last.density,
            "{last:?} {behind:?}"
        );
        assert!(near(&haze, -400.0).density < 0.5 * behind.density);
    }

    #[test]
    fn it_settles_and_nothing_is_left() {
        let mut haze = after_a_train(3, 5.0);
        let before = haze.version();
        haze.step(&[], Vec2::ZERO, 0.0);
        assert_eq!(haze.version(), before, "no time went by");
        for _ in 0..310 {
            haze.step(&[], Vec2::ZERO, 0.1);
        }
        assert!(haze.is_empty() && haze.cells.is_empty());
        assert!(haze.version() > before);
    }

    #[test]
    fn the_wind_takes_it_along() {
        let mut haze = after_a_train(3, 3.0);
        for _ in 0..40 {
            haze.step(&[], Vec2::new(5.0, 0.0), 0.1);
        }
        let middle = near(&haze, -60.0);
        // 4 s, and up to a third of one since the last vehicle left the place, at 0.9 of the wind
        assert!((18.0..19.6).contains(&middle.centre.x), "{middle:?}");
    }

    #[test]
    fn a_place_keeps_one_slice_and_the_grid_knows_it() {
        let mut haze = after_a_train(10, 30.0);
        assert!(haze.slices.len() < 700, "{}", haze.slices.len());
        for _ in 0..80 {
            haze.step(&[], Vec2::ZERO, 0.1);
            assert_eq!(haze.slices.len(), haze.cells.len());
            for (index, slice) in haze.slices.iter().enumerate() {
                assert_eq!(haze.cells[&slice.cell], index);
            }
        }
    }

    #[test]
    fn nonsense_stirs_nothing() {
        let mut haze = SnowHaze::default();
        let sound = Stir {
            middle: DVec3::ZERO,
            front: Vec3::Z,
            speed: 20.0,
            size: Vec3::new(20.0, 3.0, 4.0),
            strength: 1.0,
        };
        let broken = [
            Stir {
                strength: 0.0,
                ..sound
            },
            Stir {
                strength: f32::NAN,
                ..sound
            },
            Stir {
                middle: DVec3::splat(f64::NAN),
                ..sound
            },
            Stir {
                speed: f32::INFINITY,
                ..sound
            },
        ];
        haze.step(&broken, Vec2::NAN, 0.1);
        assert!(haze.is_empty());
        haze.step(&[sound], Vec2::NAN, 0.1);
        assert!(!haze.is_empty() && haze.wind == Vec3::ZERO);
        haze.clear();
        assert!(haze.is_empty());
        assert_eq!(SnowHaze::reach(f64::NAN, 1.0), 900.0);
        assert_eq!(SnowHaze::reach(100.0, 10.0), 300.0);
    }
}
