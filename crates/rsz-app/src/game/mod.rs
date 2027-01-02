// SPDX-License-Identifier: MPL-2.0
//! The game without its window: what happens goes in as [`Event`]s, pictures come out, and what the window has to do is in [`Wants`].
//! So it runs the same behind a window, for pictures without one, and in tests.

mod apart;
mod card;
mod frames;
mod friends;
mod hands;
mod headset;
mod hours;
mod postcard;
mod show;
mod together;
mod windows;

pub use frames::Step;
pub use show::scale_for;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{
    Action, Command, Context, HeadTracking, Input, InputConfig, Key, PadState, Phase, PlayerAction, Tick,
};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::saves::SaveKind;
use rsz_launcher_core::settings::Settings;
use rsz_launcher_core::text::{Language, Message};
use rsz_render::{Gpu, Renderer};
use rsz_vfs::UserDir;

use crate::clipboard::Clipboard;
use crate::content::{LoadFailure, Stage, Wish};
use crate::devices::{self, Devices};
use crate::discord::Status;
use crate::live::LiveWeather;
use crate::loader::{Files, Loader, Preview};
use crate::play::{Play, Told};
use crate::screens::pages::Page;
use crate::screens::{Ask, Menu, drive, hud, keys, settings, weather};
use crate::session::voice::Speech;
use crate::session::{Again, SessionAct, SessionScene, Ways, screens as session};
use crate::settings::wishes::Wishes;
use crate::shell::guard::CardGuard;
use crate::sound::{Details, Mixing, Sound};
use crate::text::{say, say_with, say_with_message};
use crate::ui::canvas::Slot;
use crate::ui::paint::Painter;
use crate::ui::{Ui, UiInput};
use crate::world::{Act, News, WorldMaker};
use card::made_for;

/// The view stands still while the mouse moves by no more than this, pixels.
const STEADY: f64 = 2.0;

/// What a window tells the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A key or a button of the mouse went down or up.
    Key(Key, bool),
    /// Letters were typed.
    Text(String),
    /// The mouse was moved by so many counts, right and down.
    Mouse(f64, f64),
    /// The pointer is here, pixels.
    Pointer(Vec2),
    /// The pointer left the window.
    PointerGone,
    /// Notches of the wheel, away from the player being positive.
    Wheel(f32),
    /// The window has the keyboard, or lost it.
    Focus(bool),
    /// The player wants the window closed.
    Close,
}

/// What the window has to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wants {
    /// The game is over.
    pub quit: bool,
    /// The pointer is hidden and held.
    pub grab: bool,
    /// The settings of the window changed: its mode, its size, whether it waits for the screen.
    pub window: bool,
    /// Between a window and the full screen.
    pub toggle_full_screen: bool,
}

/// What the game is begun with.
pub struct Begin {
    /// Where the files come from.
    pub files: Files,
    /// What to load.
    pub wish: Wish,
    /// What makes the world of it.
    pub maker: Box<dyn WorldMaker>,
    /// The player wants the weather there is now, and is asked for leave when the game begins.
    pub live_weather: bool,
}

/// How the game is set up.
pub struct Setup {
    /// The settings of the player, as they are saved.
    pub settings: Settings,
    /// Those which hold for this run alone, over the ones which are saved: by their ids.
    pub lent: Vec<(String, serde_json::Value)>,
    /// Where they are saved.
    pub settings_dir: Option<UserDir>,
    /// The keys.
    pub keys: InputConfig,
    /// What of the settings is left out.
    pub safe_mode: SafeMode,
    /// Where files which can be made again are kept.
    pub cache: Option<UserDir>,
    /// Where pictures go.
    pub pictures: Option<UserDir>,
    /// The language of the system, as `pl_PL`.
    pub system_language: Option<String>,
    /// The sound, if there is to be any.
    pub sound: bool,
    /// The world is stepped by a thread of its own. Without it every picture is a step in time, for pictures which come out the same.
    pub threaded: bool,
}

enum State {
    Loading(Loader),
    Surroundings(Loader, Box<Play>),
    Playing(Box<Play>),
    Failed(Message),
    Over,
}

/// How far the game has got, for the mark of the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Progress {
    /// Something is loaded.
    Loading,
    /// The player plays.
    Playing,
}

/// Averages of the last pictures, for the corner.
#[derive(Clone, Copy, Debug, Default)]
struct Meter {
    seconds: f64,
    work: f64,
    worst: f64,
    since: f64,
    /// Share of the frames which had a picture made before them.
    made: f64,
}

/// The file of a picture which was saved, or why it wasn't.
type Saved = Result<PathBuf, String>;

/// The game.
pub struct Game {
    renderer: Renderer,
    painter: Painter,
    ui: Ui,
    sound: Option<Sound>,
    setup: Setup,
    settings: Settings,
    /// What of the picture is chosen beside them.
    wishes: Wishes,
    input: Input,
    head: HeadTracking,
    headgear: headset::Headgear,
    devices: Devices,
    devices_state: devices::screen::State,
    /// Another program stopped the time.
    halted: bool,
    state: State,
    live: LiveWeather,
    menus: Vec<Menu>,
    settings_state: settings::State,
    keys_state: Option<keys::State>,
    weather_state: weather::State,
    /// The weather of this scenery is that of now, and its clock too unless the player wants another.
    goes_by_the_clock: bool,
    windows: windows::Windows,
    /// The pages of the settings other parts of the game gave.
    pages: Vec<Box<dyn Page>>,
    toasts: hud::Toasts,
    preview: Preview,
    /// The picture of the loading still goes over into the world.
    opens: bool,
    pending: UiInput,
    pointer: Option<Vec2>,
    modifiers: rsz_input::Modifiers,
    focused: bool,
    /// The game stands still since the player went to another program, and goes on when they return.
    left_alone: bool,
    wants: Wants,
    numbers: bool,
    meter: Meter,
    /// The frame which was told of last, for the corner.
    stats: rsz_render::Stats,
    picture: Option<bool>,
    saving: Vec<JoinHandle<()>>,
    saved: (Sender<Saved>, Receiver<Saved>),
    speed: f64,
    pictures: u64,
    ways: Ways,
    session_state: session::State,
    speech: Speech,
    clipboard: Clipboard,
    /// Seconds since the drive was saved last.
    unsaved: f64,
    /// What is done once the drive is saved.
    after: friends::After,
    saved_and_over: bool,
    /// Why the session is over.
    over: Option<Message>,
    size: (u32, u32),
    /// Seconds since there was a picture.
    unseen: f64,
    /// The graphics card is lost, and there is no other one yet.
    without_card: bool,
    /// The player knows that the card has run out of memory.
    full_told: bool,
    /// All is made anew because of that, and not since the card was lost.
    makes_room: bool,
    /// On-disk guard against graphics driver crashes, for clearing records on player request.
    guard: Option<Arc<CardGuard>>,
    /// Effects whose omission has already been announced to the player in this session.
    left_out_told: Vec<&'static str>,
    /// Whether drives have a picture taken for the launcher when they begin, and that of this one.
    takes_postcards: bool,
    postcard: postcard::Postcard,
    /// What friends see in Discord, if they may.
    status: Option<Status>,
    since_status: f64,
    /// The time at Steam, if it is counted.
    counted: hours::Counted,
    /// The session the player chose there, until they say whether they mean it.
    chosen: Option<friends::Chosen>,
    /// The drive is saved, and the player goes to this session.
    goes: Option<friends::Chosen>,
    /// Optional phone / tablet local-network view (off by default).
    phone: crate::phone::Phone,
    /// What stands in windows beside that of the game.
    apart: apart::Apart,
    /// Who is asked for the weather of now.
    weather_service: crate::live::Service,
    /// The scenery which is loaded begins with a pause.
    waits: bool,
}

/// A drive whose world has gone on for less has only begun \[s\].
const FIRST_MOMENTS: f64 = 1.0;

/// Where the weather of now is asked for: at the vehicle the player drives, or where they look from.
fn live_place(play: &Play) -> DVec3 {
    let scene = play.scene();
    let player = scene.player.filter(|_| scene.drives || scene.stands);
    let vehicle = player.and_then(|player| scene.pose(player.frame));
    vehicle.map_or(play.shot().position, |pose| pose.position)
}

impl Game {
    /// Begins to load. The graphics card has to be there already.
    pub fn new(gpu: &Gpu, setup: Setup, begin: Begin) -> Result<Self, Message> {
        let settings = crate::settings::lend(setup.settings.clone(), &setup.lent);
        let settings = crate::settings::safe(settings, setup.safe_mode);
        let wishes = match (&setup.settings_dir, setup.safe_mode) {
            (Some(dir), SafeMode::Off) => Wishes::load(dir),
            _ => Wishes::default(),
        };
        let scenery = begin.wish.scenery.clone();
        let loader = Loader::start_with(
            begin.files,
            crate::settings::loading(begin.wish, &settings),
            crate::settings::trees(&settings),
            begin.maker,
        )
        .map_err(|error| {
            tracing::error!(%error, "no thread for the loading");
            say("fault.broken")
        })?;
        let windows = windows::Windows::new(setup.settings_dir.as_ref());
        let apart = apart::Apart::new(setup.settings_dir.as_ref());
        let mut game = Self {
            renderer: Renderer::new(gpu, made_for(gpu, &settings, &wishes)),
            painter: Painter::new(gpu),
            ui: Ui::default(),
            sound: setup.sound.then(|| Sound::new(None)),
            head: HeadTracking::new(setup.keys.head.clone()),
            headgear: headset::Headgear::default(),
            devices: Devices::new(&setup.keys, setup.settings_dir.clone()),
            devices_state: devices::screen::State::default(),
            halted: false,
            input: Input::new(setup.keys.clone()),
            live: LiveWeather::new(None, crate::live::service()),
            weather_service: crate::live::service(),
            waits: false,
            setup,
            settings,
            wishes,
            state: State::Loading(loader),
            menus: Vec::new(),
            settings_state: settings::State::default(),
            keys_state: None,
            weather_state: weather::State::new(begin.live_weather),
            goes_by_the_clock: false,
            windows,
            pages: Vec::new(),
            toasts: hud::Toasts::default(),
            preview: Preview {
                title: scenery,
                ..Preview::default()
            },
            opens: false,
            pending: UiInput::default(),
            pointer: None,
            modifiers: rsz_input::Modifiers::NONE,
            focused: true,
            left_alone: false,
            wants: Wants::default(),
            numbers: false,
            meter: Meter::default(),
            stats: rsz_render::Stats::default(),
            picture: None,
            saving: Vec::new(),
            saved: channel(),
            speed: 1.0,
            pictures: 0,
            ways: Ways::default(),
            session_state: session::State::default(),
            speech: Speech::new(),
            clipboard: Clipboard::default(),
            unsaved: 0.0,
            after: friends::After::GoesOn,
            saved_and_over: false,
            over: None,
            size: (0, 0),
            unseen: 0.0,
            without_card: false,
            full_told: false,
            makes_room: false,
            guard: None,
            left_out_told: Vec::new(),
            takes_postcards: false,
            postcard: postcard::Postcard::default(),
            status: None,
            since_status: 0.0,
            counted: hours::Counted::default(),
            chosen: None,
            goes: None,
            phone: crate::phone::Phone::default(),
            apart,
        };
        game.input.set_context(Context::Walking);
        game.take_settings();
        Ok(game)
    }

    /// How drives are saved and gone on with, and a session found again.
    pub fn set_ways(&mut self, ways: Ways) {
        self.ways = ways;
    }

    /// Gives the game the driver crash guard so the player can clear crash records with one press.
    pub fn set_guard(&mut self, guard: Arc<CardGuard>) {
        self.guard = Some(guard);
    }

    /// Effects left out because the graphics driver crashed while preparing them.
    pub fn left_out(&self) -> &[&'static str] {
        self.renderer.left_out()
    }

    /// Clears recorded driver crashes and retries every left-out effect immediately.
    pub fn retry_effects(&mut self) {
        if let Some(guard) = &self.guard {
            guard.forget();
        }
        self.renderer.retry_effects(self.of_renderer());
        self.left_out_told.clear();
        if self.renderer.left_out().is_empty() {
            self.toasts.say(say("say.effects_retried"));
        } else {
            self.tell_left_out();
        }
    }

    /// Informs the player about any newly left-out graphics effects.
    fn tell_left_out(&mut self) {
        let added: Vec<&'static str> = self
            .renderer
            .left_out()
            .iter()
            .copied()
            .filter(|name| !self.left_out_told.contains(name))
            .collect();
        if added.is_empty() {
            return;
        }
        self.left_out_told.extend(&added);
        let names = rsz_launcher_core::run::effects_message(&added);
        tracing::warn!(effects = %names.en, "graphics effects left out after earlier driver crashes");
        self.toasts.say(say_with_message("say.left_out", "names", &names));
    }

    /// Begins another drive in place of this one, or the same session again.
    fn begin_again(&mut self, again: &Again) {
        let Some(begin) = self.ways.again.clone() else {
            return;
        };
        // the one which is played ends first: a session says goodbye, and the memory is needed
        self.state = State::Over;
        self.phone.stop();
        self.menus.clear();
        let gpu = self.renderer.gpu.clone();
        self.renew_renderer(&gpu);
        (self.over, self.unsaved, self.speed) = (None, 0.0, 1.0);
        self.after = friends::After::GoesOn;
        self.saved_and_over = false;
        self.session_state = session::State::default();
        self.windows = windows::Windows::new(self.setup.settings_dir.as_ref());
        self.halted = false;
        self.toasts = hud::Toasts::default();
        self.input.set_suspended(false);
        self.input.set_context(Context::Walking);
        self.ways.visits = matches!(again, Again::Join(_) | Again::Visit(_));
        let loader = begin(again).and_then(|begin| {
            self.weather_state = weather::State::new(begin.live_weather);
            self.preview = Preview {
                title: begin.wish.scenery.clone(),
                ..Preview::default()
            };
            self.show_preview();
            Loader::start_with(
                begin.files,
                crate::settings::loading(begin.wish, &self.settings),
                crate::settings::trees(&self.settings),
                begin.maker,
            )
            .map_err(|error| {
                tracing::error!(%error, "no thread for the loading");
                say("fault.broken")
            })
        });
        self.state = match loader {
            Ok(loader) => State::Loading(loader),
            Err(message) => State::Failed(message),
        };
    }

    /// The session which is played, as it was shown last.
    fn session(&self) -> Option<&Arc<SessionScene>> {
        match &self.state {
            State::Playing(play) => play.scene().session.as_ref(),
            _ => None,
        }
    }

    /// The settings in force.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The language.
    pub fn language(&self) -> Language {
        self.settings.language(self.setup.system_language.as_deref())
    }

    /// The sound, for the window to open its output.
    pub fn sound(&mut self) -> Option<&mut Sound> {
        self.sound.as_mut()
    }

    /// What is played, once it is.
    pub fn play(&mut self) -> Option<&mut Play> {
        match &mut self.state {
            State::Playing(play) => Some(play),
            _ => None,
        }
    }

    /// The optional phone / tablet view (off by default).
    pub fn phone(&mut self) -> &mut crate::phone::Phone {
        &mut self.phone
    }

    /// The renderer, for measuring.
    pub fn renderer(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// What is played, if anything is, and the renderer: both know how long their parts of the last picture took.
    pub fn measured(&self) -> (Option<&Play>, &Renderer) {
        let play = match &self.state {
            State::Playing(play) => Some(play),
            _ => None,
        };
        (play.map(|play| &**play), &self.renderer)
    }

    /// How many seconds of the world go by in a second, as the panel of the weather sets it. With the clock of now there is one.
    pub fn set_speed(&mut self, speed: f64) {
        if self.weather_state.locked && speed != 1.0 {
            self.toasts.say(say("weather.clock_locked"));
            return;
        }
        self.speed = speed;
    }

    /// Who is asked for the weather of now, for a scenery loaded from now on: the service on the internet unless another one is given.
    pub fn set_weather_service(&mut self, service: crate::live::Service) {
        self.weather_service = service;
    }

    /// The numbers of the last picture.
    pub fn stats(&self) -> &rsz_render::Stats {
        &self.stats
    }

    /// How many pictures there were.
    pub fn pictures(&self) -> u64 {
        self.pictures
    }

    /// How far it has got. Nothing when it is over.
    pub fn progress(&self) -> Option<Progress> {
        match self.state {
            State::Loading(_) | State::Surroundings(..) => Some(Progress::Loading),
            State::Playing(_) => Some(Progress::Playing),
            State::Failed(_) | State::Over => None,
        }
    }

    /// Why there is nothing to play.
    pub fn fault(&self) -> Option<&Message> {
        match &self.state {
            State::Failed(message) => Some(message),
            _ => None,
        }
    }

    /// What the window has to do. What is done once is told once.
    pub fn take_wants(&mut self) -> Wants {
        let is_free = self.menus.iter().all(|menu| menu.is_window());
        let grabs = matches!(self.state, State::Playing(_)) && is_free && self.focused;
        let wants = Wants {
            grab: grabs && self.input.is_cursor_grabbed(),
            quit: matches!(self.state, State::Over),
            ..self.wants
        };
        self.wants = Wants::default();
        wants
    }

    /// Opens a screen, as the player would.
    pub fn open(&mut self, menu: Menu) {
        self.left_alone = false;
        if self.menus.is_empty() && menu.is_window() {
            // the train is driven on beside it, only the mouse is needed
            self.windows.hides_cursor = !self.input.is_cursor_shown();
            self.input.show_cursor(true);
        } else if !menu.is_window() {
            self.input.set_suspended(true);
            if let State::Playing(play) = &mut self.state {
                play.let_go();
            }
        }
        match menu {
            Menu::Pause | Menu::Quit | Menu::Drive => self.windows.report = None,
            Menu::Keys => self.keys_state = Some(keys::State::new(self.input.config().clone())),
            Menu::Settings => {
                self.settings_state = settings::State::default();
                if let Some(sound) = &self.sound {
                    sound.list_devices();
                }
            }
            Menu::Drives => self.list_drives(),
            Menu::Devices => self.look_for_ports(),
            _ => {}
        }
        self.menus.push(menu);
    }

    fn close_menu(&mut self) {
        let closed = self.menus.pop();
        if self.menus.last().is_none_or(|menu| menu.is_window()) {
            self.input.set_suspended(false);
        }
        if self.menus.is_empty() {
            if closed.is_some_and(Menu::is_window) {
                self.leave_windows();
            } else {
                self.resume();
            }
        }
    }

    /// The last window closed: the mouse is what it was before.
    fn leave_windows(&mut self) {
        if std::mem::take(&mut self.windows.hides_cursor) {
            self.input.show_cursor(false);
        }
    }

    /// Shows the times of the frames or hides them.
    pub fn show_numbers(&mut self, shown: bool) {
        self.numbers = shown;
        self.renderer.measure(shown);
    }

    /// Whether the world goes on before the eyes of the player, so that there is something between two pictures of it.
    pub fn goes_on(&self) -> bool {
        let State::Playing(play) = &self.state else {
            return false;
        };
        let pace = play.scene().pace;
        !pace.paused && pace.speed != 0.0 && self.menus.iter().all(|menu| menu.is_window())
    }

    /// The settings of the renderer, by all the player chose.
    fn of_renderer(&self) -> rsz_render::Settings {
        self.for_eyes(made_for(&self.renderer.gpu, &self.settings, &self.wishes))
    }

    /// What of the picture is chosen beside the settings.
    pub fn wishes(&self) -> &Wishes {
        &self.wishes
    }

    /// Changes a wish for the picture by its id.
    fn wish(&mut self, id: &str, value: &serde_json::Value) {
        if self.wishes.set(id, value) {
            self.keep_wishes();
        } else {
            tracing::warn!("{id} doesn't take {value}");
        }
    }

    /// The wishes for the picture hold from now on, and for the next games.
    fn keep_wishes(&mut self) {
        if let Some(dir) = &self.setup.settings_dir
            && let Err(error) = self.wishes.save(dir)
        {
            tracing::warn!("the settings of the picture can't be saved: {error}");
        }
        self.take_settings();
    }

    fn take_settings(&mut self) {
        let interface = &self.settings.interface;
        let (scale, ground) = (interface.scale as f32, interface.background as f32);
        self.ui.set_look(self.language(), scale, ground);
        self.renderer.set_settings(self.of_renderer());
        self.set_seat_height();
        let volumes = crate::settings::volumes(&self.settings);
        let details = Details::of(&self.settings, self.language());
        if let Some(sound) = &mut self.sound {
            sound.set_volumes(&volumes);
            sound.set_mixing(&Mixing::of(&self.settings));
            sound.set_details(&details);
        }
        self.take_apart_settings();
        self.allow_friends();
        self.allow_hours();
        self.phone
            .configure(self.settings.general.phone_view, self.settings.general.phone_port);
        if !self.settings.general.live_weather {
            // who takes the leave back is asked anew
            self.live.allow(false);
        }
        self.live
            .set_interval(self.settings.general.live_weather_interval.into());
        self.weather_state.locked = self.goes_by_the_clock;
        self.weather_state.locked &= self.settings.general.live_weather_clock;
        if self.weather_state.locked {
            self.speed = 1.0;
        }
        let reach = crate::settings::reach(&self.settings);
        let own = crate::settings::own(&self.settings);
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            play.stage.set_reach(&mut self.renderer, reach);
            play.act(Act::Own(own));
            play.set_cab_shake(self.settings.general.cab_shake);
            play.set_fireworks(self.settings.graphics.fireworks);
        }
    }

    fn set(&mut self, change: impl FnOnce(&mut Settings) -> rsz_launcher_core::text::Result<()>) {
        let whole = self.setup.settings.clone();
        let (before, rules) = (whole.graphics.clone(), whole.realism.clone());
        if let Err(failure) = change(&mut self.setup.settings) {
            tracing::warn!("{failure}");
            return;
        }
        // what the player changes by hand holds, also in the safe mode and over what was lent
        let now = &self.setup.settings;
        self.setup.lent.retain(|(id, _)| now.get(id) == whole.get(id));
        let lent = crate::settings::lend(now.clone(), &self.setup.lent);
        self.settings = if self.setup.safe_mode == SafeMode::Off {
            lent
        } else {
            let mut settings = crate::settings::safe(lent, self.setup.safe_mode);
            settings.graphics.window = self.setup.settings.graphics.window;
            settings
        };
        let now = &self.setup.settings.graphics;
        self.wants.window |= (
            before.window,
            before.width,
            before.height,
            before.vsync,
            before.monitor,
            before.frame_generation,
        ) != (
            now.window,
            now.width,
            now.height,
            now.vsync,
            now.monitor,
            now.frame_generation,
        );
        if let Some(dir) = &self.setup.settings_dir
            && let Err(failure) = self.setup.settings.save(dir)
        {
            tracing::warn!("the settings can't be saved: {failure}");
        }
        self.take_settings();
        if before.headset != self.setup.settings.graphics.headset {
            self.switch_headset(self.settings.graphics.headset);
        }
        if rules != self.setup.settings.realism {
            self.use_rules();
        }
    }

    /// Something happened.
    pub fn event(&mut self, event: Event) {
        let plays = matches!(self.state, State::Playing(_));
        let window = plays && self.menus.last().is_some_and(|menu| menu.is_window());
        let in_menu = !plays || !self.menus.is_empty() && !window;
        match event {
            Event::Key(key, pressed) => {
                let for_window = window && self.is_for_window(key);
                if !self.window_key(key, pressed) {
                    self.key(key, pressed, in_menu || for_window);
                }
            }
            Event::Text(text) => {
                if in_menu || window && self.ui.is_writing() {
                    self.pending.typed.push_str(&text);
                }
            }
            Event::Mouse(x, y) => {
                if !in_menu {
                    self.input.mouse_moved(x, y);
                    // without the cursor another control may be in the middle of the picture now
                    if !self.input.is_cursor_shown() && x.hypot(y) > STEADY {
                        self.devices.wheel = None;
                    }
                }
            }
            Event::Pointer(at) => self.pointer = Some(at),
            Event::PointerGone => self.pointer = None,
            Event::Wheel(notches) => {
                if in_menu || window && self.pointed().is_some_and(|at| self.ui.is_covered(at)) {
                    self.pending.wheel += notches;
                } else {
                    self.scroll(notches);
                }
            }
            Event::Focus(focused) => {
                self.focused = focused;
                if !focused {
                    self.input.focus_lost();
                    self.modifiers = rsz_input::Modifiers::NONE;
                    self.pending.held = false;
                    if let State::Playing(play) = &mut self.state {
                        play.let_go();
                    }
                    self.pause_in_background();
                } else {
                    self.come_back();
                }
            }
            Event::Close => {
                if in_menu && !matches!(self.state, State::Playing(_)) || self.menus.contains(&Menu::Quit) {
                    self.quit();
                } else {
                    self.open(Menu::Quit);
                }
            }
        }
    }

    fn quit(&mut self) {
        if let State::Loading(loader) | State::Surroundings(loader, _) = &self.state {
            loader.stop();
        }
        self.end_drive();
        self.state = State::Over;
    }

    /// Asks for a picture of the next frame, with the interface or without it.
    pub fn take_picture(&mut self, with_interface: bool) {
        self.picture = Some(with_interface);
    }

    fn poll(&mut self, seconds: f64, pads: &[PadState]) {
        let tick = Tick {
            dt: seconds,
            real_dt: seconds,
        };
        let cab = match &self.state {
            State::Playing(play) => play.scene().cab.clone(),
            _ => None,
        };
        let cab = cab.unwrap_or_default();
        if let Some(request) = self.input.take_pick_request() {
            // a click on a lever or a button: from now on the mouse holds it
            let control = match &mut self.state {
                State::Playing(play) => {
                    let touches = request.button == rsz_input::MouseButton::Left && play.touch();
                    if touches { None } else { play.control() }
                }
                _ => None,
            };
            self.input.picked(request, control.as_deref(), &cab.controls);
        }
        let mut desk = cab.desk.clone();
        if let (Some(desk), State::Playing(play)) = (&mut desk, &self.state) {
            desk.paused = play.scene().pace.paused;
        }
        let events = self.input.poll(tick, pads, &cab.controls, desk.as_ref());
        self.serve_devices(&cab, desk.as_ref(), seconds, pads);
        let mut opens = false;
        let (mut map, mut conducts) = (false, false);
        for event in events {
            if event.action == Action::Command(Command::PauseToggle) {
                opens |= event.phase == Phase::Press;
                continue;
            }
            if self.session_key(&event) {
                continue;
            }
            if event.action == Action::Player(PlayerAction::RecenterHead) {
                if !self.recentre_headset(event.phase) {
                    self.recenter_head(event.phase);
                }
                continue;
            }
            if event.action == Action::Player(PlayerAction::Map) {
                map |= event.phase == Phase::Press;
                continue;
            }
            if event.action == Action::Player(PlayerAction::Conductor) {
                conducts |= event.phase == Phase::Press;
                continue;
            }
            if let State::Playing(play) = &mut self.state {
                play.input(&event);
            }
        }
        self.follow_headset(seconds);
        let mut head = self.head.poll(seconds, pads);
        let is_worn = self.is_worn();
        if is_worn {
            // the head itself is known, and no camera has to guess it
            head = rsz_input::HeadPose::default();
        }
        if let State::Playing(play) = &mut self.state {
            let settings = self.head.settings();
            let window =
                (settings.enabled && settings.window && !is_worn).then_some(settings.window_distance);
            play.set_head(head, window);
            play.set_holding(self.input.is_control_held());
        }
        if map && matches!(self.state, State::Playing(_)) {
            self.toggle_window(Menu::Map);
        }
        if conducts && matches!(self.state, State::Playing(_)) {
            self.toggle_window(Menu::Conductor);
        }
        if opens && self.menus.is_empty() && matches!(self.state, State::Playing(_)) {
            self.open(Menu::Pause);
        }
    }

    /// The loading, the world, and what they tell.
    fn go_on(&mut self, seconds: f64) {
        let mut begins = false;
        self.state = match std::mem::replace(&mut self.state, State::Over) {
            State::Surroundings(loader, mut play) if self.without_card => {
                play.go_on(seconds);
                State::Surroundings(loader, play)
            }
            State::Loading(loader) if !self.without_card => self.load(loader),
            State::Surroundings(loader, mut play) => {
                play.update(&mut self.renderer, seconds, true);
                let (share, done) = play.surroundings(&self.renderer, seconds);
                if !self.postcard.is_taken() {
                    loader.watch().at(Stage::Surroundings, share);
                }
                if (done || self.postcard.is_taken()) && !self.waits_for_postcard(&mut play) {
                    play.begin(self.setup.threaded);
                    // pictures which are to come out the same begin with the world
                    self.opens = self.setup.threaded;
                    play.let_in(self.devices.board());
                    tracing::info!("one can play");
                    begins = true;
                    self.tell_left_out();
                    if self.weather_state.asks_leave && self.settings.general.live_weather {
                        // the player has agreed already, here or in the launcher
                        self.weather_state.asks_leave = false;
                        self.live.allow(true);
                    } else if self.weather_state.asks_leave {
                        self.menus.push(Menu::Weather);
                    }
                    State::Playing(play)
                } else {
                    State::Surroundings(loader, play)
                }
            }
            State::Playing(mut play) => {
                let pauses = self.menus.iter().any(|menu| menu.pauses());
                play.set_pace(crate::world::Pace {
                    paused: pauses || self.halted || self.without_card,
                    speed: self.speed,
                });
                if self.live.is_on() {
                    self.live.follow(live_place(&play));
                    if let Some(command) = self.live.poll(!pauses) {
                        play.act(Act::Weather(command));
                    }
                }
                if self.without_card {
                    play.go_on(seconds);
                } else {
                    play.update(&mut self.renderer, seconds, false);
                }
                self.tell_left_out();
                let missing = play.displays_mut().take_missing();
                if !missing.is_empty() {
                    let script = missing.join(", ");
                    self.toasts
                        .say(say_with("say.scripts_missing", &[("script", &script)]));
                }
                self.follow_windows(&mut play, seconds);
                if self.phone.is_on() && self.over.is_none() {
                    let (is_open, language) = (self.menus.contains(&Menu::Phone), self.language());
                    self.phone
                        .update(&mut play, self.input.config(), language, is_open);
                }
                self.tell(&mut play);
                self.keep(&mut play, if pauses { 0.0 } else { seconds });
                if self.saved_and_over {
                    State::Over
                } else if play.is_running() {
                    State::Playing(play)
                } else {
                    State::Failed(say("fault.world_stopped"))
                }
            }
            other => other,
        };
        // it listens only while something is played; the next drive has other secrets and other screens
        if self.phone.is_running() && (self.over.is_some() || !matches!(self.state, State::Playing(_))) {
            self.phone.stop();
        }
        if begins {
            self.pause_at_the_beginning();
            // the window may have been left while all this was loaded
            self.pause_in_background();
        }
        if self.goes.is_some() && !self.without_card {
            self.chosen = self.goes.take();
            self.visit();
        }
    }

    fn load(&mut self, loader: Loader) -> State {
        if let Some(preview) = loader.take_preview() {
            self.preview = preview;
            self.show_preview();
        }
        match loader.result() {
            None => State::Loading(loader),
            Some(Ok(loaded)) => {
                if self.sound.is_some() {
                    // from now on sounds are looked for in the files of the game
                    self.renew_sound(&loaded.content.files);
                }
                // in the session of somebody else the weather is theirs
                self.live = self.live_weather(&loaded.content);
                self.live
                    .set_interval(self.settings.general.live_weather_interval.into());
                self.waits = loaded.content.begins_paused;
                let weather = &loaded.content.weather;
                let is_live = weather.choice == rsz_weather::Choice::Live;
                self.goes_by_the_clock = is_live && weather.place.is_some();
                self.weather_state.locked =
                    self.goes_by_the_clock && self.settings.general.live_weather_clock;
                // also for a drive begun so which goes on
                self.weather_state.asks_leave |= is_live && !self.ways.visits;
                let reach = crate::settings::reach(&self.settings);
                let mut play = Play::new(loaded, &mut self.renderer, reach, self.setup.cache.clone());
                play.set_cab_shake(self.settings.general.cab_shake);
                play.set_fireworks(self.settings.graphics.fireworks);
                play.act(Act::Own(crate::settings::own(&self.settings)));
                let own = self.setup.settings_dir.as_ref();
                let kept = own.and_then(|own| own.subfolder("screens").ok());
                play.keep_in(kept.as_ref(), self.settings.general.scripts);
                self.postcard = self.new_postcard();
                State::Surroundings(loader, Box::new(play))
            }
            Some(Err(LoadFailure::Stopped)) => State::Over,
            Some(Err(LoadFailure::Failed(message))) => {
                tracing::error!("{message}");
                State::Failed(message)
            }
        }
    }

    /// The live weather of a scenery, off. In the session of somebody else there is none.
    fn live_weather(&self, content: &crate::content::Content) -> LiveWeather {
        let service = std::sync::Arc::clone(&self.weather_service);
        if self.ways.visits {
            return LiveWeather::new(None, service);
        }
        match content.land.origin {
            Some(origin) => LiveWeather::on(origin, service),
            None => LiveWeather::new(content.weather.place, service),
        }
    }

    /// A scenery may begin with a pause, which the player ends. A drive which goes on has begun before, and a session belongs to all. Pictures
    /// which are to come out the same have nobody who would end it.
    fn pause_at_the_beginning(&mut self) {
        let is_new = self
            .play()
            .is_some_and(|play| play.scene().moment < FIRST_MOMENTS);
        let waits = std::mem::take(&mut self.waits);
        if waits && is_new && self.setup.threaded && self.session().is_none() {
            // a question which is there already comes first
            let before = std::mem::take(&mut self.menus);
            self.open(Menu::Pause);
            self.menus.extend(before);
        }
    }

    /// Gives the pictures of the loading to the card, or takes them away.
    fn show_preview(&mut self) {
        let gpu = self.renderer.gpu.clone();
        let photo = self.preview.photo.as_ref().map(|photo| &*photo.image);
        self.painter.set_picture(&gpu, Slot::Photo, photo);
        let train = self.preview.train.as_ref().map(|train| &*train.image);
        self.painter.set_picture(&gpu, Slot::Train, train);
    }

    fn renew_sound(&mut self, files: &rsz_vfs::Vfs) {
        let was_open = self.sound.as_ref().is_some_and(Sound::is_open);
        let mut sound = Sound::new(Some(files.clone()));
        sound.set_volumes(&crate::settings::volumes(&self.settings));
        sound.set_mixing(&Mixing::of(&self.settings));
        sound.set_details(&Details::of(&self.settings, self.language()));
        if was_open {
            sound.open();
        }
        self.sound = Some(sound);
    }

    fn tell(&mut self, play: &mut Play) {
        for told in play.take_told() {
            match told {
                Told::View(view) => self.toasts.say(say(view.key())),
                Told::Hands => self.toggle_window(Menu::Hands),
                // the words over the picture aren't there behind a menu, which has a line of its own for this
                Told::News(News::Say(message)) if drive::is_of_report(&message) && !self.menus.is_empty() => {
                    self.windows.report = Some(message);
                }
                Told::News(News::Say(message)) => {
                    self.follow_saving(&message.key);
                    // those with a key are the game's own words: the rest is what the scenery has to say
                    if message.key.is_empty() {
                        self.note(play, message.clone(), false);
                    }
                    // at the beginning the name of the duty says it
                    if message.key != "say.cab_taken" || self.windows.duty <= 0.0 {
                        self.toasts.say(message);
                    }
                }
                Told::News(News::Caption(text)) => {
                    self.note(play, Self::spoken(&text), true);
                    self.caption(text);
                }
                Told::News(News::Ended(_)) => {}
                Told::News(News::Over(message)) => {
                    self.menus.clear();
                    self.over = Some(message);
                    self.open(Menu::Over);
                }
                Told::News(News::Place { .. } | News::Sit(..)) => {}
            }
        }
        let context = if play.scene().drives {
            Context::Driving
        } else {
            Context::Walking
        };
        if context != self.input.context() {
            self.input.set_context(context);
        }
    }

    fn caption(&mut self, text: String) {
        if self.settings.sound.captions {
            self.toasts.caption(text);
        }
    }

    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Resume => {
                self.menus.clear();
                self.resume();
                self.leave_windows();
            }
            Ask::Open(menu) => self.open(menu),
            Ask::StopLesson => {
                if let State::Playing(play) = &mut self.state {
                    play.act(Act::StopLesson);
                }
                self.answer(Ask::Resume);
            }
            Ask::Turn(menu) => {
                match menu {
                    Menu::Keys => self.keys_state = Some(keys::State::new(self.input.config().clone())),
                    Menu::Devices => self.look_for_ports(),
                    _ => {}
                }
                if let Some(top) = self.menus.last_mut() {
                    *top = menu;
                }
            }
            Ask::Back => self.close_menu(),
            Ask::Quit | Ask::StopLoading => self.quit(),
            Ask::Set(id, value) if id.starts_with("devices.") => self.set_device(&id, &value),
            Ask::Set(id, value) => self.set_entry(&id, &value),
            Ask::Layout(layout) => self.take_layout(layout),
            Ask::ResetSettings => self.reset_entries(),
            Ask::Keys(config) => {
                self.take_keys(*config);
            }
            Ask::Weather(command) => {
                if let State::Playing(play) = &mut self.state {
                    play.act(Act::Weather(command));
                }
            }
            Ask::Speed(speed) => {
                self.set_speed(speed);
                if self.session().is_some() {
                    self.session_act(SessionAct::Speed(speed));
                }
            }
            Ask::Live(allowed) => {
                if allowed && !self.settings.general.live_weather {
                    self.set(|settings| settings.set("general.live_weather", &true.into()));
                }
                self.live.allow(allowed);
            }
            Ask::Session(act) => self.session_act(act),
            Ask::Say(scope, text) => {
                self.session_act(SessionAct::Say(scope, text));
                self.close_menu();
            }
            Ask::JoinAgain(password) => self.begin_again(&Again::Join(password)),
            Ask::Microphone => {
                self.set(|settings| settings.set("sound.microphone", &true.into()));
                self.close_menu();
            }
            Ask::Save(name) => {
                self.save_drive(name, SaveKind::ByHand);
                self.close_menu();
            }
            Ask::SaveAndQuit => {
                self.after = friends::After::Over;
                self.save_drive(String::new(), SaveKind::ByHand);
            }
            Ask::Visit { saves: false } => self.visit(),
            Ask::Visit { saves: true } => {
                if let Some(chosen) = self.chosen.take() {
                    self.after = friends::After::Visits(chosen);
                    self.save_drive(String::new(), SaveKind::ByHand);
                }
            }
            Ask::Stay => {
                self.chosen = None;
                self.close_menu();
            }
            Ask::Friend { id, admits } => {
                if let Some(status) = &mut self.status {
                    status.answer(&id, admits);
                }
            }
            Ask::GoOn(id) => self.begin_again(&Again::GoOn(id)),
            Ask::DeleteDrive(id) => self.delete_drive(&id),
            Ask::RetryEffects => self.retry_effects(),
            other => self.answer_window(other),
        }
    }
}

/// What the diagnostic channel asks and does, in builds for tests only.
#[cfg(feature = "diagnostics")]
impl Game {
    /// Where the pointer is in the window, in pixels, if it is in there.
    pub(crate) fn pointer_position(&self) -> Option<Vec2> {
        self.pointer
    }

    /// Whether the cursor is shown to click with, instead of the mouse turning the view.
    pub(crate) fn is_cursor_shown(&self) -> bool {
        self.input.is_cursor_shown()
    }

    /// Shows the cursor or hides it.
    pub(crate) fn show_cursor(&mut self, shown: bool) {
        self.input.show_cursor(shown);
    }

    /// The folder of the pictures, if there is one.
    pub(crate) fn pictures_dir(&self) -> Option<&std::path::Path> {
        self.setup.pictures.as_ref().map(UserDir::root)
    }

    /// Seconds from frame to frame, of work of the processor in one, and of the longest one lately.
    pub(crate) fn frame_seconds(&self) -> [f64; 3] {
        [self.meter.seconds, self.meter.work, self.meter.worst]
    }

    /// A command as if its key were pressed or released. False when nothing is played.
    pub(crate) fn command(&mut self, event: &rsz_input::InputEvent) -> bool {
        if !matches!(self.state, State::Playing(_)) {
            return false;
        }
        if event.action == Action::Command(Command::PauseToggle) {
            if event.phase == Phase::Press && self.menus.is_empty() {
                self.open(Menu::Pause);
            }
        } else if !self.session_key(event)
            && let State::Playing(play) = &mut self.state
        {
            play.input(event);
        }
        true
    }

    /// Ends the drive and the game.
    pub(crate) fn request_quit(&mut self) {
        self.quit();
    }
}

impl Drop for Game {
    fn drop(&mut self) {
        if let State::Loading(loader) | State::Surroundings(loader, _) = &self.state {
            loader.stop();
        }
        for thread in self.saving.drain(..) {
            // a picture half saved is no picture
            let _ = thread.join();
        }
    }
}
