// SPDX-License-Identifier: MPL-2.0
//! A scenery which is played: the world behind the line, what of it is on the card, the camera, and the player's hands.

pub mod eyes;
pub mod views;

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::{DQuat, DVec2, DVec3, Vec2};
use rsz_core::{Frame, Pose};
use rsz_input::{Action, Command, HeadPose, InputEvent, Phase, PlayerAction};
use rsz_render::avatar::Avatar;
use rsz_render::frame::{Frame as Picture, Lamp, Shade};
use rsz_render::{Camera, Overlay, Renderer, Stats, Target};
use rsz_vfs::UserDir;

use crate::camera::click::{self, Aim};
use crate::camera::lean::{Leaning, Steering};
use crate::camera::{Bookmark, CameraMan, Moves, Shot, View};
use crate::content::footing::Floor;
use crate::content::places::camera_view;
use crate::devices::programs::Board;
use crate::devices::window_view::through;
use crate::displays::{Displays, Round};
use crate::fireworks::Show;
use crate::lesson::glide::{Aim as Sight, Lead};
use crate::loader::Loaded;
use crate::session::screens::Label;
use crate::session::steps::Steps;
use crate::session::voice::Voices;
use crate::sound::Sound;
use crate::stage::figures::Look;
use crate::stage::lights::Around;
use crate::stage::pick::{Picked, into_box};
use crate::stage::{Reach, Stage, globe, people, sky};
use crate::world::runner::{Happened, Order, Runner};
use crate::world::running::facts::steps::Mark;
use crate::world::scene::{LessonScene, Looked, PlayerScene, Scene, Usable};
use crate::world::thread::WorldThread;
use crate::world::walking::Controls;
use crate::world::{Act, News, Pace, Thing, WorldSound};
use crate::xr::room::Glass;
use rsz_sim::record::Ended;
use views::{Also, Pane};

/// Radians for a pixel of the mouse, as in the original.
const TURN: f64 = 0.0025;
/// The thing under the cursor is looked for so often, seconds.
const LOOK_EVERY: f64 = 0.12;
/// Things farther than this aren't used by hand, metres.
const HAND: f64 = 3.0;
/// Pressing twice within this time is no other press for the loading of the surroundings, seconds.
const LONGEST_SURROUNDINGS: f64 = 40.0;
/// The shade in a vehicle: how much of the sky there is for what is outside doesn't change.
const OPEN: Shade = Shade { sun: 1.0, sky: 1.0 };

/// The names of others are read from so far \[m\].
const LABELS: f64 = 35.0;
/// The player isn't drawn when the camera is this near to their eyes, metres.
const NEAREST_SELF: f64 = 0.55;

/// Who steps the world.
enum Driver {
    /// A thread of its own, on the clock on the wall.
    Thread(WorldThread),
    /// Whoever draws: before the start, and for pictures without a window.
    Direct(Box<Runner>, Arc<Scene>),
}

/// Something the interface tells the player.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// Of the world.
    News(News),
    /// The way of looking changed.
    View(View),
    /// The player wants to work at the vehicle beside them.
    Hands,
}

/// A scenery which is played.
pub struct Play {
    /// What is on the card.
    pub stage: Stage,
    /// The camera.
    pub camera: CameraMan,
    driver: Option<Driver>,
    world_sound: Option<Box<dyn WorldSound>>,
    scene: Arc<Scene>,
    shot: Shot,
    controls: Controls,
    /// The keys for the cameras, and those of the views which don't walk.
    walk: [f64; 2],
    turn: DVec2,
    /// The keys which move the camera at the controls, and the head they moved.
    steering: Steering,
    leaning: Leaning,
    zoomed: bool,
    head: HeadPose,
    pointer: Option<Vec2>,
    /// The height of half of the picture, 1 m from the eyes.
    half: f32,
    /// The width of the picture by its height.
    aspect: f32,
    /// The screen is a window into the world, this far from the eyes when the head is in the middle, metres.
    window: Option<f64>,
    /// The picture is a screen which stands so before the eyes.
    pane: Option<Pane>,
    /// Where the middle of the picture is then, 1 m from the eyes: to the right and up.
    shift: Vec2,
    /// How the interface is looked at with a headset, and where the player points then, from the seat.
    glass: Option<Glass>,
    /// The mouse holds a control, so nothing else is looked for.
    holds: bool,
    /// The stage has made a picture whose arcs weren't heard yet.
    has_arcs: bool,
    pace: Pace,
    cut: bool,
    /// The player's own figure isn't drawn, from wherever they are looked at.
    pub leaves_me_out: bool,
    cuts: u32,
    time: f64,
    luminance: f32,
    picked: Option<Picked>,
    look_in: f64,
    asked: Option<Thing>,
    bookmarks: [Option<Bookmark>; 10],
    told: Vec<Told>,
    waited: f64,
    people: Vec<(Avatar, Look)>,
    /// Those the installation has nobody for.
    avatars: Vec<Avatar>,
    lamps: Vec<Lamp>,
    costs: (f64, f64),
    /// Seconds all of the game but the renderer worked on this picture.
    worked: f64,
    walked: Vec<rsz_walk::WalkEvent>,
    voices: Voices,
    steps: Steps,
    /// The screens and signs.
    displays: Displays,
    /// The fireworks of the New Year's Eve, unless the player wants none.
    fireworks: Option<Show>,
    /// The head, led by a lesson.
    lead: Lead,
    cache: Option<UserDir>,
}

impl Play {
    /// Things nearer to the camera than this aren't drawn, metres: inside of a vehicle, and outside.
    pub const NEAREST: (f32, f32) = (0.05, 0.12);

    /// Begins a scenery which was loaded. The time stands still until [`Play::begin`].
    pub fn new(loaded: Loaded, renderer: &mut Renderer, reach: Reach, form_cache: Option<UserDir>) -> Self {
        let Loaded { content, made } = loaded;
        let mut bookmarks = [None; 10];
        for (number, camera) in content.cameras() {
            if let Some(slot) = bookmarks.get_mut(number)
                && camera.position != DVec3::ZERO
            {
                let (position, yaw, pitch) = camera_view(&camera);
                *slot = Some(Bookmark { position, yaw, pitch });
            }
        }
        let runner = Runner::new(made.world, made.start);
        let scene = Arc::clone(runner.scene());
        Self {
            displays: Displays::new(Arc::clone(&content), form_cache.as_ref(), None),
            cache: form_cache.clone(),
            stage: Stage::new(content, renderer, reach, form_cache),
            camera: CameraMan::default(),
            driver: Some(Driver::Direct(Box::new(runner), Arc::clone(&scene))),
            world_sound: made.sound,
            shot: Shot {
                position: DVec3::ZERO,
                rotation: rsz_core::glam::DQuat::IDENTITY,
                inside: None,
                view: View::Eyes,
                follows: None,
            },
            scene,
            controls: Controls::default(),
            walk: [0.0; 2],
            turn: DVec2::ZERO,
            steering: Steering::default(),
            leaning: Leaning::default(),
            zoomed: false,
            head: HeadPose::default(),
            pointer: None,
            half: 0.5,
            aspect: 16.0 / 9.0,
            window: None,
            pane: None,
            shift: Vec2::ZERO,
            glass: None,
            holds: false,
            has_arcs: false,
            pace: Pace::default(),
            cut: true,
            leaves_me_out: false,
            cuts: 0,
            time: 0.0,
            luminance: 1.0,
            picked: None,
            look_in: 0.0,
            asked: None,
            bookmarks,
            told: Vec::new(),
            waited: 0.0,
            people: Vec::new(),
            avatars: Vec::new(),
            lamps: Vec::new(),
            costs: (0.0, 0.0),
            worked: 0.0,
            walked: Vec::new(),
            voices: Voices::default(),
            steps: Steps::default(),
            fireworks: None,
            lead: Lead::default(),
        }
    }

    /// Where the scripts of the screens keep what they write, and whether they may run at all. To be told before the first picture.
    pub fn keep_in(&mut self, kept: Option<&UserDir>, may_run: bool) {
        let content = Arc::clone(self.stage.content());
        self.displays = Displays::new(content, self.cache.as_ref(), kept.cloned());
        self.displays.let_scripts(may_run);
    }

    /// The screens and signs.
    pub fn displays(&self) -> &Displays {
        &self.displays
    }

    /// Mutable access to the screens and signs, for delivering phone taps.
    pub fn displays_mut(&mut self) -> &mut Displays {
        &mut self.displays
    }

    /// Touches the screen the player points at. False when there is none, or a control lies before it.
    pub fn touch(&mut self) -> bool {
        let (eye, way) = self.pointing();
        self.touch_along(eye, way)
    }

    fn touch_along(&mut self, eye: DVec3, way: DVec3) -> bool {
        let Some(screen) = self.displays.touchable(eye, way).filter(|away| *away < HAND) else {
            return false;
        };
        let control = self.stage.pick(&self.scene, eye, way, self.shot.inside);
        let is_covered = control.is_some_and(|control| {
            matches!(control.thing, Thing::Control(..)) && control.distance < screen - 0.005
        });
        !is_covered && self.displays.touch(eye, way)
    }

    /// The same for who got up and stands in the cab they drive from. False for anybody else.
    pub fn touch_standing(&mut self) -> bool {
        self.scene.stands && self.shot.view == View::Eyes && self.touch()
    }

    /// Puts everything on another card, after the last one was lost.
    pub fn restage(&mut self, renderer: &mut Renderer, reach: Reach, form_cache: Option<UserDir>) {
        self.displays.forget_card();
        self.stage = Stage::new(Arc::clone(self.stage.content()), renderer, reach, form_cache);
        self.cut = true;
    }

    /// Whether there are fireworks in the night of the New Year's Eve.
    pub fn set_fireworks(&mut self, wanted: bool) {
        if wanted != self.fireworks.is_some() {
            self.fireworks = wanted.then(|| Show::new(self.stage.content().seed));
        }
    }

    /// Lets the time go, on a thread of its own if `threaded`.
    pub fn begin(&mut self, threaded: bool) {
        self.cut = true;
        if !threaded {
            return;
        }
        if let Some(Driver::Direct(runner, scene)) = self.driver.take() {
            match WorldThread::start(*runner) {
                Ok(thread) => self.driver = Some(Driver::Thread(thread)),
                Err(error) => {
                    tracing::error!(%error, "there is no thread for the world, it stands still");
                    self.scene = scene;
                }
            }
        }
    }

    /// Whether the world still goes.
    pub fn is_running(&self) -> bool {
        match &self.driver {
            Some(Driver::Thread(thread)) => thread.is_running(),
            Some(Driver::Direct(..)) => true,
            None => false,
        }
    }

    /// Seconds the last picture took: to bring the stage to the scene, and to have it drawn.
    pub fn costs(&self) -> (f64, f64) {
        self.costs
    }

    /// Seconds a step of the world takes.
    pub fn step_cost(&self) -> f64 {
        match &self.driver {
            Some(Driver::Thread(thread)) => thread.cost(),
            _ => 0.0,
        }
    }

    fn order(&mut self, order: Order) {
        match &mut self.driver {
            Some(Driver::Thread(thread)) => thread.order(order),
            Some(Driver::Direct(runner, _)) => runner.order(order),
            None => {}
        }
    }

    /// The player does something to the world.
    pub fn act(&mut self, act: Act) {
        self.order(Order::Act(act));
    }

    /// Lets other programs in, or shuts them out.
    pub fn let_in(&mut self, programs: Option<Arc<Board>>) {
        self.order(Order::Programs(programs));
    }

    /// The last scene drawn.
    pub fn scene(&self) -> &Arc<Scene> {
        &self.scene
    }

    /// Where the last picture was taken from.
    pub fn shot(&self) -> &Shot {
        &self.shot
    }

    /// What the player looks at, with what the world says of it.
    pub fn looked(&self) -> Option<&Looked> {
        let picked = self.picked.as_ref()?;
        self.scene
            .looked
            .as_deref()
            .filter(|looked| looked.thing == picked.thing)
    }

    /// How fast the time goes.
    pub fn set_pace(&mut self, pace: Pace) {
        if pace != self.pace {
            self.pace = pace;
            self.order(Order::Pace(pace));
        }
    }

    /// How strongly the cab and interior camera shakes, 0 to 1.
    pub fn set_cab_shake(&mut self, strength: f64) {
        self.camera.set_cab_shake(strength);
    }

    /// The next picture has nothing to do with the last one.
    pub fn is_cut(&self) -> bool {
        self.cut
    }

    /// The pace the player wants.
    pub fn pace(&self) -> Pace {
        self.pace
    }

    /// The middle button is held.
    pub fn set_zoomed(&mut self, zoomed: bool) {
        self.zoomed = zoomed;
    }

    /// How the head of the player is, for the next picture. `window` leaves out its turns: the screen is a window into the world, which
    /// doesn't turn with who looks through it. It is so far from the eyes when the head is in the middle, metres.
    pub fn set_head(&mut self, head: HeadPose, window: Option<f64>) {
        self.head = head;
        self.window = window;
        if window.is_some() {
            (self.head.yaw, self.head.pitch, self.head.roll) = (0.0, 0.0, 0.0);
        }
    }

    /// Where the pointer is: from the middle of the picture to its right edge and to its top it is 1 each. Nothing: the mark in the
    /// middle is meant. `aspect` is the width of the picture by its height.
    pub fn set_pointer(&mut self, pointer: Option<Vec2>, aspect: f32) {
        // a picture with a place of its own is as wide as that, whatever the window is
        let aspect = self.pane.map_or(aspect, |pane| pane.aspect());
        self.aspect = aspect;
        self.pointer = pointer.map(|pointer| pointer * Vec2::new(aspect, 1.0));
    }

    /// The way the pointer or the mark in the middle points.
    fn aim(&self) -> DVec3 {
        let pointer = self.pointer.unwrap_or_default();
        let aside = (pointer * self.half + self.shift).as_dvec2();
        self.eye_of_picture().1 * DVec3::new(aside.x, aside.y, -1.0).normalize()
    }

    /// The mouse holds a control and moves it: what is told of it goes on, wherever the hidden pointer is.
    pub fn set_holding(&mut self, holds: bool) {
        self.holds = holds;
    }

    /// The control the player looks at, as it was found last: its label, and where it is in the picture as its left lower and right upper
    /// corner, from -1 to 1 each.
    pub fn marked(&self) -> Option<(String, [Vec2; 2])> {
        let Thing::Control(vehicle, submodel) = &self.picked.as_ref()?.thing else {
            return None;
        };
        let vehicle = self.scene.vehicle(*vehicle)?;
        let rsz_vehicle_def::cab::Shows::Control(control) = vehicle.kind.control_at(submodel)? else {
            return None;
        };
        let flat = self.flat();
        let back = flat.rotation.inverse();
        let scale = flat.half.max(1e-6) * Vec2::new(flat.aspect, 1.0);
        let mut around: Option<[Vec2; 2]> = None;
        for corner in self.stage.control_box(vehicle, submodel)? {
            let seen = (back * (corner - flat.eye)).as_vec3();
            if seen.z > -0.02 {
                // it reaches behind the eyes
                return None;
            }
            let point = (seen.truncate() / -seen.z - flat.shift) / scale;
            let [low, high] = around.unwrap_or([point; 2]);
            around = Some([low.min(point), high.max(point)]);
        }
        Some((control.key().trim_end_matches(':').to_owned(), around?))
    }

    /// The control of a cab the player points at now, by the name its `.mmd` has for it.
    pub fn control(&self) -> Option<String> {
        self.control_within(f64::INFINITY)
    }

    fn control_within(&self, reach: f64) -> Option<String> {
        let (eye, way) = self.pointing();
        self.control_along(eye, way, reach)
    }

    fn control_along(&self, eye: DVec3, way: DVec3, reach: f64) -> Option<String> {
        let picked = self
            .stage
            .pick(&self.scene, eye, way, self.shot.inside)
            .filter(|picked| picked.distance < reach)?;
        let Thing::Control(vehicle, submodel) = &picked.thing else {
            return None;
        };
        match self.scene.vehicle(*vehicle)?.kind.control_at(submodel)? {
            rsz_vehicle_def::cab::Shows::Control(control) => {
                Some(control.key().trim_end_matches(':').to_owned())
            }
            _ => None,
        }
    }

    /// Everything held is let go: a menu opened, or the window lost the keyboard.
    pub fn let_go(&mut self) {
        self.controls = Controls {
            turned: self.controls.turned,
            uses: self.controls.uses,
            torch: self.controls.torch,
            ..Controls::default()
        };
        self.walk = [0.0; 2];
        self.steering = Steering::default();
        self.zoomed = false;
        self.order(Order::Controls(self.controls));
    }

    /// Something the player did. False when it means nothing here.
    pub fn input(&mut self, event: &InputEvent) -> bool {
        let on = event.phase != Phase::Release;
        let pressed = event.phase == Phase::Press;
        match event.action {
            Action::Player(action) => match action {
                PlayerAction::Walk => self.walk = event.value,
                PlayerAction::Look => {
                    // the view turns slower when it is magnified
                    let turn = DVec2::from(event.value) * TURN / f64::from(self.camera.zoom());
                    // to the right and down on the screen is less to the left and up
                    self.turn -= turn;
                }
                PlayerAction::Run => self.controls.run = on,
                PlayerAction::Jump => self.controls.jump = on,
                PlayerAction::Crouch => self.controls.crouch = on,
                // a click beside the controls of a cab says so, and what Shift is
                PlayerAction::Use if pressed && event.value[1] > 0.0 => self.click_at(event.value[0] > 0.0),
                PlayerAction::Use | PlayerAction::Sit if pressed => self.use_something(),
                PlayerAction::ChangeView if pressed => {
                    self.camera.next_view(&Arc::clone(&self.scene));
                    self.changed_view();
                }
                PlayerAction::ZoomIn if on => self.camera.zoom_by(1),
                PlayerAction::ZoomOut if on => self.camera.zoom_by(-1),
                _ => match action.scenery_event() {
                    Some(number) if pressed => self.act(Act::SceneryEvent(number)),
                    _ => return false,
                },
            },
            Action::Command(Command::FlashlightToggle) => {
                self.controls.torch ^= pressed;
            }
            // at the controls these turn and move the camera
            Action::Command(Command::ViewTurn) => {
                self.turn -= DVec2::from(event.value) * TURN / f64::from(self.camera.zoom());
            }
            Action::Command(_) if self.steering.take(event) => {}
            Action::Command(_) => self.act(Act::Input(*event)),
        }
        true
    }

    /// A click of somebody on foot: for the door or the thing they look at. A seat is only for the key, or one would sit down with every
    /// click in a cab, and get up with the next.
    pub fn click(&mut self) {
        self.click_at(self.controls.run);
    }

    /// A click on what is under the pointer. A camera outside clicks on the models of the scenery, however far they are, and the person stays out
    /// of it; who looks from their own eyes uses what is near, and who sits at the controls nothing, for the cab has the clicks.
    fn click_at(&mut self, shift: bool) {
        match click::aim(self.camera.view(), self.scene.drives) {
            Aim::Near => return self.click_near(),
            Aim::Cab => return,
            Aim::Far => {}
        }
        let (from, way) = self.pointing();
        let found = click::along(from, way, |eye| self.stage.pick(&self.scene, eye, way, None));
        match found.map(|found| found.thing) {
            Some(Thing::Model(model)) => self.act(click::on_model(model, shift, true)),
            Some(Thing::Disconnector(index)) => self.act(Act::Do {
                action: Box::new(rsz_sim::Action::Disconnector { index: index as u32 }),
                afar: true,
            }),
            // whoever is on foot may still reach what is next to the camera
            _ if !self.scene.drives => self.use_picked(),
            _ => {}
        }
    }

    fn click_near(&mut self) {
        let usable = self.scene.player.and_then(|player| player.usable);
        if matches!(usable, Some(Usable::Door { .. })) {
            self.controls.uses = self.controls.uses.wrapping_add(1);
        } else {
            self.use_picked();
        }
    }

    /// Whether somebody who stands in the cab they drive from looks at one of its controls near enough for their hands.
    pub fn has_control_at_hand(&self) -> bool {
        self.scene.stands && self.shot.view == View::Eyes && self.control_within(HAND).is_some()
    }

    fn use_something(&mut self) {
        let usable = self.scene.player.is_some_and(|player| player.usable.is_some());
        if usable {
            self.controls.uses = self.controls.uses.wrapping_add(1);
        } else {
            self.use_picked();
        }
    }

    fn use_picked(&mut self) {
        if let Some(picked) = self.picked.as_ref().filter(|picked| picked.distance < HAND) {
            let thing = picked.thing.clone();
            if matches!(thing, Thing::Vehicle(_)) && picked.distance < HAND && self.is_on_ground() {
                // a vehicle has many things to be done with, so there is a list of them
                self.told.push(Told::Hands);
            } else if let Thing::Model(model) = thing {
                self.act(click::on_model(model, self.controls.run, false));
            } else {
                self.act(Act::Use(thing));
            }
        }
    }

    /// Whether the player walks outside of any vehicle.
    pub fn is_on_ground(&self) -> bool {
        self.scene
            .player
            .is_some_and(|player| player.frame == Frame::World)
    }

    /// Whether the player walks at all, and doesn't drive.
    pub fn is_on_foot(&self) -> bool {
        !self.scene.drives && self.scene.player.is_some()
    }

    /// Whether the use key would open the list of what can be done at a vehicle.
    pub fn is_beside_vehicle(&self) -> bool {
        let picked = self.picked.as_ref();
        self.is_on_ground()
            && picked
                .is_some_and(|picked| matches!(picked.thing, Thing::Vehicle(_)) && picked.distance < HAND)
    }

    /// The player is put somewhere on foot, and looks from their own eyes.
    pub fn go_to(&mut self, position: DVec3, yaw: f64) {
        self.order(Order::Place {
            frame: Frame::World,
            position,
            yaw,
        });
        self.camera.set_view(View::Eyes);
        self.cut = true;
    }

    /// The player is put on the seat of a cab, and takes it.
    pub fn sit(&mut self, vehicle: rsz_core::VehicleId, cab: u8) {
        self.order(Order::Sit(vehicle, cab));
        self.camera.set_view(View::Eyes);
        self.cut = true;
    }

    /// Looks at a vehicle from outside.
    pub fn look_at(&mut self, vehicle: rsz_core::VehicleId) {
        self.camera.look_at(vehicle);
        self.changed_view();
    }

    /// Where a place in a vehicle is in the picture. Nothing when one doesn't look from the eyes of the player.
    pub fn in_picture(&self, mark: &Mark, aspect: f32) -> Option<Seen> {
        if self.shot.view != View::Eyes {
            return None;
        }
        let pose = self.scene.vehicle(mark.vehicle)?.motion.pose;
        let flat = self.flat();
        let place = pose.to_parent(mark.place.as_dvec3()) - flat.eye;
        let mut seen = flat.rotation.inverse() * place;
        let aspect = self.pane.map_or(aspect, |pane| pane.aspect());
        if self.glass.is_some() || self.pane.is_some() {
            // the middle of the sheet isn't right ahead of the eyes
            seen += flat.shift.as_dvec2().extend(0.0) * seen.z;
        }
        Some(seen_at(seen, flat.half * Vec2::new(aspect, 1.0)))
    }

    /// Ends the recording of the drive and gives its log. The world has a second for it; one which hangs keeps nobody from leaving.
    pub fn end_drive(&mut self) -> Option<Box<Ended>> {
        self.act(Act::EndDrive);
        let ended = self.wait_for(Duration::from_secs(1), |told| match told {
            Told::News(News::Ended(ended)) => Some(ended.clone()),
            _ => None,
        });
        ended.flatten().map(|ended| ended.0)
    }

    /// Lets the world go on until it tells something. What it was is no longer among [`Play::take_told`]. Nothing when it takes longer, or the
    /// world has stopped.
    pub fn wait_for<T>(&mut self, longest: Duration, is_it: impl Fn(&Told) -> Option<T>) -> Option<T> {
        let begun = Instant::now();
        while begun.elapsed() < longest && self.is_running() {
            self.advance(0.0);
            let place = self.told.iter().position(|told| is_it(told).is_some());
            if let Some(place) = place {
                return is_it(&self.told.remove(place));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        None
    }

    fn changed_view(&mut self) {
        self.cut = true;
        self.told.push(Told::View(self.camera.view()));
    }

    /// Into the free camera and out of it.
    pub fn toggle_free_camera(&mut self) {
        self.camera.toggle_free();
        self.changed_view();
    }

    /// The next vehicle of the train, or the one before.
    pub fn step_vehicle(&mut self, by: i32) {
        self.camera.step(by);
        self.cut = true;
    }

    /// Goes to a kept place of the free camera, or keeps this one if there is none under the number.
    pub fn bookmark(&mut self, number: usize) {
        let here = self.camera.here();
        match self.bookmarks.get_mut(number) {
            Some(Some(place)) => {
                let place = *place;
                self.camera.go_to(place);
                self.changed_view();
            }
            Some(slot) => {
                // so that an author can put it into a scenery
                let angles = (
                    (here.yaw - std::f64::consts::PI).to_degrees(),
                    here.pitch.to_degrees(),
                );
                let DVec3 { x, y, z } = here.position;
                tracing::info!(
                    "camera {x:.3} {y:.3} {z:.3} {:.2} {:.2} 0 {number} endcamera",
                    angles.1,
                    angles.0
                );
                *slot = Some(here);
            }
            None => {}
        }
    }

    /// The next picture has nothing to do with the last one, which is long ago.
    pub fn cut(&mut self) {
        self.cut = true;
    }

    /// Looks from a place with the free camera.
    pub fn look_from(&mut self, place: Bookmark) {
        self.camera.go_to(place);
        self.cut = true;
    }

    /// Looks through another camera, or through this one as it was before.
    pub fn set_camera(&mut self, camera: CameraMan) {
        self.camera = camera;
        self.cut = true;
    }

    /// What there is to tell the player since this was asked last.
    pub fn take_told(&mut self) -> Vec<Told> {
        std::mem::take(&mut self.told)
    }

    /// Goes on by some seconds of the clock on the wall with all which needs no graphics card: the world, the hands of the player and the
    /// camera, where the ears are. Returns the seconds the world went on. [`Play::update`] does it, too.
    pub fn go_on(&mut self, seconds: f64) -> f64 {
        let free = !self.camera.view().walks();
        if self.leaning.is_out() {
            // the view out of the window goes by the keys alone, and the head comes back as it was
            self.turn = DVec2::ZERO;
        }
        self.controls.forward = if free { 0.0 } else { self.walk[1] as f32 };
        self.controls.right = if free { 0.0 } else { self.walk[0] as f32 };
        let held = |held: bool| if held { 1.0 } else { 0.0 };
        let steered = self.steering.keys();
        let moves = Moves {
            keys: DVec3::new(
                self.walk[0] + steered.x,
                held(self.controls.jump) - held(self.controls.crouch) + steered.y,
                -self.walk[1] - steered.z,
            ),
            fast: self.controls.run || self.steering.is_fast(),
            turn: self.turn,
        };
        let mut controls = self.controls;
        if free {
            (controls.jump, controls.crouch, controls.run) = (false, false, false);
        } else {
            self.controls.turned += self.turn;
            controls.turned = self.controls.turned;
        }
        self.turn = DVec2::ZERO;
        self.order(Order::Controls(controls));
        for order in self.stage.take_orders() {
            self.order(order);
        }
        let last = self.scene.time;
        self.advance(seconds);
        let passed = (self.scene.time - last).clamp(0.0, 10.0);
        self.time += if self.scene.pace.paused { 0.0 } else { seconds };
        if self.cuts != self.scene.weather.cuts {
            self.cuts = self.scene.weather.cuts;
            self.cut = true;
        }

        let scene = Arc::clone(&self.scene);
        let rest = scene
            .player
            .map_or(DVec2::ZERO, |player| self.controls.turned - player.turned);
        let stage = &self.stage;
        let clear = |from: DVec3, way: DVec3| clear_way(stage, &scene, from, way);
        self.shot = self
            .camera
            .shoot(&scene, &moves, rest, self.zoomed, seconds, &clear);
        let shake = self.camera.cab_shake();
        self.cut |= self
            .leaning
            .lean(&scene, &mut self.shot, &self.steering, shake, seconds);
        if let Some(lesson) = &scene.lesson {
            self.follow_lesson(&scene, lesson, seconds);
        }
        self.shot.position += self.shot.rotation * self.head.offset;
        self.shot.rotation *= DQuat::from_mat3(&self.head.rotation());
        if let Some(show) = &mut self.fireworks {
            show.go_on(&scene, self.shot.position, passed);
        }
        passed
    }

    /// Turns the head of who drives to what a lesson is about, and brings the eye to where it is seen from.
    fn follow_lesson(&mut self, scene: &Scene, lesson: &LessonScene, seconds: f64) {
        let frame = scene.player.as_ref().map(|player| player.frame);
        let sits = scene.drives && self.shot.view == View::Eyes && !self.leaning.is_out();
        let Some(pose) = frame.filter(|_| sits).and_then(|frame| scene.pose(frame)) else {
            return;
        };
        let back = pose.rotation.inverse();
        let sight = Sight {
            step: lesson.step[0],
            view: lesson.view,
        };
        let (eye, look) = (
            back * (self.shot.position - pose.position),
            back * self.shot.ahead(),
        );
        self.turn += self.lead.follow(sight, eye, look, seconds);
        self.shot.position += pose.rotation * self.lead.offset();
    }

    /// Goes on by some seconds of the clock on the wall. `patient` is for what is hidden behind a loading screen, or has no window.
    pub fn update(&mut self, renderer: &mut Renderer, seconds: f64, patient: bool) {
        let begun = Instant::now();
        renderer.resources.set_patient(patient);
        self.stage.laps.begin();
        let passed = self.go_on(seconds);
        self.stage.laps.lap("going on");
        let scene = Arc::clone(&self.scene);
        let start = Instant::now();
        self.stage.update(
            renderer,
            &scene,
            self.shot.position,
            Around {
                luminance: self.luminance,
                overcast: scene.weather.overcast,
                hour: (scene.weather.seconds / 3600.0) as u8,
                time: self.time,
                moment: scene.moment,
            },
            passed as f32,
            patient,
        );
        self.has_arcs = true;
        let asked = self.stage.take_made();
        let round = Round {
            scene: &scene,
            asked,
            eye: self.shot.position,
            seconds,
            // pictures without a window are to have the screens on them
            patient: !patient && matches!(self.driver, Some(Driver::Direct(..))),
        };
        let instances = self.stage.instances_mut();
        self.displays.update(&mut renderer.resources, instances, round);
        for event in self.displays.take_commands() {
            self.act(Act::Input(event));
        }
        self.stage.laps.lap("displays");
        self.costs.0 = start.elapsed().as_secs_f64();
        self.look(&scene, seconds);
        self.worked = begun.elapsed().as_secs_f64();
    }

    fn advance(&mut self, seconds: f64) {
        let happened = match &mut self.driver {
            Some(Driver::Thread(thread)) => {
                self.scene = thread.picture(Instant::now(), seconds);
                thread.take_happened()
            }
            Some(Driver::Direct(runner, last)) => {
                let mut scenes = Vec::new();
                runner.advance(seconds, &mut scenes);
                if let Some(scene) = scenes.pop() {
                    *last = scene;
                }
                self.scene = Arc::clone(last);
                runner.take_happened()
            }
            None => Vec::new(),
        };
        for happened in happened {
            match happened {
                Happened::Jumped => self.cut = true,
                Happened::News(news) => self.told.push(Told::News(news)),
                Happened::Walk(event) => self.walked.push(event),
            }
        }
    }

    fn look(&mut self, scene: &Scene, seconds: f64) {
        self.look_in -= seconds;
        if self.look_in > 0.0 || self.holds {
            return;
        }
        self.look_in = LOOK_EVERY;
        let far = matches!(
            self.shot.view,
            View::Front
                | View::Rear
                | View::Bogie
                | View::Above
                | View::Trackside
                | View::Coupling
                | View::Orbit
        ) || self.shot.is_at_window();
        self.picked = if far {
            None
        } else {
            let (eye, way) = self.pointing();
            self.stage.pick(scene, eye, way, self.shot.inside)
        };
        let thing = self.picked.as_ref().map(|picked| picked.thing.clone());
        if thing != self.asked {
            self.asked.clone_from(&thing);
            self.act(Act::Look(thing));
        }
    }

    /// The floor the player stands on.
    pub fn floor(&self) -> Option<Floor> {
        let player = self.scene.player?;
        let feet = self.scene.pose(player.frame)?.to_parent(player.feet);
        self.stage.floor(feet)
    }

    /// Goes on with the sound. `seconds` are those of the clock on the wall.
    pub fn sound(&mut self, sound: &mut Sound, seconds: f64) {
        let floor = self.floor();
        for event in std::mem::take(&mut self.walked) {
            sound.of_walk(&event, floor);
        }
        if let Some(inbox) = &self.scene.voices {
            self.voices.update(inbox, &mut sound.audio, &self.scene);
            let stage = &self.stage;
            self.steps
                .update(&mut sound.audio, &self.scene, self.shot.position, |feet| {
                    stage.floor(feet)
                });
        }
        if let Some(show) = &mut self.fireworks {
            sound.of_fireworks(&show.take_heard());
        }
        let shared = self.scene.session.is_some();
        let dt = if self.scene.pace.paused && !shared {
            0.0
        } else {
            seconds
        };
        if let Some(world) = self.world_sound.as_mut() {
            // those of a picture once, also if the next one isn't made
            let struck = match std::mem::take(&mut self.has_arcs) {
                true => self.stage.effects().smoke().struck(),
                false => &[],
            };
            world.arcs(&mut sound.audio, struck);
        }
        sound.update(
            &self.scene,
            &self.ears(),
            floor,
            self.world_sound.as_mut(),
            dt,
            seconds,
        );
    }

    /// Draws the last scene.
    pub fn draw(
        &mut self,
        renderer: &mut Renderer,
        target: &Target<'_>,
        field_of_view: f32,
        overlay: Option<&Overlay>,
        seconds: f64,
    ) -> Stats {
        self.draw_as(
            renderer,
            target,
            (field_of_view, overlay),
            seconds,
            Also::Views(&[], DVec3::ZERO),
        )
    }

    fn draw_as(
        &mut self,
        renderer: &mut Renderer,
        target: &Target<'_>,
        (field_of_view, overlay): (f32, Option<&Overlay>),
        seconds: f64,
        also: Also<'_>,
    ) -> Stats {
        let scene = Arc::clone(&self.scene);
        self.people.clear();
        self.people.extend(people::others(&scene));
        // with a wall right behind them the camera is in their head
        let is_far = |player: &PlayerScene| {
            let of = scene.pose(player.frame);
            of.is_some_and(|of| {
                of.to_parent(player.eyes.position).distance(self.shot.position) > NEAREST_SELF
            })
        };
        let shows_me =
            self.shot.view != View::Eyes && !self.leaves_me_out && scene.player.as_ref().is_some_and(is_far);
        let look = people::own_look(&scene);
        if let Some(player) = scene.player.filter(|_| shows_me) {
            let me = people::player(&scene, &player);
            self.people.extend(me.map(|me| (me, look)));
        }
        self.avatars.clear();
        self.stage
            .show_people(renderer, &self.people, look, &mut self.avatars);
        self.lamps.clear();
        self.lamps.extend_from_slice(self.stage.lamps());
        self.lamps.extend(torch(&scene, &self.controls));
        self.lamps.extend(torches(&scene));
        let zoom = self.camera.zoom();
        let mut half = (field_of_view * 0.5).tan() / zoom;
        self.shift = Vec2::ZERO;
        if let Some(distance) = self.window {
            (half, self.shift) = through(half, distance, self.head.offset);
        }
        self.half = half;
        let camera = self.through_pane(Camera {
            position: self.shot.position,
            rotation: self.shot.rotation,
            fov: 2.0 * half.atan(),
            shift: self.shift,
            near: self.nearest(),
            ..Camera::default()
        });
        let weather = sky::weather(&scene.weather, self.shot.position, self.stage.shelters());
        let effects = self.stage.effects();
        let emitters = effects.emitters();
        let mut over = sky::sky_as(
            &scene.weather,
            renderer.settings().look.fixed_daylight,
            self.stage.air(),
        );
        let planet = self.stage.content().planet.filter(|_| renderer.settings().globe);
        if let Some(planet) = &planet {
            over = globe::sky(planet, self.shot.position, over);
        }
        let picture = Picture {
            camera,
            time: self.time,
            elapsed: seconds as f32,
            stands: scene.pace.paused || scene.pace.speed == 0.0,
            sky: over,
            globe: planet.map(|planet| globe::radius(&planet, self.shot.position)),
            fog: sky::fog(&scene.weather),
            weather,
            shade: OPEN,
            instances: self.stage.instances(),
            wires: self.stage.wires(),
            nature: self.stage.nature(),
            line_dust: self.stage.line_dust(),
            fireworks: self.fireworks.as_ref().map_or(&[], Show::shells),
            lamps: &self.lamps,
            avatars: &self.avatars,
            overlay,
            rays: crate::settings::rays::input(self.shot.inside),
            cut: std::mem::take(&mut self.cut),
            ..Picture::default()
        };
        let picture = effects.put_into(
            picture,
            &scene.weather,
            (self.worked * 1000.0) as f32,
            &emitters,
            self.stage.glass(),
        );
        let start = Instant::now();
        let stats = also.render(renderer, picture, target);
        self.costs.1 = start.elapsed().as_secs_f64();
        self.luminance = stats.luminance;
        stats
    }

    /// Lets some seconds of the world pass without a picture, when no thread steps it.
    pub fn pass(&mut self, seconds: f64) {
        self.advance(seconds);
    }

    /// How far the surroundings of the player are, 0 to 1, and whether one can begin. It doesn't wait for ever.
    pub fn surroundings(&mut self, renderer: &Renderer, seconds: f64) -> (f64, bool) {
        self.waited += seconds;
        let (share, waiting) = self.stage.progress();
        let busy = renderer.resources.holdings().busy;
        let waits_for_seat = matches!(&self.driver, Some(Driver::Direct(runner, _)) if runner.is_waiting());
        // the last things in the distance may come while one plays
        let done =
            waiting <= 4 && !busy && self.stage.is_ready_to_walk() && !waits_for_seat && self.waited > 0.3;
        (share, done || self.waited > LONGEST_SURROUNDINGS)
    }

    /// The names of the others over their heads, on a picture of a size seen at an angle from its foot to its top.
    pub fn labels(&self, size: Vec2, field_of_view: f32) -> Vec<Label> {
        let flat = self.flat();
        let half = match self.glass {
            Some(_) => f64::from(flat.half),
            None if self.pane.is_some() => f64::from(flat.half),
            None => f64::from((field_of_view * 0.5).tan() / self.camera.zoom()),
        };
        let own = self.scene.player.map(|player| player.frame);
        let session = self.scene.session.as_deref();
        let label = |person: &crate::world::scene::PersonScene| {
            let name = person.name.as_deref()?;
            // through the wall of another vehicle nobody is seen
            let outside = matches!(self.shot.view, View::Eyes | View::Behind);
            if outside && person.state.frame != Frame::World && Some(person.state.frame) != own {
                return None;
            }
            let head = person.state.position + DVec3::Y * (person.state.height + 0.22);
            let at = self.scene.pose(person.state.frame)?.to_parent(head) - flat.eye;
            let mut seen = flat.rotation.inverse() * at;
            if self.glass.is_some() || self.pane.is_some() {
                seen += flat.shift.as_dvec2().extend(0.0) * seen.z;
            }
            let away = -seen.z;
            if !(0.4..LABELS).contains(&away) {
                return None;
            }
            let (x, y) = (seen.x / (away * half), seen.y / (away * half));
            let tall = f64::from(size.y) * 0.5;
            let place = Vec2::new(
                (f64::from(size.x) * 0.5 + x * tall) as f32,
                (tall - y * tall) as f32,
            );
            if place.x < 0.0 || place.x > size.x || place.y < 0.0 || place.y > size.y {
                return None;
            }
            let speaks = session.is_some_and(|session| {
                let mut players = session.players.iter();
                players.any(|player| player.speaks && rsz_sim::walker_of(player.id) == person.id)
            });
            Some(Label {
                at: place,
                name: name.to_owned(),
                speaks,
                opacity: ((LABELS - away) / (LABELS * 0.3)).clamp(0.0, 1.0) as f32,
            })
        };
        self.scene.people.iter().filter_map(label).collect()
    }

    /// How dark it is before the eyes of the player, 0 to 1.
    pub fn blackout(&self) -> f32 {
        self.scene.player.map_or(0.0, |player| player.blackout)
    }
}

/// Where something is as seen in the picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// In it, from its left upper corner, 0 to 1 each.
    At(Vec2),
    /// Out of sight: the way to turn, a unit vector to the right and down.
    Towards(Vec2),
}

/// Where a place is as the camera has it: to the right, up and back. `half` is the half of the picture 1 m from the eyes.
fn seen_at(place: DVec3, half: Vec2) -> Seen {
    if place.z < -0.02 {
        let at = (place.truncate() / -place.z).as_vec2() / half;
        let at = (at * Vec2::new(1.0, -1.0) + 1.0) * 0.5;
        if at.cmpge(Vec2::ZERO).all() && at.cmple(Vec2::ONE).all() {
            return Seen::At(at);
        }
    }
    let way = (place.truncate() * DVec2::new(1.0, -1.0)).as_vec2();
    // right behind: one turns to the right
    Seen::Towards(way.normalize_or(Vec2::X))
}

/// The torch in the hand of the player.
fn torch(scene: &Scene, controls: &Controls) -> Option<Lamp> {
    let player = scene.player.filter(|_| controls.torch)?;
    let of: Pose = scene.pose(player.frame)?;
    Some(torch_at(of, player.eyes))
}

/// The torches of the others.
fn torches(scene: &Scene) -> impl Iterator<Item = Lamp> {
    let lit = scene.people.iter().filter(|person| person.torch);
    lit.filter_map(|person| {
        let of = scene.pose(person.state.frame)?;
        let walker = rsz_walk::Walker::from_state(&person.state, &rsz_walk::Body::default());
        Some(torch_at(of, walker.eyes()))
    })
}

/// The torch of somebody with these eyes in a frame which is there.
fn torch_at(of: Pose, eyes: Pose) -> Lamp {
    // the eyes look along `+z`, a camera along `-z`
    let turned = of.rotation * eyes.rotation * DQuat::from_rotation_y(std::f64::consts::PI);
    Lamp::torch(of.to_parent(eyes.position), turned)
}

/// How far a ray goes before it comes to a wall of a vehicle or to the ground, metres.
fn clear_way(stage: &Stage, scene: &Scene, from: DVec3, way: DVec3) -> f64 {
    const FAR: f64 = 4.0;
    let mut free = FAR;
    let riding = scene.player.map(|player| player.frame);
    for vehicle in &scene.vehicles {
        let pose = vehicle.motion.pose;
        if pose.position.distance(from) > 60.0 {
            continue;
        }
        let (origin, own) = (pose.to_local(from), pose.rotation.inverse() * way);
        let (width, height) = vehicle.kind.cross();
        let half = DVec3::new(width * 0.5, 0.0, vehicle.kind.length() * 0.5);
        if riding == Some(Frame::Vehicle(vehicle.id)) {
            // from inside to the walls, which are a hand thick
            for axis in [0, 2] {
                let wall = half[axis] - 0.18;
                if own[axis].abs() > 1e-6 {
                    let to = (wall * own[axis].signum() - origin[axis]) / own[axis];
                    free = free.min(to.max(0.3));
                }
            }
            if let Some(wall) = stage.wall_inside(&vehicle.kind, origin, own, free) {
                free = wall;
            }
        } else if let Some(distance) = into_box(origin, own, -half, half + DVec3::Y * height) {
            free = free.min(distance);
        }
    }
    let steps = 16;
    for step in 1..=steps {
        let distance = FAR * f64::from(step) / f64::from(steps);
        let point = from + way * distance;
        if stage
            .floor_height(point + DVec3::Y * 0.4)
            .is_some_and(|height| height + 0.15 > point.y)
        {
            return free.min(distance);
        }
    }
    free
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_torch_of_another_player_shines_where_they_look() {
        use crate::world::scene::PersonScene;

        let mut walking = crate::world::walking::Walking::new(DVec3::new(5.0, 0.0, 2.0), 0.7);
        walking.set_controls(Controls {
            torch: true,
            ..Controls::default()
        });
        let player = walking.show(0.0).expect("the player");
        let person = |torch| PersonScene {
            id: rsz_core::WalkerId(1),
            name: None,
            state: walking.me().state,
            avatar: player.avatar,
            torch,
            role: rsz_net::roles::Role::Driver,
        };
        let mut scene = Scene {
            player: Some(player),
            people: vec![person(false), person(true)],
            ..Scene::default()
        };
        let all: Vec<Lamp> = torches(&scene).collect();
        assert_eq!(all.len(), 1);
        // as their own one seen by themselves
        let controls = Controls {
            torch: true,
            ..Controls::default()
        };
        let own = torch(&scene, &controls).expect("it is lit");
        assert!(all[0].position.distance(own.position) < 0.02);
        let way = |lamp: &Lamp| match lamp.shape {
            rsz_render::frame::LampShape::Cone { direction, .. } => direction,
            _ => panic!("a torch has a beam"),
        };
        assert!(way(&all[0]).dot(way(&own)) > 0.9999);
        assert!(walking.me().torch, "the session is told of it");
        scene.people.clear();
        assert_eq!(torches(&scene).count(), 0);
    }

    #[test]
    fn a_control_is_in_the_picture_or_one_is_told_which_way_to_turn() {
        let half = Vec2::new(0.8, 0.4);
        let seen = |x, y, z| seen_at(DVec3::new(x, y, z), half);
        assert_eq!(seen(0.0, 0.0, -1.0), Seen::At(Vec2::splat(0.5)));
        assert_eq!(seen(0.8, 0.4, -1.0), Seen::At(Vec2::new(1.0, 0.0)));
        // down to the left, beside and behind
        assert_eq!(seen(-2.0, 0.0, -1.0), Seen::Towards(Vec2::NEG_X));
        assert_eq!(seen(0.0, -3.0, 0.5), Seen::Towards(Vec2::Y));
        assert_eq!(seen(0.0, 0.0, 2.0), Seen::Towards(Vec2::X));
    }
}
