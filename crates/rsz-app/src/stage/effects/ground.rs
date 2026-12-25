// SPDX-License-Identifier: MPL-2.0
//! What lies on the ground: the snow and the water of the weather, the tracks and roads which are kept clear of it, and the marks of
//! feet and tyres in it.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId, WalkerId};
use rsz_render::ground::{GroundInput, Lakes, Mark, MarkKind, Snow, SurfaceWater, Way, WayKind};
use rsz_scenery::Way as TrackWay;
use rsz_track::Network;
use rsz_vehicle_def::fiz::Category;
use rsz_weather::Season;

use super::Round;
use crate::content::Content;
use crate::world::scene::{Scene, VehicleScene, WeatherScene};

/// Tracks and roads are given this far around the camera, metres, and gathered anew when it has gone so far.
const REACH: f64 = 380.0;
const MOVED: f64 = 60.0;
/// A bent track is given in pieces of this length, metres.
const PIECE: f64 = 8.0;
/// Half of the width of a track of 1435 mm which is kept clear, metres.
const TRACK: f32 = 1.3;
/// The most pieces.
const MOST: usize = 40_000;
/// Marks are made this near, metres.
const MARKS: f64 = 60.0;
/// The length of a step and of a sole, metres; how far a foot is beside the middle, and half of its width.
const STEP: f64 = 0.72;
const SOLE: f64 = 0.24;
const ASIDE: f64 = 0.09;
const HALF_SOLE: f32 = 0.05;
/// Half of the width of a tyre, metres.
const HALF_TYRE: f32 = 0.11;
/// Who gets farther than this in a picture was put there, metres.
const JUMP: f64 = 4.0;
/// Puddles dry up in so many seconds after a rain, in the mean.
const DRYING: f32 = 3.0 * 3600.0;
/// They fill in so many seconds of a rain.
const FILLING: f32 = 300.0;

/// Somebody or something which leaves marks.
#[derive(Clone, Copy, Debug)]
struct Track {
    place: DVec3,
    /// The next step is that of the left foot.
    left: bool,
    seen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Who {
    Player,
    Person(WalkerId),
    /// A wheel of a road vehicle.
    Wheel(VehicleId, u8),
}

/// What lies on the ground, from picture to picture.
#[derive(Debug, Default)]
pub struct Ground {
    ways: Arc<Vec<Way>>,
    /// The place the ways were gathered for, or are being gathered.
    around: Option<DVec3>,
    version: u64,
    tracks: HashMap<Who, Track>,
    marks: Vec<Mark>,
    /// How full the puddles are, 0 to 1.
    standing: Option<f32>,
}

/// Whether a vehicle rolls on tyres now.
fn is_on_road(vehicle: &VehicleScene) -> bool {
    matches!(
        vehicle.kind.def.fiz.body.category,
        Category::Road | Category::Unimog
    )
}

/// Gathers the tracks and roads around a place, on any thread.
pub fn ways_around(content: &Content, place: DVec3) -> Vec<Way> {
    ways_of(&content.network, place)
}

fn ways_of(network: &Network, place: DVec3) -> Vec<Way> {
    let mut ways = Vec::new();
    for id in network.near(place, REACH) {
        let Some(track) = network.track(id).filter(|track| track.look.is_some()) else {
            continue;
        };
        let (kind, half_width) = match track.way {
            TrackWay::Rail => (WayKind::Rails, TRACK.max(track.width * 0.5 + 0.55)),
            TrackWay::Road => (WayKind::Road, track.width * 0.5),
            TrackWay::Water => continue,
        };
        if !(half_width > 0.1 && half_width < 60.0) {
            continue;
        }
        for path in &track.paths {
            let length = path.length();
            let pieces = if path.tightest_radius() == 0.0 {
                // straight in the plan, but it may go up and down
                (length / 50.0).ceil()
            } else {
                (length / PIECE).ceil()
            };
            let pieces = pieces.clamp(1.0, 400.0) as u32;
            let point = |number: u32| path.point_at(length * f64::from(number) / f64::from(pieces));
            for number in 0..pieces {
                let (from, to) = (point(number), point(number + 1));
                let near = |end: DVec3| (end.x - place.x).abs().max((end.z - place.z).abs()) < REACH;
                if !(from.is_finite() && to.is_finite() && (near(from) || near(to))) {
                    continue;
                }
                ways.push(Way {
                    from,
                    to,
                    half_width,
                    kind,
                    snow: None,
                });
            }
            if ways.len() > MOST {
                return ways;
            }
        }
    }
    ways
}

impl Ground {
    /// Goes on to a scene. True: the ways around the camera have to be gathered, see [`ways_around`].
    pub(super) fn update(&mut self, round: &Round<'_>) -> bool {
        let weather = &round.scene.weather;
        self.fill_puddles(weather, round.dt);
        self.marks.clear();
        if weather.air.snow.depth > 0.0 {
            self.follow(round.scene, round.eye);
        } else {
            self.tracks.clear();
        }
        let lies =
            weather.air.snow.depth > 0.0 || self.standing.unwrap_or(0.0) > 0.0 || weather.air.ice > 0.0;
        let far = self
            .around
            .is_none_or(|around| around.distance(round.eye) > MOVED);
        if lies && far {
            self.around = Some(round.eye);
        }
        lies && far
    }

    /// The ways which were asked for.
    pub fn set_ways(&mut self, ways: Vec<Way>) {
        self.ways = Arc::new(ways);
        self.version += 1;
    }

    fn fill_puddles(&mut self, weather: &WeatherScene, dt: f32) {
        let film = weather.air.water;
        let standing = self.standing.get_or_insert(film);
        if weather.rain > 0.0 {
            let gain = weather.rain * dt / FILLING;
            *standing = (*standing + gain).min(film.max(*standing)).min(1.0);
        } else {
            *standing *= (-dt / DRYING).exp();
            if *standing < 0.01 {
                *standing = 0.0;
            }
        }
    }

    fn follow(&mut self, scene: &Scene, eye: DVec3) {
        for track in self.tracks.values_mut() {
            track.seen = false;
        }
        let player = scene.player.filter(|player| player.frame == Frame::World);
        if let Some(player) = player {
            self.step(Who::Player, player.feet, eye);
        }
        let people = scene
            .people
            .iter()
            .filter(|person| person.state.frame == Frame::World);
        for person in people {
            self.step(Who::Person(person.id), person.state.position, eye);
        }
        for vehicle in &scene.vehicles {
            let pose = vehicle.motion.pose;
            if !is_on_road(vehicle) || pose.position.distance(eye) > MARKS {
                continue;
            }
            let (across, along) = (
                vehicle.kind.cross().0 * 0.5 - 0.25,
                vehicle.kind.axle_distance() * 0.5,
            );
            let corners = [
                (across, along),
                (-across, along),
                (across, -along),
                (-across, -along),
            ];
            for (number, (x, z)) in (0..).zip(corners) {
                self.roll(
                    Who::Wheel(vehicle.id, number),
                    pose.to_parent(DVec3::new(x, 0.0, z)),
                );
            }
        }
        self.tracks.retain(|_, track| track.seen);
    }

    /// Somebody goes on foot: a mark for each step.
    fn step(&mut self, who: Who, feet: DVec3, eye: DVec3) {
        if feet.distance(eye) > MARKS || !feet.is_finite() {
            return;
        }
        let track = self.tracks.entry(who).or_insert(Track {
            place: feet,
            left: true,
            seen: true,
        });
        track.seen = true;
        let way = feet - track.place;
        let gone = way.length();
        if gone > JUMP {
            track.place = feet;
            return;
        }
        if gone < STEP {
            return;
        }
        let ahead = way / gone;
        // left is to the west of who goes north
        let aside = DVec3::Y.cross(ahead).normalize_or_zero() * if track.left { ASIDE } else { -ASIDE };
        self.marks.push(Mark {
            from: feet + aside - ahead * SOLE * 0.5,
            to: feet + aside + ahead * SOLE * 0.5,
            half_width: HALF_SOLE,
            kind: if track.left {
                MarkKind::LeftFoot
            } else {
                MarkKind::RightFoot
            },
        });
        (track.place, track.left) = (feet, !track.left);
    }

    /// A tyre rolls: a stroke from where it was.
    fn roll(&mut self, who: Who, place: DVec3) {
        let track = self.tracks.entry(who).or_insert(Track {
            place,
            left: true,
            seen: true,
        });
        track.seen = true;
        let gone = place.distance(track.place);
        if gone < 0.1 {
            return;
        }
        if gone < JUMP {
            self.marks.push(Mark {
                from: track.place,
                to: place,
                half_width: HALF_TYRE,
                kind: MarkKind::Tyre,
            });
        }
        track.place = place;
    }

    /// The input of the renderer. Nothing while neither snow nor water lies: the renderer rests then.
    pub fn input(&self, weather: &WeatherScene) -> GroundInput<'_> {
        let air = &weather.air;
        let snow = &air.snow;
        let standing = self.standing.unwrap_or(air.water);
        let lakes = Lakes {
            ice: ice_on_lakes(weather),
            waves: None,
        };
        if snow.depth <= 0.0 && air.water <= 0.0 && air.ice <= 0.0 && standing <= 0.0 && snow.plaster <= 0.0 {
            return GroundInput {
                lakes,
                ..GroundInput::default()
            };
        }
        GroundInput {
            snow: Some(Snow {
                depth: snow.depth,
                fresh: snow.fresh,
                wetness: snow.wetness,
                drift: snow.drift,
                drift_wind: snow.drift_wind,
                blowing: snow.blowing,
                plaster: snow.plaster,
                plaster_wind: snow.plaster_wind,
                brought: snow.brought,
            }),
            water: Some(SurfaceWater {
                film: air.water,
                standing: Some(standing),
                ice: air.ice,
            }),
            lakes,
            ways: &self.ways,
            version: self.version,
            marks: &self.marks,
        }
    }
}

/// How far lakes are frozen. The weather knows no temperature of the water, so it goes by that of the air in winter: from -2 degrees on
/// at the banks, whole at -10.
fn ice_on_lakes(weather: &WeatherScene) -> f32 {
    if weather.season != Season::Winter {
        return 0.0;
    }
    ((-2.0 - weather.temperature) / 8.0).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_walks_leaves_a_mark_of_each_foot() {
        let mut ground = Ground::default();
        for number in 0..=20 {
            let feet = DVec3::new(0.0, 0.0, f64::from(number) * 0.2);
            ground.step(Who::Player, feet, DVec3::ZERO);
        }
        let kinds: Vec<MarkKind> = ground.marks.iter().map(|mark| mark.kind).collect();
        let [left, right] = [MarkKind::LeftFoot, MarkKind::RightFoot];
        assert_eq!(kinds, [left, right, left, right, left]);
        // x is to the left of who goes along z
        assert!(ground.marks[0].from.x > 0.0 && ground.marks[1].from.x < 0.0);
        assert!(ground.marks[0].to.z > ground.marks[0].from.z);
        ground.marks.clear();
        ground.step(Who::Player, DVec3::new(30.0, 0.0, 0.0), DVec3::ZERO);
        assert!(ground.marks.is_empty(), "nobody jumps so far");
    }

    #[test]
    fn a_tyre_draws_one_line() {
        let mut ground = Ground::default();
        let who = Who::Wheel(VehicleId(1), 0);
        for number in 0..5 {
            ground.roll(who, DVec3::new(f64::from(number) * 0.5, 0.0, 0.0));
        }
        assert_eq!(ground.marks.len(), 4);
        assert!(ground.marks.windows(2).all(|two| two[0].to == two[1].from));
    }

    #[test]
    fn puddles_outlast_the_rain() {
        let mut ground = Ground::default();
        let mut weather = WeatherScene::default();
        ground.fill_puddles(&weather, 1.0);
        assert_eq!(ground.standing, Some(0.0));
        (weather.rain, weather.air.water) = (0.8, 0.9);
        for _ in 0..1000 {
            ground.fill_puddles(&weather, 1.0);
        }
        assert_eq!(ground.standing, Some(0.9));
        (weather.rain, weather.air.water) = (0.0, 0.0);
        ground.fill_puddles(&weather, 3600.0);
        let left = ground.standing.unwrap_or_default();
        assert!(left > 0.5 && left < 0.75, "{left}");
        ground.fill_puddles(&weather, 100_000.0);
        assert_eq!(ground.standing, Some(0.0));
        let input = ground.input(&weather);
        assert!(input.snow.is_none() && input.water.is_none());
    }

    #[test]
    fn lakes_freeze_in_winter_only() {
        let mut weather = WeatherScene {
            temperature: -12.0,
            season: Season::Winter,
            ..WeatherScene::default()
        };
        assert_eq!(ice_on_lakes(&weather), 1.0);
        weather.season = Season::Spring;
        assert_eq!(ice_on_lakes(&weather), 0.0);
    }
}
