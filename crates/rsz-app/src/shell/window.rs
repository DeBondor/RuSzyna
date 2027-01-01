// SPDX-License-Identifier: MPL-2.0
//! The window: it passes on what happens, holds the pointer, keeps the beat of the pictures, and gets the graphics card back when it is
//! lost.

mod pairs;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rsz_core::glam::Vec2;
use rsz_input::{GilrsPads, Key, PadSource};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::Phase;
use rsz_launcher_core::settings::{FrameGeneration, Settings, WindowMode};
use rsz_launcher_core::text::Message;
use rsz_render::{CardFaults, DeviceMaker, Gpu, GpuOptions, Target};
use rsz_xr::Headset;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize, Size};
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::PhysicalKey;
use winit::window::{CursorGrabMode, Fullscreen, Window, WindowId};

use crate::devices::Ports;
use crate::game::{Event, Game, Progress};
use crate::pace::pairing::Pairing;
use crate::pace::{Count, FramePacer, frame_time};
use crate::shell::args::Args;
use crate::shell::card_times::CardTimes;
use crate::shell::guard::CardGuard;
use crate::shell::mac;
use crate::shell::others::{Beside, System};
use crate::shell::part_times::{PartTimes, Spread};
use crate::shell::recovery::{Recovery, Turn};
use crate::shell::start::{self, Mark};
use crate::text::{plain, say};
use crate::ui::paint::is_srgb;
use crate::xr;

/// The timer of the system wakes up late by as much as this: the rest is waited for awake.
const EARLY: Duration = Duration::from_micros(1200);
/// Pictures behind other windows, or in one which is folded up, come this seldom.
const HIDDEN: Duration = Duration::from_millis(100);

/// So many pictures may wait for the screen.
const WAITING: u32 = 2;

/// What draws into the window.
struct Screen {
    gpu: Gpu,
    guard: Arc<CardGuard>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    lost: Arc<AtomicBool>,
    faults: Arc<CardFaults>,
    /// The headset which was found with it, until the game takes it, or why there is none.
    headset: Option<Result<Box<dyn Headset>, Message>>,
}

impl Screen {
    /// Opens the card, as a headset wants it if the player has one.
    fn open(window: &Arc<Window>, settings: &Settings, folders: Option<&Folders>) -> Result<Self, Message> {
        let Some(looked) = xr::start::look(settings) else {
            return Self::open_as(window, settings, folders, None);
        };
        let maker = looked.maker();
        let opened = Self::open_as(window, settings, folders, maker.clone());
        let mut screen = match opened {
            Err(message) if maker.is_some() => {
                // the game is more than the headset
                tracing::warn!("no graphics card as the headset wants it: {message}");
                drop(maker);
                Self::open_as(window, settings, folders, None)?
            }
            opened => opened?,
        };
        screen.headset = Some(looked.open(&screen.gpu));
        Ok(screen)
    }

    fn open_as(
        window: &Arc<Window>,
        settings: &Settings,
        folders: Option<&Folders>,
        maker: Option<Arc<dyn DeviceMaker>>,
    ) -> Result<Self, Message> {
        let logs = folders.and_then(|folders| folders.logs().ok());
        let guard = CardGuard::new(logs, start::BUILD);
        let options = GpuOptions {
            guard: Some(Arc::clone(&guard) as Arc<dyn rsz_render::DriverGuard>),
            rays: settings.graphics.ray_tracing,
            maker,
            ..GpuOptions::default()
        };
        let (gpu, surface) =
            Gpu::for_window(Arc::clone(window), &options).map_err(|error| plain(error.to_string()))?;
        guard.bind(&gpu);
        // from here on no error of the card ends the game without a word
        let faults = CardFaults::watch(&gpu);
        let size = window.inner_size();
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let mut config = surface
            .get_default_config(&gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| plain("the window can't be drawn into"))?;
        if let Some(format) = capabilities.formats.iter().find(|format| is_srgb(**format)) {
            config.format = *format;
        }
        config.present_mode = present_mode(settings, false);
        config.desired_maximum_frame_latency = WAITING;
        let lost = Arc::new(AtomicBool::new(false));
        let (told, why) = (Arc::clone(&lost), Arc::clone(&faults));
        gpu.device.set_device_lost_callback(move |reason, message| {
            // one which was given back on purpose is no loss
            if reason != wgpu::DeviceLostReason::Destroyed {
                tracing::error!("the graphics card is lost: {message}");
                why.lost(&message);
                told.store(true, Ordering::Relaxed);
            }
        });
        surface.configure(&gpu.device, &config);
        Ok(Self {
            gpu,
            guard,
            surface,
            config,
            lost,
            faults,
            headset: None,
        })
    }

    /// Gives the headset to the game, or the word on why there is none.
    fn hand_over(&mut self, game: &mut Game) {
        match self.headset.take() {
            Some(Ok(headset)) => game.put_on(headset),
            Some(Err(why)) => game.tell_of_headset(why),
            None => {}
        }
    }

    /// How the pictures are shown from now on. The last one has to be shown before.
    fn present_as(&mut self, mode: wgpu::PresentMode) {
        self.config.present_mode = mode;
        self.surface.configure(&self.gpu.device, &self.config);
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        if size.width > 0 && size.height > 0 {
            (self.config.width, self.config.height) = (size.width, size.height);
            self.surface.configure(&self.gpu.device, &self.config);
        }
    }

    /// Whether the window has another size than its pictures.
    fn is_other(&self, size: PhysicalSize<u32>) -> bool {
        (size.width, size.height) != (self.config.width, self.config.height)
    }

    /// What the next picture is drawn into, if there is anything. The last one has to be shown before.
    fn target(&mut self, size: PhysicalSize<u32>, hidden: &mut bool) -> Option<wgpu::SurfaceTexture> {
        use wgpu::CurrentSurfaceTexture as T;
        match self.surface.get_current_texture() {
            T::Success(texture) => return Some(texture),
            T::Suboptimal(texture) => {
                drop(texture);
                self.resize(size);
            }
            T::Outdated | T::Validation => self.resize(size),
            T::Lost => self.lost.store(true, Ordering::Relaxed),
            T::Occluded => *hidden = true,
            T::Timeout => {}
        }
        None
    }
}

/// A headset has a beat of its own, and the window may not hold it up.
fn present_mode(settings: &Settings, is_worn: bool) -> wgpu::PresentMode {
    // a picture between two others is in the middle only by the beat of the screen
    let beat = settings.graphics.vsync || settings.graphics.frame_generation != FrameGeneration::Off;
    if beat && !is_worn {
        wgpu::PresentMode::AutoVsync
    } else {
        wgpu::PresentMode::AutoNoVsync
    }
}

struct Shell<'a> {
    args: &'a Args,
    folders: Option<&'a Folders>,
    mark: Option<Mark>,
    window: Option<Arc<Window>>,
    screen: Option<Screen>,
    game: Option<Game>,
    pads: Option<GilrsPads>,
    pacer: FramePacer,
    pairing: Pairing,
    /// A picture of the screen, seconds, and when it was asked for.
    refresh: Option<(f64, Instant)>,
    /// The next picture isn't begun before this, for the controls to be as new as they can.
    hold: Option<Instant>,
    /// The pictures of a window which is only tried: how many, how long the processor had to do, and how long the card.
    count: Count,
    /// All of it, milliseconds.
    work: Vec<f64>,
    parts: PartTimes,
    card: CardTimes,
    next: Option<Instant>,
    last: Instant,
    begun: Instant,
    held: bool,
    full: bool,
    /// What the window fills once it is shown.
    unfilled: Option<Fullscreen>,
    focused: bool,
    hidden: bool,
    /// The windows beside this one.
    beside: Beside,
    /// The command key of a Mac is held.
    command: bool,
    recovery: Recovery,
    failure: Option<Message>,
    #[cfg(feature = "diagnostics")]
    diagnostics: Option<super::diagnostics::Diagnostics>,
}

/// Opens the window and plays until it is closed.
pub fn run(args: &Args, folders: Option<&Folders>, mark: Option<Mark>) -> Result<(), Message> {
    let mut events = EventLoop::builder();
    crate::devices::language::guard(&mut events);
    mac::ask_before_quitting(&mut events);
    let events = events.build().map_err(|error| plain(error.to_string()))?;
    mac::hear_quitting(&events);
    let now = Instant::now();
    let mut shell = Shell {
        args,
        folders,
        mark,
        window: None,
        screen: None,
        game: None,
        pads: None,
        pacer: FramePacer::default(),
        pairing: Pairing::default(),
        refresh: None,
        hold: None,
        count: Count::default(),
        work: Vec::new(),
        parts: PartTimes::default(),
        card: CardTimes::default(),
        next: None,
        last: now,
        begun: now,
        held: false,
        full: false,
        unfilled: None,
        focused: true,
        hidden: false,
        beside: Beside::default(),
        command: false,
        recovery: Recovery::default(),
        failure: None,
        #[cfg(feature = "diagnostics")]
        diagnostics: None,
    };
    events
        .run_app(&mut shell)
        .map_err(|error| plain(error.to_string()))?;
    if let Some(game) = &mut shell.game {
        // the last picture is shown before its window goes
        game.renderer().settle();
        game.keep_apart();
    }
    shell.beside.clear();
    // the card and the window go before the mark: a crash in there should be known
    let (failure, mark) = (shell.failure.take(), shell.mark.take());
    drop(shell);
    if let Some(mark) = mark {
        mark.end();
    }
    failure.map_or(Ok(()), Err)
}

impl Shell<'_> {
    fn begin(&mut self, events: &ActiveEventLoop) -> Result<(), Message> {
        let mut setup = start::setup(&self.args.game, self.folders);
        setup.sound = !self.args.mute;
        let settings = crate::settings::lend(setup.settings.clone(), &setup.lent);
        let settings = crate::settings::safe(settings, setup.safe_mode);
        let attributes = Window::default_attributes()
            .with_title("RuSzyna")
            .with_inner_size(window_size(&settings))
            .with_min_inner_size(mac::sized(640, 360))
            .with_active(self.args.quit_after.is_none())
            .with_visible(false);
        let window = events
            .create_window(attributes)
            .map_err(|error| plain(error.to_string()))?;
        let window = Arc::new(window);
        self.full = settings.graphics.window != WindowMode::Windowed;
        self.unfilled = mac::fill_hidden(&window, full_screen(&window, &settings, self.full));
        window.set_ime_allowed(false);
        if let Some(mark) = &mut self.mark {
            mark.enter(Phase::Graphics);
        }
        // a window which is only tried leaves the headset alone, too
        let mut wanted = settings.clone();
        wanted.graphics.headset &= self.args.quit_after.is_none();
        let mut screen = Screen::open(&window, &wanted, self.folders)?;
        tracing::info!("drawn by {}", screen.gpu.name());
        if let Some(mark) = &mut self.mark {
            mark.renderer(&screen.gpu.name());
            mark.enter(Phase::Loading);
        }
        let mut args = self.args.game.clone();
        let lent = crate::settings::lend(setup.settings.clone(), &setup.lent);
        // by itself each drive is another one; pictures without a window and trials are always the same
        args.seed = args
            .seed
            .or_else(|| crate::settings::seed(&lent))
            .or_else(|| Some(start::any_seed()));
        let begin = start::begin(&args, self.folders, &setup.settings)?;
        let mut game = Game::new(&screen.gpu, setup, begin)?;
        game.take_postcards();
        game.set_guard(Arc::clone(&screen.guard));
        screen.hand_over(&mut game);
        game.set_ways(start::ways(&self.args.game, self.folders));
        // one which is only tried is nobody's business
        if self.args.quit_after.is_none() {
            game.set_status(crate::discord::Status::of_program());
            if start::is_of_steam(&self.args.game) {
                game.count_hours(start::hours);
            }
        }
        if let Some(sound) = game.sound() {
            sound.open();
        }
        // a window which is only tried leaves the devices and the keyboard of whoever sits there alone
        self.pads = self
            .args
            .quit_after
            .is_none()
            .then(GilrsPads::new)
            .and_then(|pads| {
                pads.inspect_err(|error| tracing::warn!("gamepads can't be used: {error}"))
                    .ok()
            });
        if self.args.quit_after.is_none() {
            game.connect(Ports::of_this_computer());
            if start::is_first(self.folders) {
                game.offer_layout();
            }
        }
        #[cfg(feature = "diagnostics")]
        {
            self.diagnostics = super::diagnostics::Diagnostics::open(self.args, self.folders)?;
            if self.diagnostics.is_some() {
                // a tool may ask how long the card works
                game.renderer().measure(true);
            }
        }
        (self.game, self.screen, self.window) = (Some(game), Some(screen), Some(window));
        self.last = Instant::now();
        Ok(())
    }

    fn fail(&mut self, events: &ActiveEventLoop, message: Message) {
        self.failure = Some(message);
        events.exit();
    }

    /// Whether a tool or a script has the mouse now, and whether a script has the keyboard: then those of the player are ignored.
    fn taken(&self) -> (bool, bool) {
        #[cfg(feature = "diagnostics")]
        if let Some(diagnostics) = &self.diagnostics {
            return (diagnostics.holds_mouse(), diagnostics.holds_keys());
        }
        (false, false)
    }

    fn draw(&mut self, events: &ActiveEventLoop) {
        if self.game.is_none() || self.failure.is_some() {
            return;
        }
        let now = Instant::now();
        let seconds = (now - self.last).as_secs_f64();
        self.last = now;
        if let (Some(screen), Some(game)) = (&self.screen, &mut self.game)
            && screen.faults.take_full()
        {
            // what was made then is of no use, so all begins anew as on another card, with less on it
            game.card_is_full();
            screen.lost.store(true, Ordering::Relaxed);
        }
        let has_card = match &self.screen {
            Some(screen) => !screen.lost.load(Ordering::Relaxed),
            None => false,
        };
        let has_card = has_card || self.recover(events, now);
        let (Some(window), Some(game)) = (&self.window, &mut self.game) else {
            return;
        };
        #[cfg(feature = "diagnostics")]
        if let Some(diagnostics) = &mut self.diagnostics {
            let size = window.inner_size();
            let framebuffer = self.screen.as_ref().map_or([size.width, size.height], |screen| {
                [screen.config.width, screen.config.height]
            });
            diagnostics.pump(game, [size.width, size.height], framebuffer, true);
        }
        let pads = self.pads.as_mut().map(PadSource::pads).unwrap_or_default();
        let Some(screen) = self.screen.as_mut().filter(|_| has_card) else {
            // the game goes on as far as it can without one
            self.hidden = true;
            game.frame_without_card(seconds, &pads);
            self.obey(events);
            return;
        };
        if self.args.quit_after.is_some()
            && game.progress() == Some(Progress::Playing)
            && let Some((count, time)) = self.count.picture(now)
        {
            let rate = f64::from(count.pictures) / time.as_secs_f64();
            let longest = count.longest.as_secs_f64() * 1000.0;
            let parts = std::mem::take(&mut self.parts);
            let [work, stage, drawing, waiting] = [&self.work, &parts.stage, &parts.drawing, &parts.waiting]
                .map(|times| Spread::of(times).middle);
            let (card, passes) = std::mem::take(&mut self.card).tell();
            self.work.clear();
            tracing::info!(
                "{rate:.0} pictures a second, the longest {longest:.1} ms, {} over 25 ms; processor {work:.2} ms (stage {stage:.2}, drawing {drawing:.2}, waiting {waiting:.2}), card {card:.2} ms",
                count.slow
            );
            if !passes.is_empty() {
                tracing::info!("passes: {passes}");
                tracing::info!("parts: {}", parts.tell());
            }
        }
        let mode = present_mode(game.settings(), game.is_worn());
        if screen.config.present_mode != mode {
            game.renderer().settle();
            screen.present_as(mode);
        }
        let size = window.inner_size();
        self.hidden = size.width == 0 || size.height == 0;
        if !self.hidden && self.pairing.is_on() && pairs::can_pair(game) {
            self.draw_pair(now, seconds, &pads);
            self.obey(events);
            return;
        }
        // With VSync the next target comes when the screen has shown another picture: what the player wants is asked after that wait. Else
        // the last picture is still on its way to the card while the world of the next one is prepared.
        let ahead = !self.hidden && screen.config.present_mode != wgpu::PresentMode::AutoVsync;
        game.renderer().set_overlap(ahead);
        let shown = (screen.config.width, screen.config.height);
        let begun = Instant::now();
        let step = ahead.then(|| game.begin(shown, seconds, &pads));
        game.renderer().settle();
        let worked = begun.elapsed();
        let texture = if self.hidden {
            None
        } else {
            screen.target(size, &mut self.hidden)
        };
        let Some(texture) = texture else {
            // the game goes on also when nobody looks: keys are let go, and the sound and the pause are as the settings say
            match (step, screen.lost.load(Ordering::Relaxed)) {
                (Some(step), true) => game.end_without_card(step),
                (Some(step), false) => game.end(step, None),
                (None, true) => game.frame_without_card(seconds, &pads),
                (None, false) => game.frame_unseen(seconds, &pads),
            }
            self.obey(events);
            return;
        };
        let view = texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let target = Target {
            view: &view,
            format: screen.config.format,
            size: shown,
        };
        let begun = Instant::now();
        let step = step.unwrap_or_else(|| game.begin(shown, seconds, &pads));
        let mut system = System {
            events,
            gpu: &screen.gpu,
            format: screen.config.format,
        };
        let beside = self.beside.prepare(&mut system, window, game, now);
        match &beside {
            Some(ready) => game.end_with(step, &target, &self.beside.targets(ready)),
            None => game.end(step, Some(&target)),
        }
        if self.args.quit_after.is_some() {
            game.renderer().measure(self.args.passes);
            self.work.push((worked + begun.elapsed()).as_secs_f64() * 1000.0);
            self.parts.add(game.measured());
            self.card.add(game.renderer().times());
        }
        let worked = worked + begun.elapsed();
        window.pre_present_notify();
        game.renderer().show(texture);
        if let Some(ready) = beside {
            self.beside.show(ready, game.renderer());
        }
        if ahead && !game.is_worn() && game.settings().graphics.low_latency {
            // what the player does meanwhile is in the next picture
            game.renderer().catch_up();
        }
        self.recovery.picture(now);
        if game.progress() == Some(Progress::Playing)
            && let Some(mark) = &mut self.mark
        {
            mark.enter(Phase::Running);
        }
        self.follow_pace(seconds, worked, Duration::ZERO);
        self.obey(events);
    }

    /// Does what the game wants of the window.
    fn obey(&mut self, events: &ActiveEventLoop) {
        let (Some(window), Some(game)) = (&self.window, &mut self.game) else {
            return;
        };
        let wants = game.take_wants();
        let over = self
            .args
            .quit_after
            .is_some_and(|seconds| self.begun.elapsed().as_secs_f64() > seconds);
        if wants.quit || over {
            tracing::info!(
                "{} pictures in {:.1} s",
                game.pictures(),
                self.begun.elapsed().as_secs_f64()
            );
            events.exit();
            return;
        }
        if wants.toggle_full_screen {
            self.full = !mac::is_full(window, self.full);
            window.set_fullscreen(full_screen(window, game.settings(), self.full));
        }
        if wants.window {
            let settings = game.settings().clone();
            let was_full = mac::is_full(window, self.full);
            self.full = settings.graphics.window != WindowMode::Windowed;
            window.set_fullscreen(full_screen(window, &settings, self.full));
            if !self.full && mac::takes_size(was_full) {
                // the system may give another size; it is told of as a change
                let _ = window.request_inner_size(window_size(&settings));
            }
            if let Some(screen) = &mut self.screen {
                // no picture may be on its way into a surface which is made anew
                game.renderer().settle();
                screen.config.desired_maximum_frame_latency = WAITING;
                self.pairing.forget();
                let mode = present_mode(&settings, game.is_worn());
                screen.present_as(mode);
            }
        }
        // the keyboard may be in a window beside this one, which needs the pointer
        self.hold(wants.grab && self.focused && self.args.quit_after.is_none());
    }

    fn hold(&mut self, held: bool) {
        let Some(window) = &self.window else { return };
        if held == self.held {
            return;
        }
        self.held = held;
        let mode = if held {
            CursorGrabMode::Locked
        } else {
            CursorGrabMode::None
        };
        let done = window.set_cursor_grab(mode).or_else(|_| {
            // Windows can't lock it: it is kept in the window and put back to the middle
            window.set_cursor_grab(if held {
                CursorGrabMode::Confined
            } else {
                CursorGrabMode::None
            })
        });
        if let Err(error) = done {
            tracing::warn!("the pointer can't be held: {error}");
        }
        window.set_cursor_visible(!held);
        self.centre();
    }

    /// Puts the pointer into the middle, so that it neither leaves the window nor shows somewhere odd afterwards.
    fn centre(&self) {
        if let Some(window) = &self.window {
            let size = window.inner_size();
            let middle = PhysicalPosition::new(size.width / 2, size.height / 2);
            // where it isn't possible nothing depends on it
            let _ = window.set_cursor_position(middle);
        }
    }

    /// Asks for a new card after the old one was lost, when it is time to, and brings everything there again. True when there is one. When
    /// there will be none the game ends, after it has saved what it can.
    fn recover(&mut self, events: &ActiveEventLoop, now: Instant) -> bool {
        let (Some(window), Some(game)) = (&self.window, &mut self.game) else {
            return false;
        };
        match self.recovery.turn(now) {
            Turn::Waits => false,
            Turn::Tries => {
                // the old surface has to be gone before the window gets another one
                game.renderer().settle();
                self.beside.clear();
                // and so has a headset, which holds the old card
                game.take_off();
                self.screen = None;
                match Screen::open(window, game.settings(), self.folders) {
                    Ok(mut screen) => {
                        tracing::info!("the graphics card is back: {}", screen.gpu.name());
                        game.set_guard(Arc::clone(&screen.guard));
                        game.rebuild(&screen.gpu);
                        screen.hand_over(game);
                        self.screen = Some(screen);
                        true
                    }
                    Err(message) => {
                        tracing::warn!("the graphics card isn't back yet: {message}");
                        false
                    }
                }
            }
            Turn::GivesUp => {
                game.rescue();
                self.fail(events, say("fault.card_gone"));
                false
            }
        }
    }
}

fn window_size(settings: &Settings) -> Size {
    let side = |own: u32, usual: u32| if own == 0 { usual } else { own };
    mac::sized(
        side(settings.graphics.width, 1280),
        side(settings.graphics.height, 720),
    )
}

fn full_screen(window: &Window, settings: &Settings, full: bool) -> Option<Fullscreen> {
    if !full {
        return None;
    }
    // one which was unplugged since is no reason to have none
    let chosen = (settings.graphics.monitor as usize).checked_sub(1);
    let monitor = chosen
        .and_then(|number| window.available_monitors().nth(number))
        .or_else(|| window.current_monitor())
        .or_else(|| window.primary_monitor());
    if !mac::captures(settings.graphics.window) {
        return Some(Fullscreen::Borderless(monitor));
    }
    // the size the player wants, or the largest there is, as often a second as can be
    let wanted = (settings.graphics.width, settings.graphics.height);
    let modes = monitor
        .as_ref()
        .map(|monitor| monitor.video_modes().collect::<Vec<_>>());
    let best = modes.unwrap_or_default().into_iter().max_by_key(|mode| {
        let size = mode.size();
        (
            (size.width, size.height) == wanted,
            u64::from(size.width) * u64::from(size.height),
            mode.bit_depth(),
            mode.refresh_rate_millihertz(),
        )
    });
    Some(best.map_or(Fullscreen::Borderless(monitor), Fullscreen::Exclusive))
}

impl ApplicationHandler for Shell<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        if let Err(message) = self.begin(events) {
            self.fail(events, message);
            return;
        }
        self.draw(events);
        if let Some(window) = &self.window {
            // it is shown with its first picture, so nothing flashes
            window.set_visible(true);
            window.focus_window();
            mac::fill_shown(window, self.unfilled.take());
        }
    }

    /// The system wants the game to end. Nothing else is sent so.
    fn user_event(&mut self, events: &ActiveEventLoop, (): ()) {
        match &mut self.game {
            Some(game) => game.event(Event::Close),
            None => events.exit(),
        }
    }

    fn window_event(&mut self, events: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let (no_mouse, no_keys) = self.taken();
        let Some(game) = &mut self.game else { return };
        let Some(window) = &self.window else { return };
        let Some(event) = self.beside.event((id, event), window, game) else {
            return;
        };
        let beside = self.beside.what(id);
        // a line in a panel takes what is typed there
        let tell = |game: &mut Game, event: Event| {
            let is_taken = beside.as_ref().is_some_and(|what| game.typed_apart(what, &event));
            if !is_taken {
                game.event(event);
            }
        };
        match event {
            WindowEvent::KeyboardInput { .. } if no_keys => {}
            WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
                if no_mouse => {}
            WindowEvent::CloseRequested => game.event(Event::Close),
            WindowEvent::Destroyed => events.exit(),
            WindowEvent::Resized(size) => {
                if let Some(screen) = &mut self.screen {
                    game.renderer().settle();
                    screen.resize(size);
                }
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                if self.beside.focus(focused) {
                    game.event(Event::Focus(focused));
                }
                self.obey(events);
            }
            WindowEvent::KeyboardInput {
                event, is_synthetic, ..
            } => {
                let pressed = event.state == ElementState::Pressed;
                // keys which were held before the window had the keyboard mean nothing here
                if is_synthetic && pressed {
                    return;
                }
                if let PhysicalKey::Code(code) = event.physical_key
                    && let Some(key) = Key::from_code(&format!("{code:?}"))
                {
                    if mac::closes(key, pressed && self.command) {
                        game.event(Event::Close);
                        return;
                    }
                    tell(game, Event::Key(key, pressed));
                }
                if let Some(text) = event.text.filter(|_| pressed) {
                    let letters: String = text.chars().filter(|letter| !letter.is_control()).collect();
                    if !letters.is_empty() {
                        tell(game, Event::Text(letters));
                    }
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let key = match button {
                    MouseButton::Left => Key::MouseLeft,
                    MouseButton::Right => Key::MouseRight,
                    MouseButton::Middle => Key::MouseMiddle,
                    MouseButton::Back => Key::MouseBack,
                    MouseButton::Forward => Key::MouseForward,
                    MouseButton::Other(_) => return,
                };
                game.event(Event::Key(key, state == ElementState::Pressed));
            }
            WindowEvent::MouseWheel { delta, .. } => {
                game.event(Event::Wheel(mac::notches(delta, window.scale_factor())));
            }
            WindowEvent::CursorMoved { position, .. } => {
                if !self.held {
                    game.event(Event::Pointer(Vec2::new(position.x as f32, position.y as f32)));
                }
            }
            WindowEvent::CursorLeft { .. } => game.event(Event::PointerGone),
            WindowEvent::ModifiersChanged(modifiers) => self.command = modifiers.state().super_key(),
            WindowEvent::ScaleFactorChanged { .. } => {
                // the window is as large as before for the eye, with another number of pixels: some systems tell it only here
                let size = window.inner_size();
                if let Some(screen) = self.screen.as_mut().filter(|screen| screen.is_other(size)) {
                    game.renderer().settle();
                    screen.resize(size);
                }
            }
            WindowEvent::RedrawRequested => {
                self.draw(events);
                if let Some(window) = self.window.as_ref().filter(|_| self.beside.is_held()) {
                    window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _: &ActiveEventLoop, _: DeviceId, event: DeviceEvent) {
        if self.taken().0 {
            return;
        }
        if let DeviceEvent::MouseMotion { delta: (x, y) } = event
            && self.held
            && self.focused
        {
            if let Some(game) = &mut self.game {
                game.event(Event::Mouse(x, y));
            }
            self.centre();
        }
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        let now = Instant::now();
        self.beside.calm(self.game.as_mut(), self.focused);
        if let Some(next) = self.next {
            if now + EARLY < next {
                events.set_control_flow(ControlFlow::WaitUntil(next - EARLY));
                return;
            }
            while Instant::now() < next {
                std::hint::spin_loop();
            }
        }
        self.draw(events);
        let limit = self
            .game
            .as_ref()
            .map_or(0, |game| game.settings().graphics.max_fps);
        let frame = if self.game.as_ref().is_some_and(Game::is_worn) {
            // each waits for the headset already
            Duration::ZERO
        } else if self.hidden {
            HIDDEN
        } else {
            frame_time(limit)
        };
        self.next = self.pacer.next_frame(Instant::now(), frame).max(self.hold.take());
        events.set_control_flow(match self.next {
            Some(next) => ControlFlow::WaitUntil(next - EARLY),
            None => ControlFlow::Poll,
        });
    }
}
