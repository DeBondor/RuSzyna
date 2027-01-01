// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Camera.cpp, application/consistviews.cpp, application/drivermode.cpp
//! Where the picture is taken from: the eyes of the player, behind them, free in the air, around a train or from the trackside.

pub mod bound;
pub mod click;
pub mod lean;
pub mod shake;
pub mod views;

use rsz_core::glam::{DMat3, DQuat, DVec2, DVec3};
use rsz_core::{End, Frame, Pose, VehicleId, math};

use crate::world::scene::{PlayerScene, Scene, VehicleScene, compose};
use bound::{Bound, Place};
use views::{Coupler, CouplerView, Orbit, Sight, TopDown, Trackside, TrainMotion, VehiclePose};

/// The ways of looking.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    /// From the eyes of the player.
    #[default]
    Eyes,
    /// From behind them.
    Behind,
    /// Along the train ahead, from over its first vehicle.
    Front,
    /// Along it back, from over the last one.
    Rear,
    /// Beside the wheels of the first one.
    Bogie,
    /// Around a vehicle.
    Orbit,
    /// Straight down on the train.
    Above,
    /// Beside a coupling.
    Coupling,
    /// From the trackside.
    Trackside,
    /// Free, for photos.
    Free,
}

impl View {
    /// Those the key for the view goes through. The free one has a key of its own.
    pub const ROUND: [View; 9] = [
        View::Eyes,
        View::Behind,
        View::Front,
        View::Rear,
        View::Bogie,
        View::Orbit,
        View::Above,
        View::Coupling,
        View::Trackside,
    ];

    /// The key of its name.
    pub fn key(self) -> &'static str {
        match self {
            View::Eyes => "view.eyes",
            View::Behind => "view.behind",
            View::Front => "view.front",
            View::Rear => "view.rear",
            View::Bogie => "view.bogie",
            View::Orbit => "view.orbit",
            View::Above => "view.above",
            View::Coupling => "view.coupling",
            View::Trackside => "view.trackside",
            View::Free => "view.free",
        }
    }

    /// Whether the player walks by the same keys while they look this way.
    pub fn walks(self) -> bool {
        matches!(self, View::Eyes | View::Behind)
    }
}

/// The keys and the mouse, for the views which use them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moves {
    /// To the right, up and back, -1 to 1.
    pub keys: DVec3,
    /// Held to go fast.
    pub fast: bool,
    /// How far the mouse turned the view since the last picture: radians to the left, and up.
    pub turn: DVec2,
}

/// The free camera is so fast with a key held, m/s, and so much faster with the fast one.
const FREE_SPEED: f64 = 10.0;
const FREE_FASTER: f64 = 8.0;
/// Its speed goes to the wanted one so fast, 1/s.
const FREE_INERTIA: f64 = 8.0;
/// Behind the player: so far back, metres, and so high over the feet.
const BEHIND: f64 = 3.2;
const BEHIND_HEIGHT: f64 = 1.65;
/// The magnification the zoom goes to, and how fast, 1/s.
const ZOOM: f32 = 4.5;
const ZOOM_SPEED: f32 = 15.0;
/// A notch of the wheel magnifies by this.
const ZOOM_STEP: f32 = 1.25;
/// The views of a train look for one this near, metres.
const NEAREST_TRAIN: f64 = 1500.0;

/// Where the camera is, in the world: `x` of the rotation to the right, `y` up, looking along `-z`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shot {
    /// The camera.
    pub position: DVec3,
    /// As the renderer has it.
    pub rotation: DQuat,
    /// It is inside of this vehicle.
    pub inside: Option<VehicleId>,
    /// The view the shot was made of.
    pub view: View,
    /// It goes with this vehicle, seen from outside.
    pub follows: Option<VehicleId>,
}

impl Shot {
    /// Where it looks.
    pub fn ahead(&self) -> DVec3 {
        self.rotation * DVec3::NEG_Z
    }

    /// The driver has the head out of the window of the cab (`CabWindowOpen`): from the eyes, yet outside of the vehicle they are in.
    pub fn is_at_window(&self) -> bool {
        self.view == View::Eyes && self.inside.is_none() && self.follows.is_some()
    }
}

/// A place kept for the free camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bookmark {
    /// The camera.
    pub position: DVec3,
    /// As that of a person: 0 along `+z`, growing to the left.
    pub yaw: f64,
    /// Up is positive.
    pub pitch: f64,
}

/// The camera with all it remembers of its views.
#[derive(Clone, Debug)]
pub struct CameraMan {
    view: View,
    /// The view to go back to from the free one.
    before: View,
    free: Bookmark,
    velocity: DVec3,
    /// The vehicle the views of a train go with.
    vehicle: Option<VehicleId>,
    step: i32,
    /// The views fastened to the ends of the train: ahead, back, and at the wheels.
    bound: [Bound; 3],
    orbit: Orbit,
    above: TopDown,
    coupler: CouplerView,
    coupling: Option<usize>,
    trackside: Trackside,
    zoom: f32,
    cab_shake: f64,
    /// The magnification which stays without the button.
    kept_zoom: f32,
    last: Shot,
}

fn from_person(yaw: f64, pitch: f64) -> DQuat {
    // a person looks along +z with x to the left, the camera along -z with x to the right
    rsz_walk::person::look(yaw, pitch) * DQuat::from_rotation_y(std::f64::consts::PI)
}

fn from_sight(sight: &Sight) -> DQuat {
    let back = (sight.eye - sight.target).normalize_or(DVec3::Z);
    let right = sight.up.cross(back).normalize_or(DVec3::X);
    DQuat::from_mat3(&DMat3::from_cols(right, back.cross(right), back)).normalize()
}

fn pose_of(vehicle: &VehicleScene) -> VehiclePose {
    let (width, height) = vehicle.kind.cross();
    let pose = vehicle.motion.pose;
    VehiclePose {
        position: pose.position,
        front: pose.rotation * DVec3::Z,
        length: vehicle.kind.length(),
        width,
        height,
    }
}

/// The vehicles coupled with one, from the first to the last.
pub fn train_of(scene: &Scene, of: VehicleId) -> Vec<VehicleId> {
    const LONGEST: usize = 1000;
    // to one end, and from there to the other
    let walk = |from: VehicleId, out: End| {
        let (mut all, mut end) = (vec![from], out);
        while all.len() < LONGEST {
            let last = all.last().and_then(|id| scene.vehicle(*id));
            let Some((next, facing)) = last.and_then(|vehicle| vehicle.coupled[end.index()]) else {
                break;
            };
            if all.contains(&next) || scene.vehicle(next).is_none() {
                break;
            }
            all.push(next);
            end = facing.other();
        }
        all
    };
    let mut front = walk(of, End::Front);
    front.reverse();
    front.extend(walk(of, End::Rear).into_iter().skip(1));
    front
}

impl Default for CameraMan {
    fn default() -> Self {
        Self {
            view: View::Eyes,
            before: View::Eyes,
            free: Bookmark {
                position: DVec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
            },
            velocity: DVec3::ZERO,
            vehicle: None,
            step: 0,
            bound: [Bound::default(); 3],
            orbit: Orbit::default(),
            above: TopDown::default(),
            coupler: CouplerView::default(),
            coupling: None,
            trackside: Trackside::default(),
            zoom: 1.0,
            cab_shake: 1.0,
            kept_zoom: 1.0,
            last: Shot {
                position: DVec3::ZERO,
                rotation: DQuat::IDENTITY,
                inside: None,
                view: View::Eyes,
                follows: None,
            },
        }
    }
}

impl CameraMan {
    /// How one looks now.
    pub fn view(&self) -> View {
        self.view
    }

    /// Another way of looking.
    pub fn set_view(&mut self, view: View) {
        if view == self.view {
            return;
        }
        if view == View::Free {
            self.before = self.view;
            self.free = self.here();
            self.velocity = DVec3::ZERO;
        }
        self.coupling = None;
        self.trackside = Trackside::default();
        self.step = 0;
        self.view = view;
    }

    /// The next view of those a train or the player has. Without a train near there are only the first two.
    pub fn next_view(&mut self, scene: &Scene) {
        let now = View::ROUND.iter().position(|view| *view == self.view);
        let next = now.map_or(View::Eyes, |now| View::ROUND[(now + 1) % View::ROUND.len()]);
        let has_train = self.find_vehicle(scene).is_some();
        self.set_view(if next.walks() || has_train {
            next
        } else {
            View::Eyes
        });
    }

    /// Into the free camera and out of it.
    pub fn toggle_free(&mut self) {
        let next = if self.view == View::Free {
            self.before
        } else {
            View::Free
        };
        self.set_view(next);
    }

    /// Around a vehicle, wherever it is.
    pub fn look_at(&mut self, vehicle: VehicleId) {
        self.set_view(View::Orbit);
        self.vehicle = Some(vehicle);
        self.orbit = Orbit::default();
    }

    /// The next vehicle of the train, or the one before it.
    pub fn step(&mut self, by: i32) {
        self.step += by;
    }

    /// Where the camera is now, for a bookmark.
    pub fn here(&self) -> Bookmark {
        let ahead = self.last.ahead();
        Bookmark {
            position: self.last.position,
            yaw: math::atan2(ahead.x, ahead.z),
            pitch: math::asin(ahead.y.clamp(-1.0, 1.0)),
        }
    }

    /// Goes to a bookmark with the free camera.
    pub fn go_to(&mut self, place: Bookmark) {
        self.set_view(View::Free);
        self.free = place;
        self.velocity = DVec3::ZERO;
    }

    /// Magnifies the picture by some steps from now on, or by fewer than before.
    pub fn zoom_by(&mut self, steps: i32) {
        self.kept_zoom = (self.kept_zoom * ZOOM_STEP.powi(steps)).clamp(1.0, ZOOM);
    }

    /// How much the picture is magnified.
    pub fn zoom(&self) -> f32 {
        self.zoom
    }

    /// How strongly the cab and interior camera shakes, 0 to 1.
    pub fn cab_shake(&self) -> f64 {
        self.cab_shake
    }

    /// Sets how strongly the cab and interior camera shakes, 0 to 1.
    pub fn set_cab_shake(&mut self, strength: f64) {
        self.cab_shake = if strength.is_finite() {
            strength.clamp(0.0, 1.0)
        } else {
            0.0
        };
    }

    /// The vehicle the views of a train go with: the one picked, the one the player is in, or the nearest one.
    fn find_vehicle(&self, scene: &Scene) -> Option<VehicleId> {
        if let Some(id) = self.vehicle.filter(|id| scene.vehicle(*id).is_some()) {
            return Some(id);
        }
        let player = scene.player?;
        if let Frame::Vehicle(id) = player.frame {
            return Some(id);
        }
        let away = |vehicle: &VehicleScene| vehicle.motion.pose.position.distance(player.feet);
        let nearest = scene.vehicles.iter().min_by(|a, b| away(a).total_cmp(&away(b)))?;
        (away(nearest) < NEAREST_TRAIN).then_some(nearest.id)
    }

    /// Where the picture is taken from. `rest` is the turning of the mouse which isn't in the scene yet, `clear` tells how far a ray
    /// goes before it meets a wall.
    pub fn shoot(
        &mut self,
        scene: &Scene,
        moves: &Moves,
        rest: DVec2,
        zoomed: bool,
        seconds: f64,
        clear: &dyn Fn(DVec3, DVec3) -> f64,
    ) -> Shot {
        let change = ZOOM_SPEED * seconds as f32;
        self.zoom = if zoomed {
            self.zoom + change
        } else {
            self.zoom - change
        }
        .clamp(self.kept_zoom, ZOOM);
        let shot = match self.view {
            View::Eyes => scene
                .player
                .and_then(|player| eyes(scene, &player, rest, self.cab_shake)),
            View::Behind => scene
                .player
                .and_then(|player| behind(scene, &player, rest, self.cab_shake, clear)),
            View::Free => Some(self.fly(moves, seconds)),
            view => {
                let shot = self.of_train(scene, view, moves, seconds);
                if shot.is_none() {
                    self.set_view(View::Eyes);
                }
                shot.or_else(|| {
                    scene
                        .player
                        .and_then(|player| eyes(scene, &player, rest, self.cab_shake))
                })
            }
        };
        if !matches!(self.view, View::Free) && self.view.walks() {
            self.vehicle = None;
        }
        self.last = shot.unwrap_or(self.last);
        self.last
    }

    fn fly(&mut self, moves: &Moves, seconds: f64) -> Shot {
        self.free.yaw = rsz_walk::person::wrap(self.free.yaw + moves.turn.x);
        let most = std::f64::consts::FRAC_PI_2 - 0.001;
        self.free.pitch = (self.free.pitch + moves.turn.y).clamp(-most, most);
        let rotation = from_person(self.free.yaw, self.free.pitch);
        let speed = FREE_SPEED * if moves.fast { FREE_FASTER } else { 1.0 };
        // up is up whatever the camera looks at
        let level = DVec3::new(moves.keys.x, 0.0, moves.keys.z);
        let wanted = (rotation * level + DVec3::Y * moves.keys.y).clamp_length_max(1.0) * speed;
        self.velocity += (wanted - self.velocity) * (1.0 - math::exp(-FREE_INERTIA * seconds));
        self.free.position += self.velocity * seconds;
        Shot {
            position: self.free.position,
            rotation,
            inside: None,
            view: View::Free,
            follows: None,
        }
    }

    fn of_train(&mut self, scene: &Scene, view: View, moves: &Moves, seconds: f64) -> Option<Shot> {
        let start = self.find_vehicle(scene)?;
        let train = train_of(scene, start);
        let bound = match view {
            View::Front => Some((0, Place::Front)),
            View::Rear => Some((1, Place::Rear)),
            View::Bogie => Some((2, Place::Bogie)),
            _ => None,
        };
        if let Some((number, place)) = bound {
            let way = way_of(scene, scene.vehicle(start)?);
            let places: Vec<DVec3> = train
                .iter()
                .filter_map(|id| Some(scene.vehicle(*id)?.motion.pose.position))
                .collect();
            let (head, tail) = views::train_ends(&places, way)?;
            let is_rear = place == Place::Rear;
            let vehicle = scene.vehicle(*train.get(if is_rear { tail } else { head })?)?;
            let pose = vehicle.motion.pose;
            let own = self.bound.get_mut(number)?;
            let changes = (moves.keys * if moves.fast { 5.0 } else { 1.0 }, moves.turn);
            *own = own.moved(place, vehicle.id, &pose_of(vehicle), changes, seconds);
            let ahead = (pose.rotation * DVec3::Z).dot(way) >= 0.0;
            let (position, turned) = own.sight(pose.position, pose.rotation, ahead == is_rear);
            return Some(Shot {
                position,
                // the camera looks along -z
                rotation: (turned * DQuat::from_rotation_y(std::f64::consts::PI)).normalize(),
                inside: None,
                follows: Some(vehicle.id),
                view,
            });
        }
        let mut place = train.iter().position(|id| *id == start).unwrap_or(0);
        if view != View::Coupling {
            place = views::step_index(place, train.len(), std::mem::take(&mut self.step));
        }
        let id = *train.get(place)?;
        self.vehicle = Some(id);
        let vehicle = scene.vehicle(id)?;
        let pose = pose_of(vehicle);
        let keys = moves.keys * if moves.fast { 5.0 } else { 1.0 };
        let sight = match view {
            View::Orbit => {
                if self.orbit.radius <= 0.0 {
                    self.orbit = Orbit::start(&pose);
                }
                let turn = DVec2::new(moves.turn.y, moves.turn.x);
                self.orbit = self.orbit.moved(keys, turn, seconds, &pose);
                self.orbit.sight(&pose)
            }
            View::Above => {
                let length: f64 = train
                    .iter()
                    .filter_map(|id| Some(scene.vehicle(*id)?.kind.length()))
                    .sum();
                self.above = self.above.moved(keys, seconds, &pose, 0.5 * length + 50.0);
                self.above.sight(&pose, 1.0)
            }
            View::Coupling => {
                let count = train.len();
                let now = self.coupling.unwrap_or(if place == 0 { 0 } else { place });
                let now = views::step_index(now, count + 1, std::mem::take(&mut self.step));
                self.coupling = Some(now);
                self.coupler = self.coupler.moved(keys, seconds);
                let (coupler, other) = coupling(scene, &train, now)?;
                self.coupler.sight(&coupler, other)
            }
            _ => {
                let motion = motion_of(scene, &train, vehicle)?;
                if self.trackside.is_over(&motion) {
                    self.trackside = self.trackside.next(&motion);
                }
                self.trackside.sight(Orbit::centre(&pose))
            }
        };
        sight.is_usable().then(|| Shot {
            position: sight.eye,
            rotation: from_sight(&sight),
            inside: None,
            view,
            follows: Some(id),
        })
    }
}

/// The way a train is driven: that of the reverser as seen from the cab of the player, else that it goes, else that of its front.
fn way_of(scene: &Scene, vehicle: &VehicleScene) -> DVec3 {
    let front = views::flat_front(vehicle.motion.pose.rotation * DVec3::Z);
    let driver = scene
        .player
        .filter(|player| scene.drives && player.frame == Frame::Vehicle(vehicle.id));
    if let (Some(player), Some(driving)) = (driver, scene.driving.as_deref()) {
        // `direction` counts from the cab, and who sits in the rear one looks back
        let sign = match driving.direction {
            0 => player.yaw.cos(),
            direction => player.yaw.cos() * f64::from(direction),
        };
        return if sign < 0.0 { -front } else { front };
    }
    let velocity = vehicle.motion.velocity;
    if velocity.length() > 0.3 {
        views::flat_front(velocity)
    } else {
        front
    }
}

/// The player drives from the rear cab of a vehicle.
fn in_rear_cab(scene: &Scene) -> bool {
    let motion = scene.cab.as_ref().and_then(|cab| cab.motion.as_ref());
    motion.is_some_and(|motion| motion.from_rear_cab)
}

fn eyes(scene: &Scene, player: &PlayerScene, rest: DVec2, cab_shake: f64) -> Option<Shot> {
    let of = scene.pose(player.frame)?;
    // the mouse since the last step turns the head about the vertical of what the player stands on
    let turned = DQuat::from_rotation_y(rest.x) * player.eyes.rotation * DQuat::from_rotation_x(-rest.y);
    let eyes = compose(
        &of,
        &Pose {
            position: player.eyes.position,
            rotation: turned.normalize(),
        },
    );
    let mut position = eyes.position;
    let mut rotation = (eyes.rotation * DQuat::from_rotation_y(std::f64::consts::PI)).normalize();
    let inside = match player.frame {
        Frame::Vehicle(id) => {
            if let Some(vehicle) = scene.vehicle(id) {
                let rear = in_rear_cab(scene);
                shake::apply(&of, vehicle.shake, cab_shake, rear, &mut position, &mut rotation);
            }
            Some(id)
        }
        Frame::World => None,
    };
    Some(Shot {
        position,
        rotation,
        inside,
        view: View::Eyes,
        follows: None,
    })
}

fn behind(
    scene: &Scene,
    player: &PlayerScene,
    rest: DVec2,
    cab_shake: f64,
    clear: &dyn Fn(DVec3, DVec3) -> f64,
) -> Option<Shot> {
    let of = scene.pose(player.frame)?;
    let own = from_person(player.yaw + rest.x, (player.pitch + rest.y).clamp(-1.4, 1.4));
    let mut rotation = (of.rotation * own).normalize();
    let height = (player.eyes.position.y - player.feet.y).max(BEHIND_HEIGHT - 0.4);
    let over = of.to_parent(player.feet + DVec3::Y * height);
    // over the right shoulder, and nearer where a wall is in the way
    let back = rotation * DVec3::new(0.35, 0.12, 1.0).normalize();
    let far = clear(over, back).min(BEHIND);
    let mut position = over + back * (far - 0.15).max(0.1);
    let inside = match player.frame {
        Frame::Vehicle(id) => {
            if let Some(vehicle) = scene.vehicle(id) {
                let rear = in_rear_cab(scene);
                shake::apply(&of, vehicle.shake, cab_shake, rear, &mut position, &mut rotation);
            }
            Some(id)
        }
        Frame::World => None,
    };
    Some(Shot {
        position,
        rotation,
        inside,
        view: View::Behind,
        follows: None,
    })
}

fn end_of(vehicle: &VehicleScene, end: End) -> Coupler {
    let pose = vehicle.motion.pose;
    let outward = pose.rotation * DVec3::Z * end.sign();
    Coupler {
        position: pose.position + outward * (0.5 * vehicle.kind.length()),
        outward,
        width: vehicle.kind.cross().0,
    }
}

/// A coupling of a train by its number: 0 before the first vehicle.
fn coupling(scene: &Scene, train: &[VehicleId], number: usize) -> Option<(Coupler, Option<DVec3>)> {
    let vehicle = |place: usize| scene.vehicle(*train.get(place)?);
    let towards = |from: &VehicleScene, to: &VehicleScene| {
        let joined = |end: &End| from.coupled[end.index()].is_some_and(|(id, _)| id == to.id);
        End::BOTH.into_iter().find(joined)
    };
    if number > 0 && number < train.len() {
        let (ahead, behind) = (vehicle(number - 1)?, vehicle(number)?);
        let end = towards(ahead, behind).unwrap_or(End::Rear);
        let other = end_of(behind, towards(behind, ahead).unwrap_or(End::Front));
        return Some((end_of(ahead, end), Some(other.position)));
    }
    let (place, inner) = if number == 0 {
        (0, 1)
    } else {
        (train.len() - 1, train.len().wrapping_sub(2))
    };
    let last = vehicle(place)?;
    let usual = if number == 0 { End::Front } else { End::Rear };
    let end = vehicle(inner)
        .filter(|_| train.len() > 1)
        .and_then(|inner| towards(last, inner))
        .map_or(usual, End::other);
    Some((end_of(last, end), None))
}

fn motion_of(scene: &Scene, train: &[VehicleId], picked: &VehicleScene) -> Option<TrainMotion> {
    let all: Vec<&VehicleScene> = train.iter().filter_map(|id| scene.vehicle(*id)).collect();
    let speed = picked.motion.velocity.length();
    let direction = if speed > 0.3 {
        picked.motion.velocity
    } else {
        picked.motion.pose.rotation * DVec3::Z
    };
    let direction = views::flat_front(direction);
    let places: Vec<DVec3> = all.iter().map(|vehicle| vehicle.motion.pose.position).collect();
    let (head, tail) = views::train_ends(&places, direction)?;
    let farthest = |vehicle: &VehicleScene, way: DVec3| {
        let ends = End::BOTH.map(|end| end_of(vehicle, end).position);
        if (ends[0] - ends[1]).dot(way) >= 0.0 {
            ends[0]
        } else {
            ends[1]
        }
    };
    let along = |vehicle: &VehicleScene| {
        let front = views::flat_front(vehicle.motion.pose.rotation * DVec3::Z);
        (
            vehicle.motion.pose.position,
            if front.dot(direction) < 0.0 { -front } else { front },
        )
    };
    let behind = if head == 0 { all.get(1) } else { all.get(head - 1) };
    Some(TrainMotion {
        head: farthest(all[head], direction),
        tail: farthest(all[tail], -direction),
        direction,
        speed,
        curvature: behind.map_or(0.0, |behind| {
            views::line_curvature(along(all[head]), along(behind))
        }),
        width: picked.kind.cross().0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_walk::Avatar;

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-9
    }

    fn standing(yaw: f64) -> Scene {
        let player = PlayerScene {
            frame: Frame::World,
            feet: DVec3::new(5.0, 1.0, 5.0),
            eyes: Pose {
                position: DVec3::new(5.0, 2.6, 5.0),
                rotation: rsz_walk::person::look(yaw, 0.0),
            },
            yaw,
            pitch: 0.0,
            avatar: Avatar::default(),
            seat: 0.45,
            turned: DVec2::ZERO,
            usable: None,
            torch: false,
            blackout: 0.0,
        };
        Scene {
            player: Some(player),
            ..Scene::default()
        }
    }

    fn shoot(camera: &mut CameraMan, scene: &Scene, moves: &Moves, rest: DVec2, seconds: f64) -> Shot {
        camera.shoot(scene, moves, rest, false, seconds, &|_, _| f64::INFINITY)
    }

    #[test]
    fn from_the_eyes_one_looks_where_the_person_looks() {
        let mut camera = CameraMan::default();
        let shot = shoot(&mut camera, &standing(0.0), &Moves::default(), DVec2::ZERO, 0.01);
        assert!(close(shot.ahead(), DVec3::Z), "{}", shot.ahead());
        assert!(
            close(shot.rotation * DVec3::X, DVec3::NEG_X),
            "the right hand is on the right"
        );
        // what the mouse did since is in the picture at once: a quarter turn to the left is +x
        let rest = DVec2::new(std::f64::consts::FRAC_PI_2, 0.0);
        let shot = shoot(&mut camera, &standing(0.0), &Moves::default(), rest, 0.01);
        assert!(close(shot.ahead(), DVec3::X), "{}", shot.ahead());
        let shot = shoot(
            &mut camera,
            &standing(0.0),
            &Moves::default(),
            DVec2::new(0.0, 0.5),
            0.01,
        );
        assert!((shot.ahead().y - 0.5_f64.sin()).abs() < 1e-9);
    }

    #[test]
    fn behind_the_player_a_wall_brings_the_camera_nearer() {
        let mut camera = CameraMan::default();
        camera.set_view(View::Behind);
        let scene = standing(0.0);
        let free = shoot(&mut camera, &scene, &Moves::default(), DVec2::ZERO, 0.01);
        assert!(free.position.z < 5.0 - 2.5, "{}", free.position);
        let wall = camera.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| 1.0);
        assert!(wall.position.z > 5.0 - 1.0);
    }

    #[test]
    fn the_free_camera_starts_where_one_looked_and_flies() {
        let mut camera = CameraMan::default();
        let scene = standing(1.0);
        let eyes = shoot(&mut camera, &scene, &Moves::default(), DVec2::ZERO, 0.01);
        camera.toggle_free();
        let still = shoot(&mut camera, &scene, &Moves::default(), DVec2::ZERO, 0.01);
        assert!(close(still.position, eyes.position) && close(still.ahead(), eyes.ahead()));
        let ahead = Moves {
            keys: DVec3::NEG_Z,
            ..Moves::default()
        };
        let mut shot = still;
        for _ in 0..200 {
            shot = shoot(&mut camera, &scene, &ahead, DVec2::ZERO, 0.01);
        }
        let went = shot.position - still.position;
        assert!(went.normalize().dot(eyes.ahead()) > 0.999);
        assert!((went.length() - 20.0).abs() < 2.0, "{}", went.length());
        camera.toggle_free();
        assert_eq!(camera.view(), View::Eyes);
    }

    #[test]
    fn a_bookmark_brings_the_camera_back() {
        let mut camera = CameraMan::default();
        let place = Bookmark {
            position: DVec3::new(1.0, 2.0, 3.0),
            yaw: 2.0,
            pitch: -0.3,
        };
        camera.go_to(place);
        shoot(
            &mut camera,
            &Scene::default(),
            &Moves::default(),
            DVec2::ZERO,
            0.0,
        );
        let here = camera.here();
        assert!((here.yaw - 2.0).abs() < 1e-9 && (here.pitch + 0.3).abs() < 1e-9);
        assert!(close(here.position, place.position));
    }

    #[test]
    fn without_a_train_there_are_the_views_of_the_player() {
        let mut camera = CameraMan::default();
        let scene = standing(0.0);
        camera.next_view(&scene);
        assert_eq!(camera.view(), View::Behind);
        camera.next_view(&scene);
        assert_eq!(camera.view(), View::Eyes);
    }

    #[test]
    fn the_zoom_comes_and_goes() {
        let mut camera = CameraMan::default();
        let scene = standing(0.0);
        for _ in 0..100 {
            camera.shoot(&scene, &Moves::default(), DVec2::ZERO, true, 0.01, &|_, _| 1.0);
        }
        assert_eq!(camera.zoom(), ZOOM);
        for _ in 0..100 {
            camera.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| 1.0);
        }
        assert_eq!(camera.zoom(), 1.0);
    }

    #[test]
    fn steps_of_the_zoom_stay() {
        let mut camera = CameraMan::default();
        let scene = standing(0.0);
        let mut after = |steps: i32| {
            camera.zoom_by(steps);
            for _ in 0..100 {
                camera.shoot(&scene, &Moves::default(), DVec2::ZERO, false, 0.01, &|_, _| 1.0);
            }
            camera.zoom()
        };
        assert_eq!(after(2), ZOOM_STEP * ZOOM_STEP);
        assert_eq!(after(-1), ZOOM_STEP);
        assert_eq!(after(100), ZOOM);
        assert_eq!(after(-100), 1.0);
    }
}
