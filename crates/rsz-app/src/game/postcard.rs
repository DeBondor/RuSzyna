// SPDX-License-Identifier: MPL-2.0
//! Postcards: one picture of the player's train in its scenery, taken from outside when a drive begins, for the lists of the launcher.
//!
//! It is made behind the loading screen, a small piece in each frame, once the surroundings are there. The camera tries places beside the head of
//! the train; what is before the train there is read from the depth of a small picture, so that no tree and no wall is missed. Without a good
//! place there is no postcard, and whatever goes wrong only ends it: the game begins all the same.

use std::time::{Duration, Instant};

use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_core::math;
use rsz_launcher_core::run::SafeMode;
use rsz_render::Renderer;
use rsz_render::capture::{CaptureError, Offscreen, read_texture};
use rsz_texture::Image;
use rsz_vehicle_def::fiz::Category;

use super::Game;
use crate::camera::{Bookmark, CameraMan, train_of};
use crate::play::Play;
use crate::stage::sky;
use crate::world::scene::{Scene, VehicleScene};

/// Its size, pixels.
const SIZE: (u32, u32) = (1920, 1080);
/// The size of the pictures a place is judged by.
const SMALL: (u32, u32) = (256, 144);
/// All of it takes no longer, or it is given up.
const LONGEST: Duration = Duration::from_millis(3500);
/// The good picture waits so long for textures.
const PATIENCE: Duration = Duration::from_millis(1800);
/// Frames drawn at least, for the exposure and the smooth edges, which come from more than one of them.
const FRAMES: u32 = 14;
/// The time which passes between them, seconds.
const STEP: f64 = 1.0 / 60.0;
/// Where the head of the train is seen from: metres ahead of it, to its side, and over the rail. The best ones first.
const SPOTS: [[f64; 3]; 8] = [
    [15.0, 9.0, 1.9],
    [19.0, 7.5, 1.8],
    [12.0, 12.0, 2.2],
    [24.0, 11.0, 3.2],
    [10.0, 16.0, 3.0],
    [26.0, 9.0, 2.4],
    [10.0, 7.0, 1.9],
    [30.0, 6.5, 2.2],
];
/// A place where so much of the train is seen is taken at once, and one with less than the second share never.
const GOOD: f64 = 0.94;
const LEAST: f64 = 0.62;
/// A train is looked at along so much of its length, metres.
const ALONG: f64 = 110.0;
/// Things nearer than this are in the way, metres, when they cover more than this share of the picture. A wire before the lens is one.
const TOO_NEAR: f32 = 4.5;
const COVERED: f64 = 0.012;
/// Eyes are no higher over the rail, metres: from there on they are among the wires.
const HIGHEST: f64 = 4.5;
/// A person on foot finds their train so far away, metres.
const NEAR: f64 = 150.0;
/// A train darker than this on average is one nobody sees, of 255, however bright the lamps around it are.
const DARKEST: f64 = 28.0;

/// A vehicle of the train as a box, seen from the way the train looks.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Body {
    /// The middle of its end, at the height of the rails.
    end: DVec3,
    /// Out of that end.
    ahead: DVec3,
    /// Metres.
    length: f64,
    width: f64,
    height: f64,
}

impl Body {
    /// `outward`: about where its end is wanted.
    fn of(vehicle: &VehicleScene, outward: DVec3) -> Self {
        let pose = vehicle.motion.pose;
        let front = pose.rotation * DVec3::Z;
        let ahead = if front.dot(outward) < 0.0 { -front } else { front };
        let (width, height) = vehicle.kind.cross();
        let length = vehicle.kind.length();
        Self {
            end: pose.position + ahead * length * 0.5,
            ahead,
            length,
            width,
            height,
        }
    }

    /// A place on its side: metres back from the end, and up.
    fn at(&self, side: DVec3, back: f64, up: f64) -> DVec3 {
        self.end - self.ahead * back + side * self.width * 0.5 + DVec3::Y * up
    }
}

/// A place for the camera.
#[derive(Clone, Debug, PartialEq)]
struct Spot {
    eye: Bookmark,
    /// From the foot of the picture to its top, radians.
    fov: f32,
    /// Places of the train which should be seen, and how much each counts.
    wanted: Vec<(DVec3, f64)>,
}

fn yaw_of(way: DVec3) -> f64 {
    math::atan2(way.x, way.z)
}

/// Looks from a place along the train: the head on one third of the picture, the rest of it going away to the other.
fn spot(bodies: &[Body], tail: DVec3, eye: DVec3, side: DVec3) -> Option<Spot> {
    let head = bodies.first()?;
    let flat = |place: DVec3| ((place - eye) * DVec3::new(1.0, 0.0, 1.0)).try_normalize();
    let near = head.end + side * head.width * 0.5;
    let (to_head, to_tail) = (flat(near)?, flat(tail)?);
    let middle = (to_head + to_tail).try_normalize()?;
    let wide = math::acos(to_head.dot(to_tail).clamp(-1.0, 1.0)) / 0.66;
    let away = (near - eye).length().max(1.0);
    let up = |height: f64| math::atan2(head.end.y + height - eye.y, away);
    let (foot, top) = (up(0.0), up(head.height));
    // so high that there is ground before the train and sky over it
    let high = (top - foot) * 1.75;
    let aspect = f64::from(SIZE.0) / f64::from(SIZE.1);
    let of_width = 2.0 * math::atan(math::tan(wide.min(1.2) * 0.5) / aspect);
    let fov = of_width.max(high).clamp(0.34, 0.66);
    let mut wanted = Vec::new();
    for (body, weight) in bodies.iter().zip([1.0, 0.35]) {
        // its face is what a train is known by: a sign before the end spoils more than one before the middle
        for (back, part) in [(0.02, 3.0), (0.25, 2.0), (0.5, 1.0), (0.75, 0.8), (0.98, 0.6)] {
            for up in [0.35, 0.6, 0.85] {
                wanted.push((body.at(side, back * body.length, up * body.height), weight * part));
            }
        }
    }
    for across in [-0.35, 0.0, 0.35] {
        let place = head.end + side * across * head.width;
        wanted.extend([0.35, 0.6].map(|up| (place + DVec3::Y * up * head.height, 3.0)));
    }
    Some(Spot {
        eye: Bookmark {
            position: eye,
            yaw: yaw_of(middle),
            pitch: (foot + top) * 0.5 + 0.1 * fov,
        },
        fov: fov as f32,
        wanted,
    })
}

/// The places to try, the best ones first. `sun` is the way to it, `floor` the height of the ground under a place.
fn spots(bodies: &[Body], tail: DVec3, sun: DVec3, floor: impl Fn(DVec3) -> Option<f64>) -> Vec<Spot> {
    let Some(head) = bodies.first() else {
        return Vec::new();
    };
    let left = DVec3::Y.cross(head.ahead).normalize_or(DVec3::X);
    // the side the sun is on
    let bright = if left.dot(sun) < 0.0 { -left } else { left };
    let places = SPOTS
        .iter()
        .flat_map(|place| [bright, -bright].map(|side| (*place, side)));
    let eye = |([ahead, aside, up], side): ([f64; 3], DVec3)| {
        let rail = head.end.y;
        let mut eye = head.end + head.ahead * ahead + side * aside;
        eye.y = rail + up;
        let ground = floor(DVec3::new(eye.x, rail + 1.0, eye.z));
        // eyes are over the ground, and on a high bank nobody sees the wheels
        eye.y = eye.y.max(ground.unwrap_or(rail) + 1.6);
        (eye.y < rail + HIGHEST).then_some((eye, side))
    };
    let eyes = places.filter_map(eye);
    eyes.filter_map(|(eye, side)| spot(bodies, tail, eye, side))
        .collect()
}

fn is_on_rails(category: Category) -> bool {
    matches!(category, Category::Train | Category::Unknown)
}

/// The player's train: the vehicle at its head and the one behind, and where it ends. The head is where the player looks.
fn train_in(scene: &Scene) -> Option<(Vec<Body>, DVec3)> {
    let player = scene.player?;
    let own = match player.frame {
        Frame::Vehicle(id) => scene.vehicle(id)?,
        _ => {
            let feet = scene.pose(player.frame)?.to_parent(player.feet);
            let away = |vehicle: &&VehicleScene| vehicle.motion.pose.position.distance(feet);
            // a car in the street is nobody's train
            let on_rails =
                (scene.vehicles.iter()).filter(|vehicle| is_on_rails(vehicle.kind.def.fiz.body.category));
            let nearest = on_rails.min_by(|a, b| away(a).total_cmp(&away(b)))?;
            Some(nearest).filter(|nearest| away(nearest) < NEAR)?
        }
    };
    let pose = own.motion.pose;
    let looks_back = player.frame != Frame::World && (player.eyes.rotation * DVec3::Z).z < 0.0;
    let ahead = pose.rotation * if looks_back { DVec3::NEG_Z } else { DVec3::Z };
    let mut train: Vec<&VehicleScene> = (train_of(scene, own.id).iter())
        .filter_map(|id| scene.vehicle(*id))
        .collect();
    let along = |vehicle: &VehicleScene| (vehicle.motion.pose.position - pose.position).dot(ahead);
    if along(train.first()?) < along(train.last()?) {
        train.reverse();
    }
    let mut outward = ahead;
    let mut bodies: Vec<Body> = Vec::new();
    for vehicle in &train {
        // a train may stand in a curve
        let body = Body::of(vehicle, outward);
        outward = body.ahead;
        bodies.push(body);
    }
    let mut left = ALONG;
    let mut tail = bodies.first()?.end;
    for body in &bodies {
        let length = body.length.min(left);
        tail = body.end - body.ahead * length;
        left -= length;
        if left <= 0.0 {
            break;
        }
    }
    bodies.truncate(2);
    Some((bodies, tail))
}

/// Where a place in the frame of a camera is in a picture: column, row, and metres along the way it looks. None: not in it.
fn pixel(own: DVec3, fov: f32, size: (usize, usize)) -> Option<(usize, usize, f64)> {
    let half = f64::from((fov * 0.5).tan());
    let (width, height) = (size.0 as f64, size.1 as f64);
    let ahead = -own.z;
    if ahead < 0.5 {
        return None;
    }
    let x = (own.x / (ahead * half) * height + width) * 0.5;
    let y = (height - own.y / (ahead * half) * height) * 0.5;
    let is_in = (0.0..width).contains(&x) && (0.0..height).contains(&y);
    is_in.then_some((x as usize, y as usize, ahead))
}

/// How much of what is wanted is seen, 0 to 1. `away` tells how far the thing in a pixel is, metres along the way the camera looks; `to_camera`
/// brings a place into the frame of the camera.
fn seen(spot: &Spot, size: (usize, usize), away: &[f32], to_camera: impl Fn(DVec3) -> DVec3) -> f64 {
    let near = away.iter().filter(|away| **away < TOO_NEAR).count();
    if near as f64 > away.len() as f64 * COVERED {
        return 0.0;
    }
    let is_seen = |place: DVec3| {
        let Some((x, y, ahead)) = pixel(to_camera(place), spot.fov, size) else {
            return false;
        };
        // a body is narrower than its box, and far behind it is something else, seen where no vehicle is
        let there = away.get(y * size.0 + x).copied();
        there.is_some_and(|there| (ahead - 1.0..ahead + 6.0).contains(&f64::from(there)))
    };
    let whole: f64 = spot.wanted.iter().map(|(_, weight)| weight).sum();
    let found = spot.wanted.iter().filter(|(place, _)| is_seen(*place));
    found.map(|(_, weight)| weight).sum::<f64>() / whole.max(1e-6)
}

/// How bright the train is in its picture: the mean of the brightest colour where it is, of 255.
fn brightness(spot: &Spot, image: &Image, to_camera: impl Fn(DVec3) -> DVec3) -> f64 {
    let size = (image.width as usize, image.height as usize);
    let pixels = image.rgba.as_chunks::<4>().0;
    // a few points around each place, since a single one may be a rivet or a lamp
    let around = |(x, y, _): (usize, usize, f64)| {
        (0..25).filter_map(move |at| {
            let (x, y) = ((x + at % 5 * 3).checked_sub(6)?, (y + at / 5 * 3).checked_sub(6)?);
            let pixel = pixels.get(y * size.0 + x).filter(|_| x < size.0)?;
            Some(f64::from(pixel[0].max(pixel[1]).max(pixel[2])))
        })
    };
    let places = (spot.wanted.iter()).filter_map(|(place, _)| pixel(to_camera(*place), spot.fov, size));
    let (sum, count) = places
        .flat_map(around)
        .fold((0.0, 0_u32), |(sum, count), light| (sum + light, count + 1));
    sum / f64::from(count.max(1))
}

enum Stage {
    Wanted,
    Looks {
        spots: Vec<Spot>,
        at: usize,
        best: Option<(f64, usize)>,
        target: Offscreen,
    },
    Draws {
        spot: Box<Spot>,
        target: Offscreen,
        frames: u32,
        begun: Instant,
    },
    /// The camera is back where it was, and what is seen from there is drawn again.
    Settles(Option<Image>),
    Over,
}

/// What became of it in this frame.
#[derive(Debug)]
enum Step {
    /// It goes on: the loading screen stays.
    GoesOn,
    /// It is over, with the picture if there is one. Told once.
    Done(Option<Image>),
    /// It was over before.
    Over,
}

/// The postcard of a drive which begins.
pub struct Postcard {
    stage: Stage,
    begun: Option<Instant>,
    /// The camera of the player, for as long as it is another one.
    own: Option<CameraMan>,
}

impl Default for Postcard {
    /// None is wanted.
    fn default() -> Self {
        Self {
            stage: Stage::Over,
            begun: None,
            own: None,
        }
    }
}

impl Postcard {
    /// One which is taken as soon as the surroundings are there.
    fn wanted() -> Self {
        Self {
            stage: Stage::Wanted,
            ..Self::default()
        }
    }

    /// It is being taken: the world isn't drawn for the window meanwhile.
    pub fn is_taken(&self) -> bool {
        self.begun.is_some() && !matches!(self.stage, Stage::Over)
    }

    /// Does the next small piece. The play was brought up to this frame before.
    fn go_on(&mut self, play: &mut Play, renderer: &mut Renderer) -> Step {
        if matches!(self.stage, Stage::Over) {
            return Step::Over;
        }
        let begun = *self.begun.get_or_insert_with(Instant::now);
        let stage = std::mem::replace(&mut self.stage, Stage::Over);
        let next = match stage {
            // what isn't there by now wouldn't be there soon
            Stage::Wanted | Stage::Looks { .. } | Stage::Draws { .. } if begun.elapsed() > LONGEST => {
                tracing::info!("no postcard: it takes too long");
                Stage::Settles(None)
            }
            stage => self.next(stage, play, renderer).unwrap_or_else(|error| {
                tracing::warn!("no postcard: {error}");
                Stage::Settles(None)
            }),
        };
        if let Stage::Settles(image) = next {
            if let Some(own) = self.own.take() {
                // one frame more, so that the first one of the game isn't of another place
                play.set_camera(own);
                play.leaves_me_out = false;
                self.stage = Stage::Settles(image);
                return Step::GoesOn;
            }
            tracing::debug!(
                "the postcard took {:.0} ms",
                begun.elapsed().as_secs_f64() * 1000.0
            );
            return Step::Done(image);
        }
        self.stage = next;
        Step::GoesOn
    }

    fn next(
        &mut self,
        stage: Stage,
        play: &mut Play,
        renderer: &mut Renderer,
    ) -> Result<Stage, CaptureError> {
        let gpu = renderer.gpu.clone();
        Ok(match stage {
            Stage::Wanted => {
                let scene = play.scene();
                let sun = sky::sky(&scene.weather).bodies().sun.direction.as_dvec3();
                let stage = &play.stage;
                let found = train_in(scene)
                    .map(|(bodies, tail)| spots(&bodies, tail, sun, |place| stage.floor_height(place)))
                    .unwrap_or_default();
                let Some(first) = found.first() else {
                    tracing::info!("no postcard: there is no train near the player");
                    return Ok(Stage::Settles(None));
                };
                self.own = Some(play.camera.clone());
                // somebody on foot would stand beside the train and look at nothing
                play.leaves_me_out = true;
                play.look_from(first.eye);
                Stage::Looks {
                    spots: found,
                    at: 0,
                    best: None,
                    target: Offscreen::new(&gpu, SMALL.0, SMALL.1),
                }
            }
            Stage::Looks {
                mut spots,
                mut at,
                mut best,
                target,
            } => {
                if let Some(spot) = spots.get(at) {
                    let share = judge(play, renderer, spot, &target)?;
                    if best.is_none_or(|(known, _)| share > known + 0.02) {
                        best = Some((share, at));
                    }
                }
                at += 1;
                let is_good = best.is_some_and(|(share, _)| share >= GOOD);
                if let Some(next) = spots.get(at).filter(|_| !is_good) {
                    play.look_from(next.eye);
                    return Ok(Stage::Looks {
                        spots,
                        at,
                        best,
                        target,
                    });
                }
                let Some((_, place)) = best.filter(|(share, _)| *share >= LEAST) else {
                    tracing::info!("no postcard: the train is seen well from nowhere ({best:?})");
                    return Ok(Stage::Settles(None));
                };
                let spot = spots.swap_remove(place);
                tracing::debug!("the postcard is taken from {:?}, {best:?}", spot.eye);
                play.look_from(spot.eye);
                Stage::Draws {
                    spot: Box::new(spot),
                    target: Offscreen::new(&gpu, SIZE.0, SIZE.1),
                    frames: 0,
                    begun: Instant::now(),
                }
            }
            Stage::Draws {
                spot,
                target,
                mut frames,
                begun,
            } => {
                play.draw(renderer, &target.target(), spot.fov, None, STEP);
                frames += 1;
                let waits = renderer.resources.holdings().busy || play.stage.progress().1 > 0;
                if frames < FRAMES || (waits && begun.elapsed() < PATIENCE) {
                    return Ok(Stage::Draws {
                        spot,
                        target,
                        frames,
                        begun,
                    });
                }
                let image = renderer.read(&target)?;
                let shot = *play.shot();
                let back = shot.rotation.inverse();
                let light = brightness(&spot, &image, |place| back * (place - shot.position));
                tracing::debug!("the train on the postcard is {light:.1} bright");
                if light < DARKEST {
                    tracing::info!("no postcard: the train is too dark ({light:.1})");
                    return Ok(Stage::Settles(None));
                }
                Stage::Settles(Some(image))
            }
            stage @ (Stage::Settles(_) | Stage::Over) => stage,
        })
    }
}

impl Game {
    /// Has a picture of the player's train taken for the launcher whenever a drive begins. It needs a cache to go to.
    pub fn take_postcards(&mut self) {
        self.takes_postcards = true;
    }

    /// The postcard of a drive which was just loaded.
    pub(super) fn new_postcard(&self) -> Postcard {
        let is_safe = self.setup.safe_mode != SafeMode::Off;
        if self.takes_postcards && self.setup.cache.is_some() && !is_safe {
            Postcard::wanted()
        } else {
            Postcard::default()
        }
    }

    /// Goes on with the postcard. True while the loading screen has to stay for it.
    pub(super) fn waits_for_postcard(&mut self, play: &mut Play) -> bool {
        match self.postcard.go_on(play, &mut self.renderer) {
            Step::GoesOn => return true,
            Step::Over | Step::Done(None) => {}
            Step::Done(Some(image)) => {
                if let Some(cache) = self.setup.cache.clone() {
                    let scenery = play.stage.content().scenery.clone();
                    self.saving.extend(save(cache, scenery, image));
                }
            }
        }
        false
    }
}

/// Draws a small picture from a place and tells how much of the train is seen in it.
fn judge(
    play: &mut Play,
    renderer: &mut Renderer,
    spot: &Spot,
    target: &Offscreen,
) -> Result<f64, CaptureError> {
    play.draw(renderer, &target.target(), spot.fov, None, STEP);
    renderer.settle();
    let shot = *play.shot();
    let pictures = renderer.pictures().ok_or(CaptureError::Mapping)?;
    let depth = pictures.depth.texture();
    let size = (depth.width() as usize, depth.height() as usize);
    let bytes = read_texture(&renderer.gpu, depth, 4)?;
    // the depth is the nearest distance by the distance
    let near = if shot.inside.is_some() {
        Play::NEAREST.0
    } else {
        Play::NEAREST.1
    };
    let away: Vec<f32> = (bytes.as_chunks::<4>().0.iter())
        .map(|bytes| near / f32::from_le_bytes(*bytes).max(1e-9))
        .collect();
    let back = shot.rotation.inverse();
    Ok(seen(spot, size, &away, |place| back * (place - shot.position)))
}

/// Saves the picture of a scenery on a thread of its own. Nothing comes of it when that fails.
fn save(cache: rsz_vfs::UserDir, scenery: String, image: Image) -> Option<std::thread::JoinHandle<()>> {
    let work = move || {
        let saved = image.to_png().map_err(|error| error.to_string()).and_then(|png| {
            rsz_launcher_core::portraits::postcards::keep(&cache, &scenery, &png)
                .map_err(|failure| failure.to_string())
        });
        match saved {
            Ok(path) => tracing::info!("the postcard of {scenery} is {}", path.display()),
            Err(reason) => tracing::warn!("the postcard of {scenery} isn't saved: {reason}"),
        }
    };
    (std::thread::Builder::new()
        .name("rsz-postcard".into())
        .spawn(work))
    .map_err(|error| tracing::warn!(%error, "no thread for the postcard"))
    .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two vehicles on a straight line to the south, their end at the origin, looking north.
    fn train() -> (Vec<Body>, DVec3) {
        let body = |end: f64| Body {
            end: DVec3::new(0.0, 100.0, end),
            ahead: DVec3::Z,
            length: 16.0,
            width: 3.0,
            height: 4.4,
        };
        (vec![body(0.0), body(-16.0)], DVec3::new(0.0, 100.0, -32.0))
    }

    /// Into the frame of the camera of a spot, by hand: a person looks along +z with +x to the left.
    fn to_camera(spot: &Spot, place: DVec3) -> DVec3 {
        let way = place - spot.eye.position;
        let (sin, cos) = (math::sin(spot.eye.yaw), math::cos(spot.eye.yaw));
        let (ahead, left) = (way.x * sin + way.z * cos, way.x * cos - way.z * sin);
        let (up, down) = (math::cos(spot.eye.pitch), math::sin(spot.eye.pitch));
        DVec3::new(-left, way.y * up - ahead * down, -(ahead * up + way.y * down))
    }

    #[test]
    fn the_train_is_in_every_picture() {
        let (bodies, tail) = train();
        let all = spots(&bodies, tail, DVec3::new(-1.0, 1.0, 0.0), |_| Some(99.4));
        assert_eq!(all.len(), 16);
        for spot in &all {
            let half = f64::from((spot.fov * 0.5).tan());
            for (place, _) in &spot.wanted {
                let own = to_camera(spot, *place);
                let (x, y) = (own.x / -own.z / half, own.y / -own.z / half);
                assert!(own.z < -5.0, "{spot:?}");
                assert!(x.abs() < 1.7 && y.abs() < 0.95, "{x} {y} {spot:?}");
            }
            assert!(spot.eye.position.y > 101.0);
        }
        // the sun is in the east, so the first look is from there
        assert!(all[0].eye.position.x < 0.0 && all[1].eye.position.x > 0.0);
    }

    #[test]
    fn a_camera_is_neither_under_the_ground_nor_on_a_mountain() {
        let (bodies, tail) = train();
        let bank = spots(&bodies, tail, DVec3::X, |_| Some(102.0));
        assert_eq!(bank.len(), 16);
        assert!(bank.iter().all(|spot| spot.eye.position.y >= 103.6));
        assert!(spots(&bodies, tail, DVec3::X, |_| Some(103.0)).is_empty());
        assert!(spots(&bodies, tail, DVec3::X, |_| Some(120.0)).is_empty());
        assert!(spots(&[], tail, DVec3::X, |_| None).is_empty());
    }

    #[test]
    fn what_is_before_the_train_counts() {
        let (bodies, tail) = train();
        let spot = &spots(&bodies, tail, DVec3::X, |_| None)[0];
        let size = (160, 90);
        let half = f64::from((spot.fov * 0.5).tan());
        // a picture in which the train is where it should be, with a thing in some columns
        let picture = |things: std::ops::Range<usize>, thing: f32| {
            let mut away = vec![1e6_f32; size.0 * size.1];
            for (place, _) in &spot.wanted {
                let own = to_camera(spot, *place);
                let x = (own.x / (-own.z * half) * 90.0 + 160.0) * 0.5;
                let y = (90.0 - own.y / (-own.z * half) * 90.0) * 0.5;
                away[y as usize * size.0 + x as usize] = -own.z as f32 + 0.3;
            }
            for row in away.chunks_mut(size.0) {
                row[things.clone()].fill(thing);
            }
            away
        };
        let judged = |away: &[f32]| seen(spot, size, away, |place| to_camera(spot, place));
        let free = judged(&picture(0..0, 0.0));
        assert!(free > 0.9, "{free}");
        let hidden = judged(&picture(0..160, 8.0));
        assert!(hidden < 1e-9, "{hidden}");
        let half_hidden = judged(&picture(0..80, 8.0));
        assert!(half_hidden > 0.05 && half_hidden < free, "{half_hidden}");
        // a branch before the lens, and a place without any train
        assert_eq!(judged(&picture(0..10, 1.0)), 0.0);
        assert_eq!(judged(&vec![1e6; size.0 * size.1]), 0.0);
        assert_eq!(judged(&[]), 0.0);
    }

    #[test]
    fn a_train_in_the_night_is_dark_whatever_shines_beside_it() {
        let (bodies, tail) = train();
        let spot = &spots(&bodies, tail, DVec3::X, |_| None)[0];
        let (width, height) = (320_usize, 180_usize);
        let judged = |train: u8, beside: u8| {
            let mut rgba = [beside, 0, 0, 255].repeat(width * height);
            for (place, _) in &spot.wanted {
                let found = pixel(to_camera(spot, *place), spot.fov, (width, height));
                let (x, y, _) = found.expect("the train is in the picture");
                for at in 0..13 * 13 {
                    let (x, y) = ((x + at % 13).max(6) - 6, (y + at / 13).max(6) - 6);
                    if x < width && y < height {
                        rgba[(y * width + x) * 4 + 1] = train;
                        rgba[(y * width + x) * 4] = 0;
                    }
                }
            }
            let image = Image {
                width: width as u32,
                height: height as u32,
                rgba,
            };
            brightness(spot, &image, |place| to_camera(spot, place))
        };
        assert_eq!(judged(200, 0), 200.0);
        assert!(judged(5, 255) < DARKEST);
        let nothing = Image {
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
        assert_eq!(brightness(spot, &nothing, |place| to_camera(spot, place)), 0.0);
    }

    #[test]
    fn a_car_is_no_train() {
        assert!(is_on_rails(Category::Train) && is_on_rails(Category::Unknown));
        assert!(!is_on_rails(Category::Road) && !is_on_rails(Category::Ship));
    }
}
