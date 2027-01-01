// SPDX-License-Identifier: MPL-2.0
//! An eye on the game: the whole game without its window, a camera which goes to a thing, and what changed in the pictures of it.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::camera::{Bookmark, View};
use rsz_app::content::files::{mount, own_world};
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::screens::Menu;
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleScene};
use rsz_app::world::{Act, Made, Me, News, World, WorldMaker};
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{Command, InputConfig, InputEvent, Key, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

const FRAME: f64 = 1.0 / 60.0;
/// So much of the time which passes is drawn, seconds. The slowest lamp takes less to go out.
const DRAWN: f64 = 0.8;
/// A pixel counts as changed when one of its colours is another by more than this, of 255.
const CLEARLY: u8 = 12;

/// One game at a time, or they fight for the card.
pub fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

type Change = Box<dyn FnMut(&mut Scene) + Send>;
/// What is changed in the scenes of the world before they are drawn.
type Changes = Arc<Mutex<Option<Change>>>;

/// The running world, with something changed in what is seen of it.
struct Changed(Box<dyn World>, Changes);

impl World for Changed {
    fn step(&mut self, dt: f64, me: &Me) {
        self.0.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        self.0.act(act);
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<rsz_walk::VehicleWalk>) {
        self.0.know_form(kind, form);
    }

    fn show(&mut self, scene: &mut Scene) {
        self.0.show(scene);
        if let Some(change) = self.1.lock().expect("no panic").as_mut() {
            change(scene);
        }
    }

    fn take_news(&mut self) -> Vec<News> {
        self.0.take_news()
    }
}

struct Maker(RunningMaker, Changes);

impl WorldMaker for Maker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let made = Box::new(self.0).make(content, watch)?;
        Ok(Made {
            world: Box::new(Changed(made.world, self.1)),
            ..made
        })
    }
}

/// Where the eye opens.
pub struct Opening {
    pub wish: Wish,
    /// Our own world without it.
    pub installation: Option<PathBuf>,
    pub overlay: Option<PathBuf>,
    /// In the cab of this one. Nothing: on foot.
    pub vehicle: Option<String>,
    pub quality: Quality,
    pub size: (u32, u32),
}

impl Default for Opening {
    fn default() -> Self {
        Self {
            wish: Wish {
                scenery: "testowo_jazda.scn".into(),
                seed: 1,
                ..Wish::default()
            },
            installation: None,
            overlay: None,
            vehicle: Some("TEK4-007".into()),
            // without smooth edges, a glow and an exposure which follows: two pictures of the same are the same
            quality: Quality::Low,
            size: (480, 270),
        }
    }
}

/// A part of a picture: its left upper and its right lower corner, pixels.
pub type Area = [Vec2; 2];

pub struct Eye {
    gpu: Gpu,
    pub game: Game,
    target: Offscreen,
    size: (u32, u32),
    /// The tangent of the half of the angle from the foot of the picture to its top.
    half: f32,
    changes: Changes,
    holds: bool,
    _home: tempfile::TempDir,
}

impl Eye {
    /// Loads the world. Nothing without a card.
    pub fn open(opening: Opening) -> Option<Self> {
        let gpu = match Gpu::headless(&GpuOptions::default()) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("nothing is drawn: {error}");
                return None;
            }
        };
        let home = tempfile::tempdir().expect("a folder");
        let folders = Folders::at(home.path()).expect("the folders of a player");
        let mut settings = Settings::default();
        settings.graphics.quality = opening.quality;
        let half = (settings.graphics.field_of_view as f32 * 0.5).to_radians().tan();
        let setup = Setup {
            settings,
            settings_dir: Some(folders.settings.clone()),
            lent: Vec::new(),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: Some(folders.cache.clone()),
            pictures: None,
            system_language: Some("en_GB".into()),
            sound: false,
            threaded: false,
        };
        let root = opening
            .installation
            .unwrap_or_else(|| own_world().expect("our own world"));
        let overlay = opening.overlay;
        let changes = Changes::default();
        let maker = RunningMaker {
            vehicle: opening.vehicle,
            ..RunningMaker::default()
        };
        let begin = Begin {
            files: Box::new(move || mount(&root, overlay.as_deref(), None, false)),
            wish: opening.wish,
            maker: Box::new(Maker(maker, Arc::clone(&changes))),
            live_weather: false,
        };
        let game = Game::new(&gpu, setup, begin).expect("a game");
        let target = Offscreen::new(&gpu, opening.size.0, opening.size.1);
        let mut eye = Self {
            gpu,
            game,
            target,
            size: opening.size,
            half,
            changes,
            holds: false,
            _home: home,
        };
        let start = Instant::now();
        while eye.game.progress() == Some(Progress::Loading) {
            eye.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 400, "the loading never ends");
        }
        let fault = eye.game.fault().cloned();
        assert_eq!(eye.game.progress(), Some(Progress::Playing), "{fault:?}");
        eye.settle();
        Some(eye)
    }

    pub fn play(&mut self) -> &mut Play {
        self.game.play().expect("it is played")
    }

    pub fn scene(&mut self) -> Arc<Scene> {
        Arc::clone(self.play().scene())
    }

    /// A vehicle by its name in the scenery.
    pub fn vehicle(&mut self, name: &str) -> VehicleScene {
        let scene = self.scene();
        let mut all = scene.vehicles.iter();
        let found = all.find(|vehicle| vehicle.name.eq_ignore_ascii_case(name));
        found.expect("the vehicle").clone()
    }

    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), FRAME, &[]);
        }
    }

    /// So many seconds of the world go by. The last ones are drawn frame by frame: what comes and goes gradually does so from picture to picture.
    pub fn pass(&mut self, seconds: f64) {
        self.hold(false);
        self.frames(1);
        let mut left = seconds - DRAWN;
        while left > 0.0 {
            self.play().pass(left.min(0.2));
            left -= 0.2;
        }
        self.frames((seconds.min(DRAWN) / FRAME).ceil() as u32);
    }

    /// The time stands still from now on, as behind the menu of a pause, or goes on. What the player does with keys and the mouse means
    /// the menu then.
    pub fn hold(&mut self, still: bool) {
        if self.holds != still {
            self.holds = still;
            if still {
                self.game.open(Menu::Pause);
            } else {
                self.key(Key::Escape, true);
                self.key(Key::Escape, false);
            }
            self.frames(1);
        }
        let stands = self.scene().pace.paused;
        assert_eq!(
            stands, still,
            "the time goes on in the pause, or stands without one"
        );
    }

    /// Draws until all that is seen is there.
    pub fn settle(&mut self) {
        let mut calm = 0;
        for _ in 0..4000 {
            self.frames(1);
            let waiting = self.play().stage.progress().1;
            let busy = self.game.renderer().resources.holdings().busy;
            calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
            if calm > 8 {
                return;
            }
            if waiting > 0 {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        println!("the surroundings weren't there in time");
    }

    /// Changes what is seen of the world from now on. Nothing: it is seen as it is.
    pub fn change(&mut self, change: Option<Change>) {
        *self.changes.lock().expect("no panic") = change;
    }

    /// A command as from a key which is pressed for so many seconds.
    pub fn command(&mut self, command: Command, seconds: f64) {
        for phase in [Phase::Press, Phase::Release] {
            self.play().act(Act::Input(InputEvent::new(command, phase)));
            self.pass(if phase == Phase::Press { seconds } else { 0.1 });
        }
    }

    pub fn key(&mut self, key: Key, pressed: bool) {
        self.game.event(Event::Key(key, pressed));
        self.frames(1);
    }

    /// Looks at a place from another one.
    pub fn look(&mut self, from: DVec3, at: DVec3) {
        let way = at - from;
        self.play().look_from(Bookmark {
            position: from,
            yaw: way.x.atan2(way.z),
            pitch: way.y.atan2(way.x.hypot(way.z)),
        });
        self.frames(2);
    }

    /// Turns the head of the player, who sits at the controls, to a place, as the mouse does it, and gives the pointer back. False when the head
    /// doesn't turn so far.
    pub fn face(&mut self, at: DVec3) -> bool {
        self.play().camera.set_view(View::Eyes);
        self.frames(2);
        self.toggle_pointer();
        // radians for a pixel, as it comes out of the first moves
        let mut gain = 0.002;
        let mut left = f64::INFINITY;
        for _ in 0..24 {
            let (aside, up) = self.off(at);
            left = aside.hypot(up);
            if left < 0.01 {
                break;
            }
            let step = |angle: f64| (angle / gain).clamp(-400.0, 400.0);
            let (x, y) = (step(aside), step(up));
            self.game.event(Event::Mouse(x, y));
            self.frames(3);
            let (now, _) = self.off(at);
            if x.abs() > 20.0 && (aside - now).abs() > 1e-4 {
                gain = ((aside - now) / x).abs().clamp(1e-4, 0.05);
            }
        }
        self.toggle_pointer();
        left < 0.05
    }

    fn toggle_pointer(&mut self) {
        self.key(Key::LeftAlt, true);
        self.key(Key::LeftAlt, false);
    }

    /// How far a place is to the right of the middle of the picture and below it, radians.
    fn off(&mut self, at: DVec3) -> (f64, f64) {
        let shot = self.play().shot();
        let (way, ahead) = (at - shot.position, shot.rotation * DVec3::NEG_Z);
        let turn = |way: DVec3| (way.x.atan2(way.z), way.y.atan2(way.x.hypot(way.z)));
        let ((yaw, pitch), (own, height)) = (turn(way), turn(ahead));
        let aside =
            (own - yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        (aside, height - pitch)
    }

    /// The middle button of the mouse, which brings things nearer.
    pub fn zoom(&mut self, nearer: bool) {
        self.key(Key::MouseMiddle, nearer);
        self.frames(30);
    }

    /// Where the eyes of the player are.
    pub fn eyes(&mut self) -> DVec3 {
        let scene = self.scene();
        let player = scene.player.expect("somebody plays");
        let frame = scene.pose(player.frame).expect("their vehicle is there");
        frame.to_parent(player.eyes.position)
    }

    /// The picture of now. `RSZ_APP_PICTURES` names a folder which gets it, too.
    pub fn picture(&mut self, name: &str) -> Image {
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("a picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            save(&image, &Path::new(&folder).join(format!("{name}.png")));
        }
        image
    }

    /// Where a place is in the picture, pixels. Nothing behind the camera.
    pub fn point(&mut self, place: DVec3) -> Option<Vec2> {
        let (width, height) = (self.size.0 as f32, self.size.1 as f32);
        let half = self.half / self.play().camera.zoom();
        let shot = self.play().shot();
        let seen = (shot.rotation.inverse() * (place - shot.position)).as_vec3();
        (seen.z < -0.01).then(|| {
            let at = Vec2::new(seen.x, -seen.y) / (-seen.z * half);
            (at * height + Vec2::new(width, height)) * 0.5
        })
    }

    /// The area around places, a little larger, as far as it is in the picture.
    pub fn area(&mut self, places: &[DVec3]) -> Option<Area> {
        let mut area: Option<Area> = None;
        for place in places {
            let point = self.point(*place)?;
            let [low, high] = area.unwrap_or([point; 2]);
            area = Some([low.min(point), high.max(point)]);
        }
        let [low, high] = area?;
        let size = Vec2::new(self.size.0 as f32, self.size.1 as f32);
        let area = [
            (low - 6.0).clamp(Vec2::ZERO, size),
            (high + 6.0).clamp(Vec2::ZERO, size),
        ];
        (area[1] - area[0]).cmpgt(Vec2::ONE).all().then_some(area)
    }

    /// All of the picture.
    pub fn whole(&self) -> Area {
        [Vec2::ZERO, Vec2::new(self.size.0 as f32, self.size.1 as f32)]
    }
}

pub fn save(image: &Image, path: &Path) {
    let png = image.to_png().expect("a png");
    std::fs::write(path, png).expect("a file");
}

/// The pixels of an area.
pub fn texels(image: &Image, area: Area) -> impl Iterator<Item = [u8; 4]> {
    let [low, high] = area.map(|corner| corner.as_uvec2());
    let width = image.width;
    let columns = low.x..high.x.min(width);
    (low.y..high.y.min(image.height)).flat_map(move |row| {
        columns.clone().map(move |column| {
            let at = ((row * width + column) * 4) as usize;
            let texel = &image.rgba[at..at + 4];
            [texel[0], texel[1], texel[2], texel[3]]
        })
    })
}

/// How many pixels of an area are clearly others.
pub fn changed(a: &Image, b: &Image, area: Area) -> usize {
    changed_by(a, b, area, CLEARLY)
}

/// How many pixels of an area have a colour which is another by more than this, of 255.
pub fn changed_by(a: &Image, b: &Image, area: Area, by: u8) -> usize {
    let both = texels(a, area).zip(texels(b, area));
    both.filter(|(a, b)| (0..3).any(|part| a[part].abs_diff(b[part]) > by))
        .count()
}

/// The mean brightness of an area, 0 to 255.
pub fn brightness(image: &Image, area: Area) -> f64 {
    let (mut sum, mut count) = (0.0, 0.0);
    for texel in texels(image, area) {
        sum += texel[..3].iter().map(|part| f64::from(*part)).sum::<f64>() / 3.0;
        count += 1.0;
    }
    sum / f64::max(count, 1.0)
}

/// How much blue an area has for its red: less is warmer.
pub fn tone(image: &Image, area: Area) -> f64 {
    let (mut red, mut blue) = (0.0, 0.0);
    for texel in texels(image, area) {
        red += f64::from(texel[0]);
        blue += f64::from(texel[2]);
    }
    blue / f64::max(red, 1.0)
}

/// How far the pixels of an area are from its mean brightness, 0 to 255: with nothing but a wall before the eyes it is hardly more than 0.
pub fn spread(image: &Image, area: Area) -> f64 {
    let mean = brightness(image, area);
    let (mut sum, mut count) = (0.0, 0.0);
    for texel in texels(image, area) {
        let bright = texel[..3].iter().map(|part| f64::from(*part)).sum::<f64>() / 3.0;
        sum += (bright - mean).powi(2);
        count += 1.0;
    }
    f64::sqrt(sum / f64::max(count, 1.0))
}
