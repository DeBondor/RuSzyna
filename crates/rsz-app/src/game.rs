// SPDX-License-Identifier: MPL-2.0
//! The game without its window: what happens goes in as [`Event`]s, pictures come out, and what the window has to do is in [`Wants`].
//! So it runs the same behind a window, for pictures without one, and in tests.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Instant;

use rsz_core::glam::Vec2;
use rsz_input::{
    Action, CabState, Command, Context, Input, InputConfig, Key, PadState, Phase, PlayerAction, Tick,
};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::Settings;
use rsz_launcher_core::text::{Language, Message};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, Renderer, Target};
use rsz_vfs::UserDir;

use crate::camera::View;
use crate::content::{LoadFailure, Stage, Wish};
use crate::loader::{Files, Loader, Preview};
use crate::play::{Play, Told};
use crate::screens::{Ask, Menu, credits, hud, keys, loading, pause, settings, weather};
use crate::sound::Sound;
use crate::text::{say, say_with};
use crate::ui::paint::Painter;
use crate::ui::{NavKey, Ui, UiInput};
use crate::world::{Act, News, WorldMaker};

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
}

/// How the game is set up.
pub struct Setup {
    /// The settings of the player, as they are saved.
    pub settings: Settings,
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
}

/// The game.
pub struct Game {
    renderer: Renderer,
    painter: Painter,
    ui: Ui,
    sound: Option<Sound>,
    setup: Setup,
    settings: Settings,
    input: Input,
    state: State,
    menus: Vec<Menu>,
    settings_state: settings::State,
    keys_state: Option<keys::State>,
    weather_state: weather::State,
    toasts: hud::Toasts,
    preview: Preview,
    pending: UiInput,
    pointer: Option<Vec2>,
    modifiers: rsz_input::Modifiers,
    focused: bool,
    wants: Wants,
    numbers: bool,
    meter: Meter,
    /// The frame which was told of last, for the corner.
    stats: rsz_render::Stats,
    picture: Option<bool>,
    saving: Vec<JoinHandle<()>>,
    saved: (Sender<Result<PathBuf, String>>, Receiver<Result<PathBuf, String>>),
    speed: f64,
    pictures: u64,
}

impl Game {
    /// Begins to load. The graphics card has to be there already.
    pub fn new(gpu: &Gpu, setup: Setup, begin: Begin) -> Result<Self, Message> {
        let settings = crate::settings::safe(setup.settings.clone(), setup.safe_mode);
        let scenery = begin.wish.scenery.clone();
        let loader = Loader::start(begin.files, begin.wish, begin.maker).map_err(|error| {
            tracing::error!(%error, "no thread for the loading");
            say("fault.broken")
        })?;
        let mut game = Self {
            renderer: Renderer::new(gpu, crate::settings::of_renderer(&settings)),
            painter: Painter::new(gpu),
            ui: Ui::default(),
            sound: setup.sound.then(|| Sound::new(None)),
            input: Input::new(setup.keys.clone()),
            setup,
            settings,
            state: State::Loading(loader),
            menus: Vec::new(),
            settings_state: settings::State::default(),
            keys_state: None,
            weather_state: weather::State::default(),
            toasts: hud::Toasts::default(),
            preview: Preview {
                title: scenery,
                ..Preview::default()
            },
            pending: UiInput::default(),
            pointer: None,
            modifiers: rsz_input::Modifiers::NONE,
            focused: true,
            wants: Wants::default(),
            numbers: false,
            meter: Meter::default(),
            stats: rsz_render::Stats::default(),
            picture: None,
            saving: Vec::new(),
            saved: channel(),
            speed: 1.0,
            pictures: 0,
        };
        game.input.set_context(Context::Walking);
        game.take_settings();
        Ok(game)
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

    /// The renderer, for measuring.
    pub fn renderer(&mut self) -> &mut Renderer {
        &mut self.renderer
    }

    /// The numbers of the last picture.
    pub fn stats(&self) -> &rsz_render::Stats {
        &self.stats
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
        let grabs = matches!(self.state, State::Playing(_)) && self.menus.is_empty() && self.focused;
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
        if self.menus.is_empty() {
            self.input.set_suspended(true);
            if let State::Playing(play) = &mut self.state {
                play.let_go();
            }
        }
        match menu {
            Menu::Keys => self.keys_state = Some(keys::State::new(self.input.config().clone())),
            Menu::Settings => self.settings_state = settings::State::default(),
            _ => {}
        }
        self.menus.push(menu);
    }

    fn close_menu(&mut self) {
        self.menus.pop();
        if self.menus.is_empty() {
            self.input.set_suspended(false);
        }
    }

    /// Shows the times of the frames or hides them.
    pub fn show_numbers(&mut self, shown: bool) {
        self.numbers = shown;
        self.renderer.measure(shown);
    }

    /// Another graphics card took the place of one which was lost.
    pub fn rebuild(&mut self, gpu: &Gpu) {
        self.renderer = Renderer::new(gpu, crate::settings::of_renderer(&self.settings));
        self.painter = Painter::new(gpu);
        self.painter.set_picture(gpu, self.preview.picture.as_deref());
        self.renderer.measure(self.numbers);
        let reach = crate::settings::reach(&self.settings);
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            play.restage(&mut self.renderer, reach, self.setup.cache.clone());
        }
        self.toasts.say(say("say.card_lost"));
    }

    fn take_settings(&mut self) {
        let interface = &self.settings.interface;
        let (scale, ground) = (interface.scale as f32, interface.background as f32);
        self.ui.set_look(self.language(), scale, ground);
        self.renderer
            .set_settings(crate::settings::of_renderer(&self.settings));
        let volumes = crate::settings::volumes(&self.settings);
        if let Some(sound) = &mut self.sound {
            sound.set_volumes(&volumes);
        }
        let reach = crate::settings::reach(&self.settings);
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            play.stage.set_reach(reach);
        }
    }

    fn set(&mut self, change: impl FnOnce(&mut Settings) -> rsz_launcher_core::text::Result<()>) {
        let before = self.setup.settings.graphics.clone();
        if let Err(failure) = change(&mut self.setup.settings) {
            tracing::warn!("{failure}");
            return;
        }
        // what the player changes by hand holds, also in the safe mode
        self.settings = if self.setup.safe_mode == SafeMode::Off {
            self.setup.settings.clone()
        } else {
            let mut settings = crate::settings::safe(self.setup.settings.clone(), self.setup.safe_mode);
            settings.graphics.window = self.setup.settings.graphics.window;
            settings
        };
        let now = &self.setup.settings.graphics;
        self.wants.window |= (before.window, before.width, before.height, before.vsync)
            != (now.window, now.width, now.height, now.vsync);
        if let Some(dir) = &self.setup.settings_dir
            && let Err(failure) = self.setup.settings.save(dir)
        {
            tracing::warn!("the settings can't be saved: {failure}");
        }
        self.take_settings();
    }

    /// Something happened.
    pub fn event(&mut self, event: Event) {
        let in_menu = !self.menus.is_empty() || !matches!(self.state, State::Playing(_));
        match event {
            Event::Key(key, pressed) => self.key(key, pressed, in_menu),
            Event::Text(text) => {
                if in_menu {
                    self.pending.typed.push_str(&text);
                }
            }
            Event::Mouse(x, y) => {
                if !in_menu {
                    self.input.mouse_moved(x, y);
                }
            }
            Event::Pointer(at) => self.pointer = Some(at),
            Event::PointerGone => self.pointer = None,
            Event::Wheel(notches) => {
                if in_menu {
                    self.pending.wheel += notches;
                } else {
                    self.input.scroll(f64::from(notches));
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
                    if self.settings.interface.pause_in_background
                        && self.menus.is_empty()
                        && self.play().is_some()
                    {
                        self.open(Menu::Pause);
                    }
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

    fn key(&mut self, key: Key, pressed: bool, in_menu: bool) {
        let shift = matches!(key, Key::LeftShift | Key::RightShift);
        let ctrl = matches!(key, Key::LeftCtrl | Key::RightCtrl);
        if shift {
            self.modifiers.shift = pressed;
        }
        if ctrl {
            self.modifiers.ctrl = pressed;
        }
        if key == Key::MouseLeft {
            self.pending.held = pressed;
            self.pending.pressed |= pressed;
            self.pending.released |= !pressed;
        }
        let language = match self.language() {
            Language::Polish => rsz_input::Language::Polish,
            Language::English => rsz_input::Language::English,
        };
        if let Some(keys) = self.keys_state.as_mut().filter(|keys| keys.waits()) {
            keys.key(key, pressed, language);
            return;
        }
        if pressed && self.own_key(key) {
            return;
        }
        if in_menu {
            if pressed && let Some(nav) = nav_key(key, self.modifiers.shift) {
                self.pending.keys.push(nav);
            }
            // a key let go in a menu was perhaps pressed before it
            if !pressed {
                self.input.key(key, false);
            }
            return;
        }
        if key == Key::MouseMiddle
            && let State::Playing(play) = &mut self.state
        {
            play.set_zoomed(pressed);
        }
        self.input.key(key, pressed);
    }

    /// The keys which are the game's own wherever one is. True when it was one.
    fn own_key(&mut self, key: Key) -> bool {
        match key {
            Key::F11 => self.wants.toggle_full_screen = true,
            Key::F12 => self.picture = Some(!self.modifiers.shift),
            Key::F8 => self.show_numbers(!self.numbers),
            Key::F7 => match self.menus.last() {
                Some(Menu::Weather) => self.close_menu(),
                None if matches!(self.state, State::Playing(_)) => self.open(Menu::Weather),
                _ => {}
            },
            _ => {
                let ctrl = self.modifiers.ctrl;
                let State::Playing(play) = &mut self.state else {
                    return false;
                };
                if !self.menus.is_empty() {
                    return false;
                }
                let number = DIGITS.iter().position(|digit| *digit == key).filter(|_| ctrl);
                match (key, number) {
                    (_, Some(number)) => {
                        let flew = play.camera.view() == View::Free;
                        play.bookmark(number);
                        if play.take_told().is_empty() && !flew {
                            let number = number.to_string();
                            self.toasts
                                .say(say_with("say.place_kept", &[("number", &number)]));
                        }
                    }
                    (Key::F6, _) => play.toggle_free_camera(),
                    (Key::BracketLeft, _) => play.step_vehicle(-1),
                    (Key::BracketRight, _) => play.step_vehicle(1),
                    _ => return false,
                }
            }
        }
        true
    }

    fn quit(&mut self) {
        if let State::Loading(loader) | State::Surroundings(loader, _) = &self.state {
            loader.stop();
        }
        self.state = State::Over;
    }

    /// Asks for a picture of the next frame, with the interface or without it.
    pub fn take_picture(&mut self, with_interface: bool) {
        self.picture = Some(with_interface);
    }

    /// Goes on by some seconds and draws into the target. `pads` are the gamepads connected.
    pub fn frame(&mut self, target: &Target<'_>, seconds: f64, pads: &[PadState]) {
        let start = Instant::now();
        // after a halt of the whole computer the game goes on where it was
        let seconds = if seconds.is_finite() {
            seconds.clamp(0.0, 0.5)
        } else {
            0.0
        };
        self.pictures += 1;
        self.toasts.pass(seconds);
        while let Ok(saved) = self.saved.1.try_recv() {
            self.toasts.say(match saved {
                Ok(path) => {
                    let name = path.file_name().unwrap_or(path.as_os_str());
                    say_with("say.picture", &[("file", &name.to_string_lossy())])
                }
                Err(reason) => say_with("say.no_picture", &[("reason", &reason)]),
            });
        }
        self.input.set_window_height(f64::from(target.size.1));
        self.poll(seconds, pads);
        self.go_on(seconds);
        let asked = self.interface(target, seconds);
        self.draw(target, seconds);
        if let Some(ask) = asked {
            self.answer(ask);
        }
        self.heard(seconds);
        self.measure(seconds, start.elapsed().as_secs_f64());
    }

    fn poll(&mut self, seconds: f64, pads: &[PadState]) {
        let tick = Tick {
            dt: seconds,
            real_dt: seconds,
        };
        let events = self.input.poll(tick, pads, &CabState::default(), None);
        let mut opens = false;
        for event in events {
            if event.action == Action::Command(Command::PauseToggle) {
                opens |= event.phase == Phase::Press;
                continue;
            }
            if let State::Playing(play) = &mut self.state {
                play.input(&event);
            }
        }
        if opens && self.menus.is_empty() && matches!(self.state, State::Playing(_)) {
            self.open(Menu::Pause);
        }
    }

    /// The loading, the world, and what they tell.
    fn go_on(&mut self, seconds: f64) {
        self.state = match std::mem::replace(&mut self.state, State::Over) {
            State::Loading(loader) => self.load(loader),
            State::Surroundings(loader, mut play) => {
                play.update(&mut self.renderer, seconds, true);
                let (share, done) = play.surroundings(&self.renderer, seconds);
                loader.watch().at(Stage::Surroundings, share);
                if done {
                    play.begin(self.setup.threaded);
                    tracing::info!("one can play");
                    State::Playing(play)
                } else {
                    State::Surroundings(loader, play)
                }
            }
            State::Playing(mut play) => {
                let pauses = self.menus.iter().any(|menu| *menu != Menu::Weather);
                play.set_pace(crate::world::Pace {
                    paused: pauses,
                    speed: self.speed,
                });
                play.update(&mut self.renderer, seconds, false);
                self.tell(&mut play);
                if play.is_running() {
                    State::Playing(play)
                } else {
                    State::Failed(say("fault.world_stopped"))
                }
            }
            other => other,
        };
    }

    fn load(&mut self, loader: Loader) -> State {
        if let Some(preview) = loader.take_preview() {
            let gpu = self.renderer.gpu.clone();
            self.painter.set_picture(&gpu, preview.picture.as_deref());
            self.preview = preview;
        }
        match loader.result() {
            None => State::Loading(loader),
            Some(Ok(loaded)) => {
                if self.sound.is_some() {
                    // from now on sounds are looked for in the files of the game
                    self.renew_sound(&loaded.content.files);
                }
                let reach = crate::settings::reach(&self.settings);
                let play = Play::new(loaded, &mut self.renderer, reach, self.setup.cache.clone());
                State::Surroundings(loader, Box::new(play))
            }
            Some(Err(LoadFailure::Stopped)) => State::Over,
            Some(Err(LoadFailure::Failed(message))) => {
                tracing::error!("{message}");
                State::Failed(message)
            }
        }
    }

    fn renew_sound(&mut self, files: &rsz_vfs::Vfs) {
        let was_open = self.sound.as_ref().is_some_and(Sound::is_open);
        let mut sound = Sound::new(Some(files.clone()));
        sound.set_volumes(&crate::settings::volumes(&self.settings));
        if was_open {
            sound.open();
        }
        self.sound = Some(sound);
    }

    fn tell(&mut self, play: &mut Play) {
        for told in play.take_told() {
            match told {
                Told::View(view) => self.toasts.say(say(view.key())),
                Told::News(News::Say(message)) => self.toasts.say(message),
                Told::News(News::Caption(text)) => self.caption(text),
                Told::News(News::Over(message)) => {
                    self.toasts.say(message);
                    self.open(Menu::Quit);
                }
                Told::News(News::Place { .. }) => {}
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

    /// Puts the interface together. Returns what the player asked for on it.
    fn interface(&mut self, target: &Target<'_>, seconds: f64) -> Option<Ask> {
        let size = Vec2::new(target.size.0 as f32, target.size.1 as f32);
        let held = self.pending.held;
        let mut input = std::mem::take(&mut self.pending);
        self.pending.held = held;
        let shows_pointer = !self.menus.is_empty() || !matches!(self.state, State::Playing(_));
        input.pointer = self.pointer.filter(|_| shows_pointer);
        // small screens need larger letters less than large ones do: the size counts for a height of 1080
        let fit = (size.y / 1080.0).clamp(0.6, 2.5);
        let interface = &self.settings.interface;
        self.ui.set_look(
            self.settings.language(self.setup.system_language.as_deref()),
            interface.scale as f32 * fit,
            interface.background as f32,
        );
        self.ui.begin(size, input, seconds);
        let asked = match &self.state {
            State::Loading(loader) | State::Surroundings(loader, _) => loading::show(
                &mut self.ui,
                &self.preview,
                &loader.progress(),
                self.painter.aspect(),
            ),
            State::Failed(message) => {
                let reason = self.ui.say(message).to_owned();
                pause::fault(&mut self.ui, &reason)
            }
            State::Playing(_) => self.over_the_game(),
            State::Over => None,
        };
        self.ui.end();
        let sounds = self.ui.take_sounds();
        if let Some(sound) = &mut self.sound {
            sound.of_ui(&sounds);
        }
        asked
    }

    fn over_the_game(&mut self) -> Option<Ask> {
        let State::Playing(play) = &self.state else {
            return None;
        };
        let scene = Arc::clone(play.scene());
        let dark = play.blackout();
        if dark > 0.0 {
            let whole = self.ui.canvas.whole();
            self.ui
                .canvas
                .rect(whole, 0.0, rsz_core::glam::Vec4::new(0.0, 0.0, 0.0, dark));
        }
        let menu = self.menus.last().copied();
        if menu.is_none() || menu == Some(Menu::Weather) {
            let view = play.camera.view();
            let config = self.input.config();
            let map = config.keys(self.input.context());
            let own = match self.settings.language(self.setup.system_language.as_deref()) {
                Language::Polish => rsz_input::Language::Polish,
                Language::English => rsz_input::Language::English,
            };
            let key = |action: Action| {
                let chords = map.chords(action);
                chords.first().map(|chord| chord.label(own))
            };
            let usable = scene
                .player
                .and_then(|player| player.usable)
                .filter(|_| view.walks());
            let hud = hud::Hud {
                view,
                usable: usable.and_then(|usable| Some((usable, key(PlayerAction::Use.into())?))),
                looked: play.looked().filter(|_| menu.is_none()),
                hints: if self.settings.interface.hints && menu.is_none() {
                    hints(view, &key)
                } else {
                    Vec::new()
                },
                numbers: if self.numbers {
                    numbers(play, &self.renderer, &self.stats, &self.meter)
                } else {
                    Vec::new()
                },
            };
            hud::show(&mut self.ui, &hud, &self.toasts);
        }
        match menu? {
            Menu::Pause => pause::show(&mut self.ui, &self.preview.title),
            Menu::Settings => settings::show(&mut self.ui, &mut self.settings_state, &self.setup.settings),
            Menu::Keys => {
                let config = self.input.config();
                let state = self
                    .keys_state
                    .get_or_insert_with(|| keys::State::new(config.clone()));
                keys::show(&mut self.ui, state)
            }
            Menu::Credits => credits::show(&mut self.ui),
            Menu::Weather => weather::show(&mut self.ui, &mut self.weather_state, &scene.weather, self.speed),
            Menu::Quit => pause::quit(&mut self.ui),
        }
    }

    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Resume => {
                self.menus.clear();
                self.input.set_suspended(false);
            }
            Ask::Open(menu) => self.open(menu),
            Ask::Back => self.close_menu(),
            Ask::Quit | Ask::StopLoading => self.quit(),
            Ask::Set(id, value) => self.set(|settings| settings.set(&id, &value)),
            Ask::ResetSettings => self.set(|settings| settings.reset(None)),
            Ask::Keys(config) => {
                if let Some(dir) = &self.setup.settings_dir
                    && let Err(failure) = rsz_launcher_core::settings::keys::save(dir, &config)
                {
                    tracing::warn!("the keys can't be saved: {failure}");
                }
                self.input.set_config(*config);
                self.input.set_suspended(!self.menus.is_empty());
            }
            Ask::Weather(command) => {
                if let State::Playing(play) = &mut self.state {
                    play.act(Act::Weather(command));
                }
            }
            Ask::Speed(speed) => self.speed = speed,
        }
    }

    fn draw(&mut self, target: &Target<'_>, seconds: f64) {
        if let Some(with_interface) = self.picture.take() {
            self.photograph(target.size, with_interface, seconds);
        }
        self.draw_into(target, seconds, true);
    }

    fn draw_into(&mut self, target: &Target<'_>, seconds: f64, with_interface: bool) {
        let gpu = self.renderer.gpu.clone();
        let fov = (self.settings.graphics.field_of_view as f32).to_radians();
        let mut background = Some(wgpu::Color::BLACK);
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            self.stats = play.draw(&mut self.renderer, target, fov, None, seconds);
            background = None;
        }
        if with_interface {
            self.painter.draw(&gpu, &self.ui.canvas, target, background);
        }
    }

    /// Draws the last frame once more, with the interface or without it.
    pub fn picture_into(&mut self, target: &Offscreen, with_interface: bool) {
        self.draw_into(&target.target(), 0.0, with_interface);
    }

    fn photograph(&mut self, size: (u32, u32), with_interface: bool, seconds: f64) {
        let gpu = self.renderer.gpu.clone();
        let offscreen = Offscreen::new(&gpu, size.0, size.1);
        self.draw_into(&offscreen.target(), seconds, with_interface);
        let Some(dir) = self.setup.pictures.clone() else {
            return;
        };
        let image = match offscreen.read(&gpu) {
            Ok(image) => image,
            Err(error) => {
                let _ = self.saved.0.send(Err(error.to_string()));
                return;
            }
        };
        if let Some(sound) = &mut self.sound {
            sound.of_picture();
        }
        let sender = self.saved.0.clone();
        let stamp = rsz_launcher_core::date::stamp(rsz_launcher_core::date::now()).replace([':', ' '], "-");
        let number = self.pictures;
        let save = move || {
            let name = format!("RuSzyna {stamp} {number}.png");
            let png = image.to_png().map_err(|error| error.to_string());
            // the file is whole or not there at all
            let saved = png.and_then(|png| {
                dir.write(&name, &png).map_err(|error| error.to_string())?;
                dir.disk_path(&name).map_err(|error| error.to_string())
            });
            // the game may be over by then
            let _ = sender.send(saved);
        };
        match std::thread::Builder::new().name("rsz-picture".into()).spawn(save) {
            Ok(thread) => self.saving.push(thread),
            Err(error) => tracing::warn!(%error, "no thread for saving a picture"),
        }
        self.saving.retain(|thread| !thread.is_finished());
    }

    fn heard(&mut self, seconds: f64) {
        let silent = !self.focused && !self.settings.sound.in_background;
        let volumes = crate::settings::volumes(&self.settings);
        let Some(mut sound) = self.sound.take() else {
            return;
        };
        sound.set_silent(silent, &volumes);
        match &mut self.state {
            State::Playing(play) => play.sound(&mut sound, seconds),
            _ => sound.idle(),
        }
        for text in sound.take_captions() {
            self.caption(text);
        }
        self.sound = Some(sound);
    }

    fn measure(&mut self, seconds: f64, work: f64) {
        let meter = &mut self.meter;
        meter.seconds += (seconds - meter.seconds) * 0.05;
        meter.work += (work - meter.work) * 0.05;
        meter.since += seconds;
        if meter.since > 2.0 {
            (meter.since, meter.worst) = (0.0, 0.0);
        }
        meter.worst = meter.worst.max(seconds);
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

const DIGITS: [Key; 10] = [
    Key::Digit0,
    Key::Digit1,
    Key::Digit2,
    Key::Digit3,
    Key::Digit4,
    Key::Digit5,
    Key::Digit6,
    Key::Digit7,
    Key::Digit8,
    Key::Digit9,
];

fn nav_key(key: Key, shift: bool) -> Option<NavKey> {
    Some(match key {
        Key::Tab if shift => NavKey::Before,
        Key::Tab => NavKey::Next,
        Key::Up => NavKey::Up,
        Key::Down => NavKey::Down,
        Key::Left => NavKey::Left,
        Key::Right => NavKey::Right,
        Key::Enter | Key::NumEnter => NavKey::Enter,
        Key::Escape => NavKey::Escape,
        Key::PageUp => NavKey::PageUp,
        Key::PageDown => NavKey::PageDown,
        Key::Home => NavKey::Home,
        Key::End => NavKey::End,
        Key::Backspace => NavKey::Backspace,
        Key::Delete => NavKey::Delete,
        _ => return None,
    })
}

fn hints(view: View, key: &dyn Fn(Action) -> Option<String>) -> Vec<(String, &'static str)> {
    let mut hints = Vec::new();
    let mut add = |key: Option<String>, text: &'static str| hints.extend(key.map(|key| (key, text)));
    add(key(Command::PauseToggle.into()), "hint.menu");
    add(key(PlayerAction::ChangeView.into()), "hint.view");
    add(Some("F6".into()), "hint.free");
    match view {
        View::Eyes | View::Behind => add(key(Command::FlashlightToggle.into()), "hint.torch"),
        View::Free => add(key(PlayerAction::Run.into()), "hint.fast"),
        _ => add(Some("[ ]".into()), "hint.vehicle"),
    }
    add(Some("F12".into()), "hint.picture");
    hints
}

/// The lines in the corner.
fn numbers(play: &Play, renderer: &Renderer, stats: &rsz_render::Stats, meter: &Meter) -> Vec<String> {
    let holdings = renderer.resources.holdings();
    let mb = |bytes: u64| bytes / (1 << 20);
    let counts = stats.counts;
    let mut lines = vec![
        format!(
            "{:.0} fps  {:.1} ms (max {:.1})  cpu {:.1} ms",
            1.0 / meter.seconds.max(1e-4),
            meter.seconds * 1000.0,
            meter.worst * 1000.0,
            meter.work * 1000.0
        ),
        format!("world {:.2} ms", play.step_cost() * 1000.0),
        format!(
            "{} things  {} draws  {:.1} M triangles  {} lamps",
            counts.seen,
            counts.draws,
            counts.triangles as f64 / 1e6,
            counts.lamps
        ),
        format!(
            "{} MB textures  {} MB models",
            mb(holdings.texture_bytes),
            mb(holdings.model_bytes)
        ),
    ];
    if let Some(times) = renderer.times() {
        let mut passes: Vec<_> = times.passes.iter().collect();
        passes.sort_by(|a, b| b.milliseconds.total_cmp(&a.milliseconds));
        lines.extend(
            passes
                .iter()
                .take(8)
                .map(|pass| format!("{}  {:.2} ms", pass.name, pass.milliseconds)),
        );
    }
    lines
}
