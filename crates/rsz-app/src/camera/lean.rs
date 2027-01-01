// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/Camera.cpp (OnCommand, ComputeAxisSpeed, UpdateVelocityAxis, Update), vehicle/cab/train.cpp (clamp_inside), vehicle/cab/setup.cpp (MirrorPosition), application/drivermode.cpp (update_camera)
//! Whoever sits at the controls moves the head about the cab with the arrows, and Page Up and Page Down, and it stays there. With Ctrl
//! the left and right arrows put it out of the window while they are held: back along the train, and with Shift to the side.

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{Pose, VehicleId};
use rsz_input::{Command, InputEvent};
use rsz_vehicle_def::cab::CabPlace;

use crate::camera::shake::looking;
use crate::camera::{Shot, View};
use crate::world::scene::{Scene, VehicleScene};

/// Up to this share of a stick, or without Shift, one goes at a walk.
const WALK: f64 = 2.0 / 3.0;
/// Metres per second at a walk.
const SPEED: f64 = 2.0;
/// The head gets to its speed in a tenth of a second.
const INERTIA: f64 = 10.0;
/// How far under the ceiling and over the floor the eyes stay, metres.
const LOW: f64 = 0.5;
const HIGH: f64 = 1.8;
/// Out of the window the eyes are this far from the side of the vehicle, and so high over the floor of the cab, metres.
const OUT: f64 = 0.2;
const WINDOW_HEIGHT: f64 = 1.5;

/// A window the head is out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    /// The one to the left of the driver.
    pub left: bool,
    /// They look away from the vehicle, and not back along it.
    pub aside: bool,
}

/// The keys which move cameras at the controls: to the right, up and ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Steering {
    keys: DVec3,
    fast: [bool; 2],
    /// Ctrl is held with them.
    ctrl: [bool; 2],
}

impl Steering {
    /// Takes a command which moves the camera. False when it is another one.
    pub fn take(&mut self, event: &InputEvent) -> bool {
        let [one, other] = event.value;
        match event.action {
            rsz_input::Action::Command(command @ (Command::MoveHorizontal | Command::MoveHorizontalFast)) => {
                (self.keys.x, self.keys.z) = (one, other);
                // the word that the keys were let go may come with Ctrl still held
                self.ctrl[0] = command == Command::MoveHorizontalFast && (one, other) != (0.0, 0.0);
                self.fast[0] = self.ctrl[0] || one.abs().max(other.abs()) > WALK + 0.01;
            }
            rsz_input::Action::Command(command @ (Command::MoveVertical | Command::MoveVerticalFast)) => {
                self.keys.y = one;
                self.ctrl[1] = command == Command::MoveVerticalFast && one != 0.0;
                self.fast[1] = self.ctrl[1] || one.abs() > WALK + 0.01;
            }
            _ => return false,
        }
        true
    }

    /// The directions, each from -1 to 1.
    pub fn keys(&self) -> DVec3 {
        (self.keys / WALK).clamp(DVec3::NEG_ONE, DVec3::ONE)
    }

    /// The player is in a hurry: Shift or Ctrl is held.
    pub fn is_fast(&self) -> bool {
        self.fast.contains(&true)
    }

    /// The window the player wants the head out of: Ctrl with left or right, and Shift besides to look to the side.
    pub fn window(&self) -> Option<Window> {
        (self.ctrl[0] && self.keys.x != 0.0).then(|| Window {
            left: self.keys.x < 0.0,
            aside: self.keys.x.abs() > WALK + 0.01,
        })
    }

    /// The directions for a head in a cab. Ctrl is for the windows, so the head stays where it is meanwhile.
    fn head_keys(&self) -> DVec3 {
        if self.ctrl.contains(&true) {
            DVec3::ZERO
        } else {
            self.keys()
        }
    }
}

/// The head of who sits at the controls.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Leaning {
    vehicle: Option<VehicleId>,
    /// In the frame of the vehicle, from where the head is by itself, metres.
    offset: DVec3,
    velocity: DVec3,
    window: Option<Window>,
}

impl Leaning {
    /// Whether the head was out of a window in the last picture.
    pub fn is_out(&self) -> bool {
        self.window.is_some()
    }

    /// Moves the head on, and the shot with it. `seconds` are those of the clock on the wall: one looks about also while the time stands.
    /// `shake` is how strongly the head is shaken, 0 to 1. True when the head went out of a window or came back, so that the picture has
    /// nothing to do with the last one.
    pub fn lean(
        &mut self,
        scene: &Scene,
        shot: &mut Shot,
        steering: &Steering,
        shake: f64,
        seconds: f64,
    ) -> bool {
        let before = self.window.take();
        self.window = self.go_on(scene, shot, steering, shake, seconds);
        self.window != before
    }

    fn go_on(
        &mut self,
        scene: &Scene,
        shot: &mut Shot,
        steering: &Steering,
        shake: f64,
        seconds: f64,
    ) -> Option<Window> {
        let own = shot.inside.filter(|_| scene.drives);
        if self.vehicle != own {
            *self = Self {
                vehicle: own,
                ..Self::default()
            };
        }
        let Some(vehicle) = own
            .and_then(|id| scene.vehicle(id))
            .filter(|_| shot.view == View::Eyes)
        else {
            self.velocity = DVec3::ZERO;
            return None;
        };
        let cabs = &vehicle.kind.def.mmd.cabs;
        let pose = vehicle.motion.pose;
        let rest = pose.to_local(shot.position);
        let rooms = CabPlace::ALL
            .into_iter()
            .filter_map(|place| Some((place, cabs.get(place)?)));
        let rooms =
            rooms.map(|(place, cab)| (place, cab.room.map(|corner| DVec3::from(corner.map(f64::from)))));
        let middle_away =
            |(_, room): &(CabPlace, [DVec3; 2])| ((room[0] + room[1]) * 0.5).distance_squared(rest);
        let (place, room) = rooms.min_by(|one, other| middle_away(one).total_cmp(&middle_away(other)))?;
        self.go(steering.head_keys(), &pose, shot.rotation, seconds);
        self.offset = within(room, rest, self.offset);
        shot.position += pose.rotation * self.offset;
        let window = steering.window()?;
        *shot = out_of(window, place, room, vehicle, shake);
        Some(window)
    }

    /// `view` turns `-z` to where the camera looks.
    fn go(&mut self, keys: DVec3, pose: &Pose, view: DQuat, seconds: f64) {
        let step = |velocity: f64, wanted: f64| {
            (velocity + wanted * INERTIA * seconds).clamp(-wanted.abs(), wanted.abs())
        };
        self.velocity = DVec3::new(
            step(self.velocity.x, keys.x),
            step(self.velocity.y, keys.y),
            step(self.velocity.z, keys.z),
        );
        let own = pose.rotation.inverse() * view;
        // ahead is where one looks, but on the level of the floor
        let level = |way: DVec3| DVec3::new(way.x, 0.0, way.z).normalize_or_zero();
        let (right, ahead) = (level(own * DVec3::X), level(own * DVec3::NEG_Z));
        let way = right * self.velocity.x + ahead * self.velocity.z + DVec3::Y * self.velocity.y;
        self.offset += way * SPEED * seconds;
    }
}

/// From a window of a cab: back along the train from beside the middle of the cab, or away from it. The mouse doesn't turn this view.
fn out_of(window: Window, place: CabPlace, room: [DVec3; 2], vehicle: &VehicleScene, shake: f64) -> Shot {
    let pose = vehicle.motion.pose;
    // in the rear cab one looks the other way, and left is right; from between the cabs it is as from the front one
    let turned = if place == CabPlace::Rear { -1.0 } else { 1.0 };
    let side = if window.left { turned } else { -turned };
    let position = DVec3::new(
        side * (0.5 * vehicle.kind.cross().0 + OUT),
        WINDOW_HEIGHT + room[0].y,
        0.5 * (room[0].z + room[1].z),
    );
    let way = if window.aside && place != CabPlace::Middle {
        DVec3::X * side
    } else {
        DVec3::NEG_Z * turned
    };
    let shake = if shake.is_finite() {
        shake.clamp(0.0, 1.0)
    } else {
        0.0
    };
    // the head isn't moved by the shaking here, and nods the other way than in the cab, for it looks back
    let nod = DQuat::from_rotation_x(0.5 * vehicle.shake.pitch * shake);
    let sway = DQuat::from_rotation_z(vehicle.shake.roll * shake);
    Shot {
        position: pose.to_parent(position),
        rotation: (pose.rotation * looking(way) * nod * sway).normalize(),
        inside: None,
        view: View::Eyes,
        follows: Some(vehicle.id),
    }
}

/// The offset as far as the room goes. A head which is outside of it by itself isn't pulled in: some files have rooms turned round or too low.
fn within(room: [DVec3; 2], rest: DVec3, offset: DVec3) -> DVec3 {
    let low = DVec3::new(room[0].x, room[0].y + LOW, room[0].z);
    let high = DVec3::new(room[1].x, room[1].y + HIGH, room[1].z);
    let (low, high) = (low.min(high).min(rest), low.max(high).max(rest));
    (rest + offset).clamp(low, high) - rest
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rsz_audio::ListenerPlace;
    use rsz_input::{CabState, Context, Input, InputConfig, Key, Tick};
    use rsz_vehicle_def::cab::{CabDef, Cabs};
    use rsz_walk::VehicleMotion;

    use super::*;
    use crate::content::vehicle::VehicleKind;
    use crate::sound::ears::listener;
    use crate::world::scene::VehicleShake;

    fn moved(command: Command, value: [f64; 2]) -> InputEvent {
        InputEvent::value(command, value)
    }

    #[test]
    fn the_keys_of_the_camera_are_taken() {
        let mut steering = Steering::default();
        assert!(steering.take(&moved(Command::MoveVertical, [WALK, 0.0])));
        assert!(steering.take(&moved(Command::MoveHorizontal, [-WALK, WALK])));
        assert_eq!(steering.keys(), DVec3::new(-1.0, 1.0, 1.0));
        assert!(!steering.is_fast());
        steering.take(&moved(Command::MoveVertical, [1.0, 0.0]));
        assert!(steering.is_fast(), "with Shift");
        steering.take(&moved(Command::MoveVertical, [0.0, 0.0]));
        steering.take(&moved(Command::MoveHorizontalFast, [WALK, 0.0]));
        assert!(steering.is_fast(), "with Ctrl");
        assert!(!steering.take(&moved(Command::ViewTurn, [1.0, 0.0])));
    }

    /// Somebody at the controls of a vehicle 2.8 m wide, in the place of the cab, and what the camera sees from there.
    fn at_controls(place: CabPlace, pose: Pose, shake: VehicleShake) -> (Scene, Shot) {
        let mut def = rsz_vehicle_def::VehicleDef::default();
        def.fiz.body.width = 2.8;
        let room = |from: f32, to: f32| {
            let room = [[-1.2, 0.9, from], [1.2, 0.9, to]];
            Some(CabDef {
                room,
                ..CabDef::default()
            })
        };
        def.mmd.cabs = Cabs {
            front: room(5.0, 7.0),
            middle: room(-4.0, 4.0),
            rear: room(-7.0, -5.0),
        };
        let kind = VehicleKind {
            folder: "dynamic/test/".into(),
            type_name: "cab".into(),
            skin: None,
            load: None,
            def,
            models: Vec::new(),
            loads: Default::default(),
            marks: 0,
        };
        let id = VehicleId(1);
        let vehicle = VehicleScene {
            id,
            name: "CAB-1".into(),
            kind: Arc::new(kind),
            motion: VehicleMotion::at(pose),
            shake,
            parts: Arc::from([]),
            doors: Arc::from([]),
            coupled: [None; 2],
            lamps: Arc::from([]),
            works: Arc::default(),
        };
        let scene = Scene {
            vehicles: vec![vehicle],
            drives: true,
            ..Scene::default()
        };
        let along = match place {
            CabPlace::Front => 6.0,
            CabPlace::Middle => 0.0,
            CabPlace::Rear => -6.0,
        };
        let shot = Shot {
            position: pose.to_parent(DVec3::new(0.3, 2.6, along)),
            rotation: pose.rotation * looking(DVec3::Z),
            inside: Some(id),
            view: View::Eyes,
            follows: None,
        };
        (scene, shot)
    }

    /// What the real keys say of the head.
    fn steered(input: &mut Input, steering: &mut Steering) {
        let tick = Tick {
            dt: 0.02,
            real_dt: 0.02,
        };
        for event in input.poll(tick, &[], &CabState::default(), None) {
            steering.take(&event);
        }
    }

    fn close(one: DVec3, other: DVec3) {
        assert!((one - other).length() < 1e-6, "{one} != {other}");
    }

    #[test]
    fn ctrl_with_an_arrow_puts_the_head_out_of_the_window() {
        let pose = Pose {
            position: DVec3::new(100.0, 3.0, -50.0),
            rotation: DQuat::from_rotation_y(0.7),
        };
        // out of the left window of the front cab, 0.2 m from the side, +x is left; the rear cab looks the other way
        for (place, along, turned) in [
            (CabPlace::Front, 6.0, 1.0),
            (CabPlace::Rear, -6.0, -1.0),
            (CabPlace::Middle, 0.0, 1.0),
        ] {
            let (scene, inside) = at_controls(place, pose, VehicleShake::default());
            for (key, side) in [(Key::Left, turned), (Key::Right, -turned)] {
                for aside in [false, true] {
                    let mut input = Input::new(InputConfig::default());
                    input.set_context(Context::Driving);
                    let (mut leaning, mut steering) = (Leaning::default(), Steering::default());
                    let mut look = |input: &mut Input, changes: bool| {
                        steered(input, &mut steering);
                        let mut shot = inside;
                        let changed = leaning.lean(&scene, &mut shot, &steering, 1.0, 0.02);
                        assert_eq!(changed, changes);
                        shot
                    };
                    input.key(Key::LeftCtrl, true);
                    if aside {
                        input.key(Key::LeftShift, true);
                    }
                    assert_eq!(look(&mut input, false), inside, "Ctrl alone does nothing");
                    input.key(key, true);
                    let out = look(&mut input, true);
                    close(pose.to_local(out.position), DVec3::new(side * 1.6, 2.4, along));
                    let way = if aside && place != CabPlace::Middle {
                        DVec3::X * side
                    } else {
                        DVec3::NEG_Z * turned
                    };
                    close(pose.rotation.inverse() * out.ahead(), way);
                    assert_eq!(
                        (out.inside, out.follows),
                        (None, inside.inside),
                        "the sounds of outside"
                    );
                    assert!(out.is_at_window() && !inside.is_at_window());
                    let ears = listener(&scene, &out);
                    assert_eq!(
                        (ears.place, ears.vehicle),
                        (ListenerPlace::CabWindow, inside.inside)
                    );
                    let outside = Shot {
                        view: View::Orbit,
                        ..out
                    };
                    assert_eq!(listener(&scene, &outside).place, ListenerPlace::AttachedCamera);
                    assert_ne!(listener(&scene, &inside).place, ListenerPlace::CabWindow);
                    look(&mut input, false);
                    input.key(key, false);
                    assert_eq!(
                        look(&mut input, true),
                        inside,
                        "the head didn't move, and looks as before"
                    );
                }
            }
        }
    }

    #[test]
    fn the_head_out_of_the_window_nods_and_sways_as_much_as_wanted() {
        let shake = VehicleShake {
            offset: DVec3::new(0.02, 0.01, 0.03),
            roll: 0.05,
            pitch: 0.04,
        };
        let (scene, inside) = at_controls(CabPlace::Front, Pose::IDENTITY, shake);
        let mut steering = Steering::default();
        steering.take(&moved(Command::MoveHorizontalFast, [-WALK, 0.0]));
        for strength in [0.0, 0.5, 1.0] {
            let mut shot = inside;
            Leaning::default().lean(&scene, &mut shot, &steering, strength, 0.02);
            close(shot.position, DVec3::new(1.6, 2.4, 6.0));
            let nod = 0.5 * 0.04 * strength;
            close(shot.ahead(), DVec3::new(0.0, f64::sin(nod), -f64::cos(nod)));
            let aside = shot.rotation * DVec3::X;
            assert!(
                (aside.y - f64::cos(nod) * f64::sin(0.05 * strength)).abs() < 1e-9,
                "{aside}"
            );
        }
    }

    #[test]
    fn only_who_sits_at_the_controls_has_a_window() {
        let (mut scene, inside) = at_controls(CabPlace::Front, Pose::IDENTITY, VehicleShake::default());
        let mut steering = Steering::default();
        steering.take(&moved(Command::MoveHorizontalFast, [1.0, 0.0]));
        let mut free = Shot {
            view: View::Free,
            ..inside
        };
        let before = free;
        assert!(!Leaning::default().lean(&scene, &mut free, &steering, 1.0, 0.02));
        assert_eq!(free, before);
        scene.drives = false;
        let mut shot = inside;
        assert!(!Leaning::default().lean(&scene, &mut shot, &steering, 1.0, 0.02));
        assert_eq!(shot, inside);
    }

    #[test]
    fn the_head_goes_where_one_looks_and_stays_in_the_cab() {
        let mut leaning = Leaning::default();
        let pose = Pose::IDENTITY;
        // the camera looks along -z, which is behind in a vehicle
        for _ in 0..30 {
            leaning.go(DVec3::new(0.0, 0.0, 1.0), &pose, DQuat::IDENTITY, 0.01);
        }
        assert!(leaning.offset.z < -0.45 && leaning.offset.z > -0.6, "{leaning:?}");
        let before = leaning.offset;
        leaning.go(DVec3::ZERO, &pose, DQuat::IDENTITY, 0.01);
        assert_eq!(leaning.offset, before, "it stops at once");
        let room = [DVec3::new(-1.0, 1.0, -0.3), DVec3::new(1.0, 1.0, 1.0)];
        let rest = DVec3::new(0.0, 2.5, 0.0);
        let kept = within(room, rest, leaning.offset);
        assert!((kept.z + 0.3).abs() < 1e-9, "{kept}");
        let outside = DVec3::new(0.0, 2.5, 4.0);
        assert_eq!(
            within(room, outside, DVec3::ZERO),
            DVec3::ZERO,
            "nobody is pulled in"
        );
    }
}
