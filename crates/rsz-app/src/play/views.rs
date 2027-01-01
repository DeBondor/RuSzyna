// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/passprojection.cpp, rendering/opengl46/opengl46renderer.cpp
//! What is played, seen on several monitors: each is a window into the same world, as it stands before the eyes of the player.

use rsz_core::glam::{DMat3, DQuat, DVec3, Vec2};
use rsz_launcher_core::settings::views::ScreenPlace;
use rsz_render::{Camera, ExtraView, Renderer, Stats, Target, ViewTarget};

use super::eyes::BothEyes;
use super::{Picture, Play};

/// The number of the picture of the first monitor ([`ExtraView::id`]).
const FIRST: u64 = 0x5_3000;

/// A flat screen before the eyes: `x` to the right of the camera, `y` up, and ahead is below zero in `z`, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// Its middle.
    centre: DVec3,
    /// How it is turned, as a camera is which looks straight out of it.
    rotation: DQuat,
    /// Half of its width and height.
    half: Vec2,
    /// The eye.
    eye: DVec3,
}

/// A place on the desktop, pixels, with `y` down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// The left upper corner.
    pub position: (i32, i32),
    /// The width and the height.
    pub size: (u32, u32),
}

impl Area {
    fn low(&self) -> DVec3 {
        DVec3::new(f64::from(self.position.0), f64::from(self.position.1), 0.0)
    }

    fn high(&self) -> DVec3 {
        self.low() + DVec3::new(f64::from(self.size.0), f64::from(self.size.1), 0.0)
    }
}

impl Pane {
    /// As the player measured it. `None`: nothing could be seen through it.
    pub fn of(place: &ScreenPlace) -> Option<Self> {
        if !place.is_usable() {
            return None;
        }
        let [low, right, up, eye] =
            [place.lower_left, place.lower_right, place.upper_left, place.eye].map(DVec3::from_array);
        let (wide, high) = (right - low, up - low);
        let across = wide.normalize();
        let out = across.cross(high).normalize();
        let along = out.cross(across);
        Some(Self {
            // edges which are a little off a right angle meet in the same middle
            centre: (right + up) * 0.5,
            rotation: DQuat::from_mat3(&DMat3::from_cols(across, along, out)),
            half: (Vec2::new(wide.length() as f32, high.length() as f32)) * 0.5,
            eye,
        })
    }

    /// The monitor at `place` beside the one at `main`, where the picture of that one is `half` high 1 m from the eyes and has its middle at
    /// `shift`. A monitor at a side is turned to the player by `angle` radians, around the edge it has at the main one.
    pub fn beside(main: &Area, place: &Area, (half, shift): (f32, Vec2), angle: f64) -> Option<Self> {
        let metres = f64::from(half) * 2.0 / f64::from(main.size.1.max(1));
        let middle = (main.low() + main.high()) * 0.5;
        // the plane the main picture is in, 1 m ahead
        let on_plane = |at: DVec3| {
            let at = (at - middle) * metres;
            DVec3::new(at.x + f64::from(shift.x), f64::from(shift.y) - at.y, -1.0)
        };
        let (low, high) = (on_plane(place.low()), on_plane(place.high()));
        let (main_low, main_high) = (on_plane(main.low()), on_plane(main.high()));
        let centre = (low + high) * 0.5;
        // one above or below stands as the main one does
        let (edge, turn) = if centre.x > main_high.x {
            (main_high.x, -angle)
        } else if centre.x < main_low.x {
            (main_low.x, angle)
        } else {
            (0.0, 0.0)
        };
        let rotation = DQuat::from_rotation_y(turn);
        let hinge = DVec3::new(edge, 0.0, -1.0);
        let size = (high - low).abs() * 0.5;
        let usable =
            [half, shift.x, shift.y].iter().all(|number| number.is_finite()) && size.x > 0.0 && size.y > 0.0;
        usable.then(|| Self {
            centre: hinge + rotation * (centre - hinge),
            rotation,
            half: Vec2::new(size.x as f32, size.y as f32),
            eye: DVec3::ZERO,
        })
    }

    /// The same for a head which isn't in the middle, where the camera goes with it but the screen stays: metres to the right, up and back.
    #[must_use]
    pub fn from_head(self, head: DVec3) -> Self {
        Self {
            centre: self.centre - head,
            ..self
        }
    }

    /// The width by the height.
    pub fn aspect(&self) -> f32 {
        self.half.x / self.half.y
    }

    /// What is seen through it, where `from` is the camera of the player. `None`: the eye isn't before it.
    pub fn camera(&self, from: &Camera) -> Option<Camera> {
        let eye = from.position + from.rotation * self.eye;
        let centre = from.position + from.rotation * self.centre;
        let seen = Camera::through_window(eye, centre, from.rotation * self.rotation, self.half)?;
        Some(Camera {
            near: from.near,
            ..seen
        })
    }
}

/// How a monitor stands before the eyes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stands {
    /// As the player measured it.
    At(Pane),
    /// Beside the one of the game, which has its place here too, turned to the player by so many radians if it is at a side.
    Beside {
        /// Where the picture of the game is on the desktop.
        main: Area,
        /// Where this one is.
        place: Area,
        /// How far it is turned.
        angle: f64,
    },
}

impl Stands {
    /// What is seen there, where `main` is the camera of the picture of the game and `head` the place of a head before screens which stay.
    fn camera(&self, main: &Camera, head: DVec3) -> Option<Camera> {
        let pane = match self {
            Self::At(pane) => pane.from_head(head),
            Self::Beside {
                main: area,
                place,
                angle,
            } => Pane::beside(area, place, ((main.fov * 0.5).tan(), main.shift), *angle)?,
        };
        pane.camera(main)
    }
}

/// A picture of the world on another monitor.
#[derive(Clone, Copy, Debug)]
pub struct WorldView<'t> {
    /// Which of them it is, the same in every picture.
    pub number: u8,
    /// Where the monitor stands.
    pub stands: Stands,
    /// How far is drawn, against the picture of the game.
    pub range: f32,
    /// How fine it is drawn, against the picture of the game.
    pub scale: f32,
    /// It wasn't drawn for a while, so it has nothing to do with its last picture.
    pub cut: bool,
    /// What it is drawn into.
    pub target: Target<'t>,
}

/// What is drawn together with the picture of the player.
#[derive(Clone, Copy, Debug)]
pub(super) enum Also<'a> {
    /// The other eye of a headset.
    Eyes(&'a BothEyes<'a>),
    /// Other monitors, or nothing, and where the head is before them.
    Views(&'a [WorldView<'a>], DVec3),
}

impl Also<'_> {
    pub(super) fn render(&self, renderer: &mut Renderer, picture: Picture<'_>, target: &Target<'_>) -> Stats {
        match self {
            Self::Eyes(both) => both.render(renderer, picture),
            Self::Views([], _) => renderer.render(&picture, target),
            Self::Views(views, head) => {
                let main = &picture.camera;
                let others: Vec<ExtraView<'_>> = views
                    .iter()
                    .filter_map(|view| {
                        let camera = view.stands.camera(main, *head)?;
                        let id = FIRST + u64::from(view.number);
                        let mut other = ExtraView::new(id, camera, ViewTarget::Picture(view.target));
                        // seen side by side they have the same light
                        other.own_exposure = false;
                        other.cut = view.cut || picture.cut;
                        (other.range, other.scale) = (view.range, view.scale);
                        Some(other)
                    })
                    .collect();
                renderer.render_views(&picture, target, &others)
            }
        }
    }
}

impl Play {
    /// The window of the game is this screen from now on, or an ordinary picture again.
    pub fn set_pane(&mut self, pane: Option<Pane>) {
        self.pane = pane;
    }

    /// Where the head is while the screens are windows into the world: to the right, up and back, metres. Otherwise they go with it.
    pub(super) fn head_before_screens(&self) -> DVec3 {
        self.window.map_or(DVec3::ZERO, |_| self.head.offset)
    }

    /// The eye the picture of the game is taken from and how the picture is turned: a screen of its own needn't stand as the camera looks.
    pub(super) fn eye_of_picture(&self) -> (DVec3, DQuat) {
        let (position, rotation) = (self.shot.position, self.shot.rotation);
        match &self.pane {
            Some(pane) => (position + rotation * pane.eye, rotation * pane.rotation),
            None => (position, rotation),
        }
    }

    /// The camera of the picture of the game, which may be a screen with a place of its own.
    pub(super) fn through_pane(&mut self, camera: Camera) -> Camera {
        let Some(pane) = self.pane.map(|pane| pane.from_head(self.head_before_screens())) else {
            return camera;
        };
        let Some(seen) = pane.camera(&camera) else {
            return camera;
        };
        (self.half, self.shift) = ((seen.fov * 0.5).tan(), seen.shift);
        seen
    }

    /// Draws the last scene, and the same from the other monitors.
    pub fn draw_with(
        &mut self,
        renderer: &mut Renderer,
        target: &Target<'_>,
        field_of_view: f32,
        seconds: f64,
        views: &[WorldView<'_>],
    ) -> Stats {
        let head = self.head_before_screens();
        self.draw_as(
            renderer,
            target,
            (field_of_view, None),
            seconds,
            Also::Views(views, head),
        )
    }
}

/// Where a way from a camera is in its picture, -1 to 1 from the left and from the foot. For the tests.
#[cfg(test)]
fn seen(camera: &Camera, way: DVec3) -> Vec2 {
    let way: rsz_core::glam::Vec3 = (camera.rotation.inverse() * way).as_vec3();
    let half = (camera.fov * 0.5).tan();
    let aspect = camera.aspect.unwrap_or(1.0);
    (way.truncate() / -way.z - camera.shift) / Vec2::new(half * aspect, half)
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::settings::views::extra_views;

    use super::*;

    fn pane(text: &str) -> Pane {
        let views = extra_views(text).expect("it can be read");
        Pane::of(&views[0].screen).expect("it can be looked through")
    }

    /// What the original does with the same numbers (`passprojection.cpp`): the picture of a point as its projection gives it.
    fn original(text: &str, point: DVec3) -> Vec2 {
        let screen = extra_views(text).expect("it can be read")[0].screen;
        let [pa, pb, pc, pe] = [
            screen.lower_left,
            screen.lower_right,
            screen.upper_left,
            screen.eye,
        ]
        .map(DVec3::from_array);
        let (right, up) = ((pb - pa).normalize(), (pc - pa).normalize());
        let normal = right.cross(up).normalize();
        let (va, vb, vc) = (pa - pe, pb - pe, pc - pe);
        let away = -va.dot(normal);
        let (l, r) = (right.dot(va) / away, right.dot(vb) / away);
        let (b, t) = (up.dot(va) / away, up.dot(vc) / away);
        let p = point - pe;
        let p = DVec3::new(p.dot(right), p.dot(up), p.dot(normal));
        let (x, y) = (p.x / -p.z, p.y / -p.z);
        Vec2::new(
            ((2.0 * x - r - l) / (r - l)) as f32,
            ((2.0 * y - t - b) / (t - b)) as f32,
        )
    }

    #[test]
    fn a_screen_shows_what_the_projection_of_the_original_shows() {
        for text in [
            "A 0 0 1 -0.5 -0.3 -0.6 0.5 -0.3 -0.6 -0.5 0.3 -0.6 0 0 0",
            "A 0 0 1 -1.4 -0.3 0.1 -0.5 -0.3 -0.6 -1.4 0.3 0.1 0 0 0",
            "A 0 0 1 0.5 -0.35 -0.6 1.2 -0.35 0.2 0.5 0.25 -0.6 0.05 -0.1 0.02",
        ] {
            let camera = Camera {
                position: DVec3::new(10.0, 2.0, -5.0),
                rotation: DQuat::from_rotation_y(0.7) * DQuat::from_rotation_x(-0.2),
                near: 0.05,
                ..Camera::default()
            };
            let pane = pane(text);
            let through = pane.camera(&camera).expect("the eye is before it");
            assert_eq!(through.near, 0.05);
            for point in [
                DVec3::new(-2.0, 0.3, -2.0),
                DVec3::new(1.5, -0.4, -1.5),
                DVec3::new(0.2, 1.0, -9.0),
            ] {
                let (own, theirs) = (
                    seen(
                        &through,
                        camera.position + camera.rotation * point - through.position,
                    ),
                    original(text, point),
                );
                // behind the eyes of a screen which is turned there is nothing to compare
                if theirs.is_finite() && theirs.length() < 20.0 {
                    assert!(own.distance(theirs) < 1e-3, "{text}: {own} {theirs}");
                }
            }
        }
    }

    const MAIN: Area = Area {
        position: (0, 0),
        size: (1920, 1080),
    };

    fn of(position: (i32, i32), angle: f64) -> Camera {
        let place = Area { position, ..MAIN };
        let pane = Pane::beside(&MAIN, &place, (0.4, Vec2::ZERO), angle).expect("there is room");
        pane.camera(&Camera::default()).expect("the eyes are before it")
    }

    #[test]
    fn monitors_side_by_side_go_on_where_the_first_one_ends() {
        let aspect = 1920.0 / 1080.0;
        for angle in [0.0, 30_f64.to_radians(), 80_f64.to_radians()] {
            let edge = DVec3::new(0.4 * aspect, 0.1, -1.0);
            let right = seen(&of((1920, 0), angle), edge);
            assert!(right.distance(Vec2::new(-1.0, 0.25)) < 1e-4, "{angle}: {right}");
            let left = seen(&of((-1920, 0), angle), edge * DVec3::new(-1.0, 1.0, 1.0));
            assert!(left.distance(Vec2::new(1.0, 0.25)) < 1e-4, "{angle}: {left}");
        }
        // the one above isn't turned
        let above = seen(&of((0, -1080), 0.5), DVec3::new(0.0, 0.4, -1.0));
        assert!(above.distance(Vec2::new(0.0, -1.0)) < 1e-4, "{above}");
        // turned to the player it shows more of what is beside them
        let side = DVec3::new(3.0, 0.0, -1.0);
        assert!(seen(&of((1920, 0), 0.0), side).x > 1.0);
        assert!(seen(&of((1920, 0), 1.0), side).x < 1.0);
    }

    #[test]
    fn a_head_which_moves_looks_through_a_screen_which_stays() {
        let pane = pane("A 0 0 1 -0.5 -0.3 -0.6 0.5 -0.3 -0.6 -0.5 0.3 -0.6 0 0 0");
        let head = DVec3::new(0.2, 0.1, -0.1);
        let camera = Camera {
            position: head,
            ..Camera::default()
        };
        let through = pane.from_head(head).camera(&camera).expect("still before it");
        let corner = DVec3::new(0.5, 0.3, -0.6);
        assert!(seen(&through, corner - head).distance(Vec2::ONE) < 1e-4);
    }
}
