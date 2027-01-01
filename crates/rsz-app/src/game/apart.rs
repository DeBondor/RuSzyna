// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/pythonscreenviewer.cpp, scripting/PyInt.cpp,
// rendering/opengl46/opengl46renderer.cpp (extra viewports)
//! What stands in windows beside that of the game: which there are, what is drawn into them, and what the player does there. With all of it
//! off, as the game comes, nothing here is asked for anything but whether it is on.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::Vec2;
use rsz_launcher_core::settings::views::{ExtraView, MOST, ScreenView, extra_views, screen_views};
use rsz_launcher_core::settings::{Section, Setting, SettingKind, Settings};
use rsz_launcher_core::text::Message;
use rsz_render::Target;
use serde_json::Value as Json;

use super::hands::nav_key;
use super::{Event, Game, State};
use crate::apart::kept::Kept;
use crate::apart::monitors::{Monitor, find, of_window};
use crate::apart::{Area, Happened, Panel, Place, Wanted, What};
use crate::play::Play;
use crate::play::views::{Pane, Stands, WorldView};
use crate::screens::{Ask, Menu, conductor, map, task, timetable, trains, vehicle};
use crate::text::{say, say_with};
use crate::ui::paint::Painter;
use crate::ui::{Ui, UiInput};

/// What the ids of the page begin with.
const SECTION: &str = "apart";
/// The places of the windows are written down when nothing was moved for so long, seconds.
const RESTS: f64 = 1.0;
/// A view which wasn't drawn for so many pictures begins anew: what it remembers of the world is too old.
const TOO_OLD: u64 = 30;
/// The size the window of a screen has at first, pixels.
const SCREEN: (u32, u32) = (640, 480);

/// A screen of the cab which can have a window.
#[derive(Clone, Debug, PartialEq)]
struct CabScreen {
    /// Its name here.
    name: String,
    /// Its number in the cab. Nothing while the cab is without power.
    number: Option<usize>,
    /// What the settings say of it.
    view: Option<ScreenView>,
}

/// A panel in a window of its own.
struct PanelWindow {
    ui: Ui,
    painter: Painter,
    input: UiInput,
    map: map::State,
    part: usize,
}

/// A view of the world.
#[derive(Clone, Copy, Debug)]
struct View {
    stands: Stands,
    range: f32,
    scale: f32,
}

/// When a view was drawn last, and whether the world changed at once since.
#[derive(Clone, Copy, Debug, Default)]
struct Drawn {
    picture: u64,
    missed_cut: bool,
}

/// All of it.
#[derive(Default)]
pub(super) struct Apart {
    /// By the settings: the world on monitors, screens, panels.
    on: [bool; 3],
    kept: Kept,
    /// What `graphics.extra_views` and `graphics.screen_views` hold.
    lists: (Vec<ExtraView>, Vec<ScreenView>),
    /// How far the monitors at the sides are turned, radians.
    angle: f64,
    monitors: Vec<Monitor>,
    /// Where the picture of the game is on the desktop.
    main: Option<Area>,
    /// Monitors which are wanted and not there, and the player knows.
    missing: Vec<String>,
    /// The cab the screens were looked for in last.
    cab: Option<u64>,
    screens: Vec<CabScreen>,
    views: HashMap<u8, View>,
    drawn: HashMap<u8, Drawn>,
    panels: HashMap<Panel, PanelWindow>,
    wanted: Vec<Wanted>,
    pointers: HashMap<What, Vec2>,
    asked: Vec<Ask>,
    /// Seconds since a window was moved.
    rests: f64,
}

/// Whether what the settings call a screen is this one. The original goes by the path from its folder; here the script alone will do, with its
/// ending or without.
fn is_called(surface: &str, folder: &str, script: &str) -> bool {
    let plain = |name: &str| name.replace('\\', "/").trim_matches('/').to_lowercase();
    let (surface, script) = (plain(surface), plain(script));
    let whole = format!("{}/{script}", plain(folder));
    let file = script.rsplit('/').next().unwrap_or(&script);
    let bare = file.rsplit_once('.').map_or(file, |(bare, _)| bare);
    [&*whole, &*script, file, bare].contains(&&*surface)
        || whole.rsplit_once('.').is_some_and(|(whole, _)| whole == surface)
}

/// The name of a script without its folder and its ending, for the player.
fn short(script: &str) -> &str {
    let file = script.rsplit(['/', '\\']).next().unwrap_or(script);
    file.rsplit_once('.').map_or(file, |(bare, _)| bare)
}

/// How fine a view is drawn for a picture of this size on the monitor: it always fills it.
fn share(size: (u32, u32), monitor: (u32, u32)) -> f32 {
    let part = |own: u32, whole: u32| {
        if own == 0 {
            1.0
        } else {
            own as f32 / whole.max(1) as f32
        }
    };
    part(size.0, monitor.0)
        .max(part(size.1, monitor.1))
        .clamp(0.1, 1.0)
}

impl Apart {
    pub fn new(dir: Option<&rsz_vfs::UserDir>) -> Self {
        Self {
            kept: Kept::load(dir),
            ..Self::default()
        }
    }

    fn is_on(&self) -> bool {
        self.on != [false; 3]
    }

    /// By these settings from now on. What can't be read was refused when it was set, so an entry too many is only told in the log.
    fn take(&mut self, settings: &Settings) {
        let graphics = &settings.graphics;
        self.on = [
            graphics.extra_monitors,
            graphics.screen_windows,
            graphics.panel_windows,
        ];
        self.angle = graphics.monitor_angle.to_radians();
        let wrong = |entry: String| tracing::warn!("no window can be made of \"{entry}\"");
        let views = extra_views(&graphics.extra_views)
            .map_err(wrong)
            .unwrap_or_default();
        let screens = screen_views(&graphics.screen_views)
            .map_err(wrong)
            .unwrap_or_default();
        if (&views, &screens) != (&self.lists.0, &self.lists.1) {
            self.lists = (views, screens);
            // what they say of the screens is looked for again
            self.cab = None;
        }
        self.missing.clear();
    }

    /// The pane of the window of the game, if the settings give it one.
    fn of_main(&self) -> Option<Pane> {
        let own = |view: &&ExtraView| view.monitor.is_none();
        let view = self.lists.0.iter().find(own).filter(|_| self.on[0])?;
        Pane::of(&view.screen)
    }

    /// The monitor of a name. One which isn't there is told once, and again only after it was there.
    fn monitor(&mut self, name: &str, told: &mut Vec<Message>) -> Option<Monitor> {
        let found = find(&self.monitors, name).cloned();
        let is_known = self.missing.iter().any(|own| own == name);
        match (&found, is_known) {
            (None, false) if !self.monitors.is_empty() => {
                tracing::warn!("the monitor \"{name}\" isn't there, the game goes on without what it shows");
                told.push(say_with("apart.no_monitor", &[("name", name)]));
                self.missing.push(name.to_owned());
            }
            (Some(monitor), true) => {
                tracing::info!(
                    "the monitor \"{name}\" is there again, as {}",
                    monitor.described()
                );
                self.missing.retain(|own| own != name);
            }
            _ => {}
        }
        found
    }

    /// The screens of the cab the player is in. Without power they stay, and are black.
    fn look_for_screens(&mut self, play: &Play) {
        let displays = play.displays();
        let cab = displays.phone_generation();
        if self.cab == Some(cab) {
            return;
        }
        self.cab = Some(cab);
        let found = displays.own_screens();
        if found.is_empty() {
            for screen in &mut self.screens {
                screen.number = None;
            }
            return;
        }
        self.screens.clear();
        for (number, folder, script) in found {
            let mut name = short(&script).to_owned();
            // the same script may draw several screens
            let same = |own: &CabScreen| own.name == name || own.name.starts_with(&format!("{name} #"));
            let count = self.screens.iter().filter(|own| same(own)).count();
            let view = self
                .lists
                .1
                .iter()
                .find(|view| is_called(&view.surface, &folder, &script));
            let view = view.filter(|_| count == 0).cloned();
            if count > 0 {
                name = format!("{name} #{}", count + 1);
            }
            self.screens.push(CabScreen {
                name,
                number: Some(number),
                view,
            });
        }
    }

    fn want_worlds(&mut self, told: &mut Vec<Message>) {
        self.views.clear();
        let Some(main) = self.main else { return };
        let lists = std::mem::take(&mut self.lists);
        if lists.0.is_empty() {
            let own = of_window(&self.monitors, &main);
            let others = (0_u8..).zip(&self.monitors);
            for (number, monitor) in others
                .filter(|(number, _)| Some(usize::from(*number)) != own)
                .take(MOST)
            {
                let stands = Stands::Beside {
                    main,
                    place: monitor.area,
                    angle: self.angle,
                };
                let view = View {
                    stands,
                    range: 1.0,
                    scale: 1.0,
                };
                self.views.insert(number, view);
                self.wanted.push(Wanted {
                    what: What::World(number),
                    title: format!("RuSzyna {}", monitor.name),
                    place: Place::Fills(monitor.area),
                    on_top: false,
                });
            }
        }
        for (number, view) in (0_u8..).zip(&lists.0) {
            let Some(name) = &view.monitor else { continue };
            let (Some(monitor), Some(pane)) = (self.monitor(name, told), Pane::of(&view.screen)) else {
                continue;
            };
            self.views.insert(
                number,
                View {
                    stands: Stands::At(pane),
                    range: view.range as f32,
                    scale: share(view.size, monitor.area.size),
                },
            );
            self.wanted.push(Wanted {
                what: What::World(number),
                title: format!("RuSzyna {name}"),
                place: Place::Fills(monitor.area),
                on_top: false,
            });
        }
        self.lists = lists;
    }

    fn want_screens(&mut self, told: &mut Vec<Message>) {
        for screen in std::mem::take(&mut self.screens) {
            let what = What::Screen(screen.name.clone());
            if self.kept.is_open(&what, screen.view.is_some()) {
                let named = screen.view.as_ref().and_then(|view| view.monitor.as_deref());
                let size = screen.view.as_ref().map_or(SCREEN, |view| view.size);
                let place = match named {
                    Some(name) => self.monitor(name, told).map(|monitor| Place::Fills(monitor.area)),
                    None => Some(self.kept.place(&what, size, &self.monitors)),
                };
                self.wanted.extend(place.map(|place| Wanted {
                    what,
                    title: screen.name.clone(),
                    place,
                    on_top: self.kept.on_top,
                }));
            }
            self.screens.push(screen);
        }
    }

    /// The menus whose facts the panels need as well.
    pub fn menus(&self) -> impl Iterator<Item = Menu> + '_ {
        self.panels.keys().map(|panel| match panel {
            Panel::Map => Menu::Map,
            Panel::Trains => Menu::Trains,
            Panel::Vehicle => Menu::Vehicle,
            Panel::Conductor => Menu::Conductor,
            Panel::Timetable | Panel::Task => Menu::Task,
        })
    }

    /// Whether a panel has a window.
    pub fn has(&self, panel: Panel) -> bool {
        self.panels.contains_key(&panel)
    }

    /// The page of the settings which opens and closes the windows. Nothing while all of it is off.
    pub fn section(&self) -> Option<Section> {
        if !(self.on[1] || self.on[2]) {
            return None;
        }
        let switch = |id: String, name: Message, help: &str, value: bool| Setting {
            id: format!("{SECTION}.{id}"),
            name,
            help: say(help),
            kind: SettingKind::Switch,
            by_quality: false,
            advanced: false,
            value: value.into(),
            usual: false.into(),
        };
        let mut settings = vec![switch(
            "on_top".into(),
            say("apart.on_top"),
            "apart.on_top_help",
            self.kept.on_top,
        )];
        if self.on[1] {
            settings.extend(self.screens.iter().map(|screen| {
                let what = What::Screen(screen.name.clone());
                switch(
                    format!("screen.{}", screen.name),
                    say_with("apart.screen", &[("name", &screen.name)]),
                    "apart.screen_help",
                    self.kept.is_open(&what, screen.view.is_some()),
                )
            }));
        }
        if self.on[2] {
            settings.extend(Panel::ALL.map(|panel| {
                switch(
                    format!("panel.{}", panel.word()),
                    say(panel.title()),
                    "apart.panel_help",
                    self.kept.is_open(&What::Panel(panel), false),
                )
            }));
        }
        Some(Section {
            id: SECTION.to_owned(),
            name: say("apart.title"),
            settings,
        })
    }

    /// Another value for an entry of the page. False if it is none of it.
    pub fn set(&mut self, id: &str, value: &Json) -> bool {
        let Some(id) = id.strip_prefix(SECTION).and_then(|id| id.strip_prefix('.')) else {
            return false;
        };
        let on = value.as_bool().unwrap_or_default();
        if id == "on_top" {
            self.kept.set_on_top(on);
        } else if let Some(name) = id.strip_prefix("screen.") {
            self.kept.open(&What::Screen(name.to_owned()), on);
        } else if let Some(word) = id.strip_prefix("panel.") {
            let panel = Panel::ALL.into_iter().find(|panel| panel.word() == word);
            if let Some(panel) = panel {
                self.kept.open(&What::Panel(panel), on);
            }
        }
        true
    }

    /// What was made on the old card is made again.
    pub fn forget_card(&mut self) {
        self.panels.clear();
        self.drawn.clear();
    }

    /// Closes them all and forgets where they stood.
    pub fn reset(&mut self) {
        self.kept.reset();
    }
}

impl Game {
    /// Whether the window has to tell where the monitors are ([`Game::set_desktop`]), for something may stand in windows of its own.
    pub fn has_apart(&self) -> bool {
        self.apart.is_on()
    }

    /// The monitors there are now, and where the picture of the game is among them.
    pub fn set_desktop(&mut self, monitors: Vec<Monitor>, main: Area) {
        if monitors != self.apart.monitors {
            for monitor in &monitors {
                let (wide, high) = monitor.area.size;
                tracing::info!("monitor {}, {wide} x {high}", monitor.described());
            }
            self.apart.monitors = monitors;
        }
        self.apart.main = Some(main);
    }

    /// The windows there are to be beside that of the game.
    pub fn apart(&self) -> &[Wanted] {
        &self.apart.wanted
    }

    pub(super) fn take_apart_settings(&mut self) {
        self.apart.take(&self.settings);
        let pane = self.apart.of_main().filter(|_| !self.is_worn());
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state {
            play.set_pane(pane);
        }
    }

    /// What is to stand in windows now.
    pub(super) fn follow_apart(&mut self, seconds: f64) {
        if !self.apart.is_on() && self.apart.wanted.is_empty() {
            return;
        }
        let mut told = Vec::new();
        let is_worn = self.is_worn();
        let apart = &mut self.apart;
        apart.wanted.clear();
        apart.rests += seconds;
        if apart.rests > RESTS {
            apart.kept.save(self.setup.settings_dir.as_ref());
        }
        // whoever wears a headset sees no monitor, and the card has enough to do
        if let State::Playing(play) = &mut self.state
            && !is_worn
        {
            play.set_pane(apart.of_main());
            if apart.on[0] {
                apart.want_worlds(&mut told);
            }
            if apart.on[1] {
                apart.look_for_screens(play);
                apart.want_screens(&mut told);
            }
            if apart.on[2] {
                for panel in Panel::ALL {
                    let what = What::Panel(panel);
                    if apart.kept.is_open(&what, false) {
                        let place = apart.kept.place(&what, panel.size(), &apart.monitors);
                        apart.wanted.push(Wanted {
                            what,
                            title: String::new(),
                            place,
                            on_top: apart.kept.on_top,
                        });
                    }
                }
            }
        } else if let State::Playing(play) = &mut self.state {
            play.set_pane(None);
        }
        let wanted = &self.apart.wanted;
        let is_wanted = |what: &What| wanted.iter().any(|wanted| wanted.what == *what);
        self.apart
            .panels
            .retain(|panel, _| is_wanted(&What::Panel(*panel)));
        self.apart.pointers.retain(|what, _| is_wanted(what));
        let language = self.language();
        for wanted in &mut self.apart.wanted {
            if let What::Panel(panel) = wanted.what {
                wanted.title = say(panel.title()).text(language).to_owned();
            }
        }
        for message in told {
            self.toasts.say(message);
        }
        for ask in std::mem::take(&mut self.apart.asked) {
            self.answer_apart(ask);
        }
    }

    /// Writes down where the windows stand.
    pub fn keep_apart(&mut self) {
        self.apart.kept.save(self.setup.settings_dir.as_ref());
    }

    /// Something happened to one of the windows.
    pub fn of_apart(&mut self, what: &What, happened: Happened) {
        let apart = &mut self.apart;
        let panel = match what {
            What::Panel(panel) => apart.panels.get_mut(panel),
            _ => None,
        };
        match happened {
            Happened::Closed => match what {
                // a view of the world has no frame to close it by, but the keyboard of the system does it
                What::World(_) => self.set(|settings| settings.set("graphics.extra_monitors", &false.into())),
                _ => apart.kept.open(what, false),
            },
            Happened::Broken(why) => {
                tracing::warn!("a window can't be shown, {what:?}: {why}");
                self.toasts.say(say("apart.broken"));
            }
            Happened::Moved(position) => {
                apart.rests = 0.0;
                apart.kept.moved(what, position);
            }
            Happened::Resized(size) => {
                apart.rests = 0.0;
                apart.kept.resized(what, size);
            }
            Happened::Pointer(at) => {
                apart.pointers.insert(what.clone(), at);
            }
            Happened::PointerGone => drop(apart.pointers.remove(what)),
            Happened::Button(pressed) => {
                if let Some(panel) = panel {
                    panel.input.held = pressed;
                    panel.input.pressed |= pressed;
                    panel.input.released |= !pressed;
                } else if let (What::Screen(name), true) = (what, pressed) {
                    self.touch_screen(what, name);
                }
            }
            Happened::Wheel(notches) => {
                if let Some(panel) = panel {
                    panel.input.wheel += notches;
                }
            }
        }
    }

    /// Something typed while the window has the keyboard. True if it was for a line there and not for the train.
    pub fn typed_apart(&mut self, what: &What, event: &Event) -> bool {
        let What::Panel(panel) = what else { return false };
        let Some(window) = self.apart.panels.get_mut(panel) else {
            return false;
        };
        if !window.ui.is_writing() {
            return false;
        }
        match event {
            Event::Key(key, true) => window.input.keys.extend(nav_key(*key, self.modifiers.shift)),
            Event::Text(text) => window.input.typed.push_str(text),
            // a key let go was perhaps pressed before
            _ => return false,
        }
        true
    }

    /// A click in the window of a screen is a touch of the screen, where the original has it too.
    fn touch_screen(&mut self, what: &What, name: &str) {
        let Some(at) = self.apart.pointers.get(what) else {
            return;
        };
        let Some(screen) = self.apart.screens.iter().find(|screen| screen.name == name) else {
            return;
        };
        // the pointer is told in shares of the window
        let place = match &screen.view {
            Some(view) => view.on_screen(at.to_array()),
            None => (at.cmpge(Vec2::ZERO).all() && at.cmple(Vec2::ONE).all()).then_some([at.x, 1.0 - at.y]),
        };
        if let (State::Playing(play), Some(number), Some(place)) = (&mut self.state, screen.number, place) {
            play.displays_mut().phone_touch(number, place);
        }
    }

    /// The views of the world which are drawn with the picture of the game.
    pub(super) fn world_views<'t>(&mut self, others: &[(&What, Target<'t>)]) -> Vec<WorldView<'t>> {
        let number = self.pictures;
        let is_cut = match &self.state {
            State::Playing(play) => play.is_cut(),
            _ => false,
        };
        let apart = &mut self.apart;
        if is_cut {
            for drawn in apart.drawn.values_mut() {
                drawn.missed_cut = true;
            }
        }
        let worlds = others.iter().filter_map(|(what, target)| match what {
            What::World(world) => Some((*world, *target)),
            _ => None,
        });
        let views = worlds.filter_map(|(world, target)| {
            let view = apart.views.get(&world)?;
            let drawn = apart.drawn.entry(world).or_default();
            let cut = drawn.missed_cut || number > drawn.picture + TOO_OLD;
            *drawn = Drawn {
                picture: number,
                missed_cut: false,
            };
            Some(WorldView {
                number: world,
                stands: view.stands,
                range: view.range,
                scale: view.scale,
                cut,
                target,
            })
        });
        views.collect()
    }

    /// Draws the windows which don't show the world.
    pub(super) fn draw_apart(&mut self, others: &[(&What, Target<'_>)], seconds: f64) {
        for (what, target) in others {
            match what {
                What::World(_) => {}
                What::Screen(name) => self.draw_screen(name, target),
                What::Panel(panel) => self.draw_panel(*panel, target, seconds),
            }
        }
    }

    fn draw_screen(&mut self, name: &str, target: &Target<'_>) {
        let screen = self.apart.screens.iter().find(|screen| screen.name == name);
        let number = screen.and_then(|screen| screen.number);
        let picture = match (&self.state, number) {
            (State::Playing(play), Some(number)) => play.displays().picture_of(number),
            _ => None,
        };
        let part = screen
            .and_then(|screen| screen.view.as_ref())
            .map_or((Vec2::ZERO, Vec2::ONE), |view| {
                let pair = |pair: [f64; 2]| Vec2::new(pair[0] as f32, pair[1] as f32);
                let (offset, scale) = (pair(view.offset), pair(view.scale));
                // the original counts from the foot of the window and of the screen, and the picture begins at the top
                (Vec2::new(offset.x, scale.y - 1.0 - offset.y), scale)
            });
        self.renderer.show_texture(picture, part, target);
    }

    fn draw_panel(&mut self, panel: Panel, target: &Target<'_>, seconds: f64) {
        let State::Playing(play) = &self.state else {
            return;
        };
        let scene = Arc::clone(play.scene());
        let (on_foot, eyes) = (play.is_on_foot(), play.shot().position);
        let keys = self.event_keys();
        let gpu = self.renderer.gpu.clone();
        let interface = &self.settings.interface;
        let (scale, ground) = (interface.scale as f32, interface.background as f32);
        let language = self.language();
        let pointer = self.apart.pointers.get(&What::Panel(panel)).copied();
        let window = self.apart.panels.entry(panel).or_insert_with(|| PanelWindow {
            ui: Ui::default(),
            painter: Painter::new(&gpu),
            input: UiInput::default(),
            map: map::State::default(),
            part: 0,
        });
        let size = Vec2::new(target.size.0 as f32, target.size.1 as f32);
        let held = window.input.held;
        let mut input = std::mem::take(&mut window.input);
        window.input.held = held;
        input.pointer = pointer.map(|at| at * size);
        let ui = &mut window.ui;
        // the words are as large as in a game of the usual size: the window is as small as the player wants it
        ui.set_look(language, scale, ground);
        ui.motion.set_still(self.windows.panels.still);
        ui.begin(size, input, seconds);
        let whole = ui.canvas.whole();
        let foot = whole.max.y;
        let service = scene.facts.service.as_deref();
        let asked = match panel {
            Panel::Map => {
                let shown = map::Shown {
                    facts: scene.facts.map.as_ref(),
                    panels: &self.windows.panels,
                    on_foot,
                    foot,
                };
                map::show(ui, &mut window.map, &shown)
            }
            Panel::Timetable => {
                let now = scene.weather.seconds;
                let amount = crate::screens::panels::Amount::Full;
                let top = ui.px(20.0);
                timetable::show(ui, amount, service, now, (top, foot - top), whole.max.x);
                None
            }
            Panel::Trains => {
                let shown = trains::Shown {
                    facts: scene.facts.trains.as_deref(),
                    eyes,
                    keys,
                    foot,
                };
                trains::show(ui, &shown)
            }
            Panel::Vehicle => vehicle::show(ui, scene.facts.vehicle.as_deref(), &mut window.part, foot),
            Panel::Conductor => conductor::show(ui, scene.facts.conductor.as_deref(), service, foot),
            Panel::Task => task::page(ui, service, &self.windows.journal),
        };
        ui.end();
        if let Some(words) = ui.take_copies() {
            self.clipboard.put(&words);
        }
        let sounds = ui.take_sounds();
        let commands = window
            .painter
            .draw(&gpu, &mut ui.canvas, target, Some(wgpu::Color::BLACK));
        if let Some(commands) = commands {
            self.renderer.hand_in(commands);
        }
        if let Some(sound) = &mut self.sound {
            sound.of_ui(&sounds);
        }
        match asked {
            Some(Ask::Back) => self.apart.kept.open(&What::Panel(panel), false),
            other => self.apart.asked.extend(other),
        }
    }

    /// What the player asked for in a panel in a window of its own. The menus of the game stay as they are.
    fn answer_apart(&mut self, ask: Ask) {
        match ask {
            Ask::GoTo { position, yaw } => {
                if let State::Playing(play) = &mut self.state {
                    play.go_to(position, yaw);
                }
            }
            Ask::Sit { vehicle, cab } => {
                if let State::Playing(play) = &mut self.state {
                    play.sit(vehicle, cab);
                }
            }
            other => self.answer(other),
        }
    }
}

#[cfg(test)]
mod tests;
