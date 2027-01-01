// SPDX-License-Identifier: MPL-2.0
//! The panels and the windows of a drive: their keys, what they ask of the world, and what becomes of the drive at its end.

use rsz_core::VehicleId;
use rsz_core::glam::Vec2;
use rsz_input::{Command, InputEvent, Key, Phase, PlayerAction};
use rsz_launcher_core::settings::Experience;
use rsz_launcher_core::text::Message;
use rsz_panels::RendererStats;

use super::show::wants_wipers;
use super::{Game, State};
use crate::apart::Panel;
use crate::discord::Status;
use crate::play::{Play, Seen};
use crate::screens::levers::Moved;
use crate::screens::pages::Page;
use crate::screens::panels::{Amount, Panels};
use crate::screens::task::{self, Entry};
use crate::screens::{Ask, Menu, debug, drive, hud, map, steps};
use crate::settings::wishes::Wishes;
use crate::text::plain;
use crate::world::running::facts::Wanted;
use crate::world::running::facts::vehicle::PanelOf;
use crate::world::running::panels::{PanelAct, PictureNow, Shown, needs_picture};
use crate::world::scene::LessonScene;
use crate::world::{Act, Scene};

/// What the panels and the windows remember.
#[derive(Default)]
pub(super) struct Windows {
    pub panels: Panels,
    pub map: map::State,
    pub steps: steps::State,
    pub journal: task::Journal,
    /// The handle which was moved last.
    pub moved: Moved,
    /// How long the name of the duty is still shown, seconds.
    pub duty: f64,
    /// What the dispatcher or the scenery wanted last.
    order: Option<Message>,
    /// The player wants to see nothing but the picture.
    pub hidden: bool,
    /// Which half of the panel of a vehicle is in front.
    pub vehicle_part: usize,
    pub drive: drive::State,
    pub debug: debug::State,
    /// What became of the report asked for in the menu which is open.
    pub report: Option<Message>,
    /// The vehicle whose panel was asked for in the list. None: the nearest one.
    pub vehicle: Option<VehicleId>,
    /// The cursor was hidden before the first window opened.
    pub hides_cursor: bool,
    wanted: Wanted,
}

impl Windows {
    /// As the player left them.
    pub fn new(dir: Option<&rsz_vfs::UserDir>) -> Self {
        Self {
            panels: Panels::load(dir),
            duty: hud::DUTY,
            ..Self::default()
        }
    }
}

/// What has to be known of the world for what is shown. `hints` is whether the player wants to be told what to do, `begins` whether the
/// name of the duty is still to be shown, and `tells` whether friends are told of the train.
fn wanted(
    panels: &Panels,
    (hints, begins, tells, phone): (bool, bool, bool, bool),
    scene: &Scene,
    menus: &[Menu],
    vehicle: Option<VehicleId>,
) -> Wanted {
    let drives = scene.drives || scene.stands;
    Wanted {
        aid: drives && panels.aid != Amount::Off,
        ahead: drives && panels.aid != Amount::Off && panels.ahead,
        steps: drives && hints,
        service: panels.timetable != Amount::Off
            || begins
            || drives
            || tells
            || phone
            || menus
                .iter()
                .any(|menu| matches!(menu, Menu::Conductor | Menu::Pause | Menu::Task | Menu::Phone)),
        map: menus.contains(&Menu::Map),
        trains: menus.contains(&Menu::Trains),
        hands: menus.contains(&Menu::Hands),
        conductor: menus.contains(&Menu::Conductor),
        panel: menus
            .contains(&Menu::Vehicle)
            .then(|| vehicle.map_or(PanelOf::Nearest, PanelOf::Vehicle)),
        log: menus.contains(&Menu::Drive) || menus.contains(&Menu::Quit),
        // the game adds it: only the window knows its page
        debug: None,
    }
}

impl Game {
    /// Gives the settings a page of another part of the game. Its entries are changed, searched and kept by that part.
    pub fn add_page(&mut self, page: Box<dyn Page>) {
        self.pages.push(page);
    }

    /// The keys of the panels and the windows. True when it was one. They have none with Shift or Ctrl, as in the original. That of the
    /// debug mode switches it and opens or closes its window, as both hear it there (`debugtoggle`, `showDebugUI`).
    pub(super) fn window_key(&mut self, key: Key, pressed: bool) -> bool {
        if !matches!(self.state, State::Playing(_)) {
            return false;
        }
        if self.is_debug_key(key) {
            if pressed && self.menus.last().is_none_or(|menu| menu.is_window()) {
                self.toggle_window(Menu::Debug);
                if let State::Playing(play) = &mut self.state {
                    play.act(Act::Input(InputEvent::new(Command::DebugToggle, Phase::Press)));
                }
            }
            return true;
        }
        if self.modifiers.shift || self.modifiers.ctrl {
            return false;
        }
        let top = self.menus.last().copied();
        let is_free = top.is_none_or(Menu::is_window);
        // the key which gives a new meaning to an action mustn't open anything
        if !is_free || self.ui.is_writing() {
            return false;
        }
        let panels = &mut self.windows.panels;
        match key {
            Key::F1 | Key::F2 | Key::F3 if !pressed => return true,
            Key::F1 => panels.aid = panels.aid.next(),
            Key::F2 => panels.timetable = panels.timetable.next(),
            Key::F3 => {
                self.windows.hidden = !self.windows.hidden;
                return true;
            }
            Key::F10 => {
                if pressed {
                    self.toggle_window(Menu::Trains);
                }
                return true;
            }
            _ => return false,
        }
        self.save_panels();
        true
    }

    /// Whether it is the key of the debug mode, which opens the debug window.
    fn is_debug_key(&self, key: Key) -> bool {
        let keys = self.input.config().keys(self.input.context());
        keys.resolve(key, self.modifiers) == Some(Command::DebugToggle.into())
    }

    /// Opens a window, or closes it. Another window in its place is closed.
    pub(super) fn toggle_window(&mut self, menu: Menu) {
        match self.menus.last() {
            Some(top) if *top == menu => self.close_menu(),
            Some(top) if top.is_window() => {
                self.close_menu();
                // it may have been the one below
                if self.menus.last() != Some(&menu) {
                    self.open(menu);
                }
            }
            None => self.open(menu),
            Some(_) => {}
        }
    }

    pub(super) fn save_panels(&self) {
        self.windows.panels.save(self.setup.settings_dir.as_ref());
    }

    /// Whether an event of the window is for a window of the game and not for the train. Only while one is open.
    pub(super) fn is_for_window(&self, key: Key) -> bool {
        if self.ui.is_writing() {
            return true;
        }
        match key {
            Key::MouseLeft | Key::MouseRight => self.pointer.is_some_and(|at| self.ui.is_covered(at)),
            // the key of the map closes it, unless one goes about in it by the keyboard
            Key::Tab => self.ui.is_by_keyboard(),
            Key::Up
            | Key::Down
            | Key::Left
            | Key::Right
            | Key::Enter
            | Key::NumEnter
            | Key::Escape
            | Key::PageUp
            | Key::PageDown
            | Key::Home
            | Key::End => true,
            _ => false,
        }
    }

    /// Asks the world for what is shown, and follows what is done.
    pub(super) fn follow_windows(&mut self, play: &mut Play, seconds: f64) {
        let scene = std::sync::Arc::clone(play.scene());
        let hints = self.wants_steps();
        let passed = if scene.pace.paused { 0.0 } else { seconds };
        // it waits for the timetable, but not for ever: a train may have none
        let is_seen = !self.opens && self.menus.is_empty();
        if is_seen && self.windows.duty > 0.0 {
            let knows = scene.facts.service.is_some() || self.windows.duty < hud::DUTY;
            if knows || !(scene.drives || scene.stands) {
                self.windows.duty -= seconds;
            }
        }
        let drives = scene.drives || scene.stands;
        match scene.driving.as_deref().filter(|_| drives) {
            Some(driving) => self
                .windows
                .moved
                .follow(driving, scene.facts.aid.as_deref(), passed),
            None => self.windows.moved.forget(),
        }
        // one thing after another: what the dispatcher wants comes after the name of the duty
        let has_time = drives && self.windows.duty <= 0.0;
        if let Some(service) = scene.facts.service.as_deref().filter(|_| has_time) {
            let order = service.orders.first();
            if order != self.windows.order.as_ref() {
                self.windows.order = order.cloned();
                if let Some(order) = order {
                    self.toasts.say(order.clone());
                }
            }
        }
        // a panel in a window of its own needs the same facts
        let mut menus = std::borrow::Cow::Borrowed(&self.menus);
        for menu in self.apart.menus() {
            menus.to_mut().push(menu);
        }
        let mut wanted = wanted(
            &self.windows.panels,
            (
                hints,
                self.windows.duty > 0.0,
                self.status.as_ref().is_some_and(Status::is_on),
                self.phone.is_running(),
            ),
            &scene,
            &menus,
            self.windows.vehicle,
        );
        if self.menus.contains(&Menu::Debug) {
            let (page, language) = (self.windows.debug.page, self.language());
            wanted.debug = Some(Shown { page, language });
        } else if self.windows.wanted.debug.is_some() {
            self.windows.debug.close();
        }
        if wanted != self.windows.wanted {
            self.windows.wanted = wanted;
            play.act(Act::Watch(wanted));
        }
        if wanted.debug.is_some_and(|shown| needs_picture(shown.page)) {
            let picture = Box::new(self.picture_now(play, seconds));
            play.act(Act::Panels(PanelAct::Picture(picture)));
        }
        match scene
            .driving
            .as_deref()
            .filter(|_| hints && scene.lesson.is_none())
        {
            Some(driving) => {
                let steps = scene.facts.steps.as_ref().map(|steps| steps.as_slice());
                let now = steps::now(driving, steps, wants_wipers(&scene));
                self.windows.steps.follow(&now, passed);
                if self.windows.duty > 0.0 {
                    self.windows.steps.hold();
                }
            }
            None => self.windows.steps.forget(),
        }
        let is_over = match self.menus.last() {
            Some(Menu::Hands) => !play.is_on_ground(),
            // who sits down to drive has other things to do
            Some(Menu::Conductor) => scene.drives,
            _ => false,
        };
        if is_over {
            self.close_menu();
        }
    }

    /// What the debug window shows of the picture.
    fn picture_now(&self, play: &Play, seconds: f64) -> PictureNow {
        let (shot, graphics) = (play.shot(), &self.settings.graphics);
        let ahead = shot.ahead();
        let milliseconds = |seconds: f64| (seconds * 1000.0) as f32;
        let frame = self.meter.seconds;
        PictureNow {
            camera: shot.position,
            yaw: ahead.x.atan2(ahead.z),
            renderer: RendererStats {
                fov_deg: graphics.field_of_view as f32,
                draw_range_m: crate::settings::reach(&self.settings).objects as f32,
                fps: (1.0 / frame.max(1e-4)) as f32,
                vsync: graphics.vsync,
                slow_motion: if self.speed < 1.0 {
                    (1.0 / self.speed.max(0.01)).round() as u32
                } else {
                    0
                },
                threads: Some(rayon::current_num_threads()),
                // nobody measures it where the world has no thread of its own
                sim_total_ms: Some(play.step_cost())
                    .filter(|cost| *cost > 0.0)
                    .map(milliseconds),
                ..RendererStats::default()
            },
            timings: vec![
                ("mainloop_total", milliseconds(seconds)),
                ("gfx_total", milliseconds(play.costs().1)),
                ("gfx_animate", milliseconds(play.costs().0)),
                ("sim_total", milliseconds(play.step_cost())),
            ],
        }
    }

    /// Whether the player is told what to do and with which key: who drives for the first time, unless they switched it off.
    pub(super) fn wants_steps(&self) -> bool {
        self.settings.interface.hints && self.settings.general.experience == Experience::FirstTime
    }

    /// Notes something which was told, for the page of the task.
    pub(super) fn note(&mut self, play: &Play, text: Message, spoken: bool) {
        let at = play.scene().weather.seconds;
        self.windows.journal.add(Entry { at, text, spoken });
    }

    /// What the player asked for in a window.
    pub(super) fn answer_window(&mut self, ask: Ask) {
        let language = self.language();
        let State::Playing(play) = &mut self.state else {
            return;
        };
        match ask {
            Ask::Do { action, afar } => play.act(Act::Do {
                action: Box::new(action),
                afar,
            }),
            Ask::Command(command) => {
                for phase in [Phase::Press, Phase::Release] {
                    play.act(Act::Input(InputEvent::new(command, phase)));
                }
            }
            Ask::SceneryEvent(key) => play.act(Act::SceneryEvent(key)),
            Ask::GoTo { position, yaw } => {
                play.go_to(position, yaw);
                self.close_menu();
            }
            Ask::Sit { vehicle, cab } => {
                play.sit(vehicle, cab);
                self.close_menu();
            }
            Ask::LookAt(vehicle) => play.look_at(vehicle),
            Ask::Inspect(vehicle) => {
                self.windows.vehicle = Some(vehicle);
                if self.menus.last() != Some(&Menu::Vehicle) && !self.apart.has(Panel::Vehicle) {
                    // on top of the list, which is there again afterwards
                    self.open(Menu::Vehicle);
                }
            }
            Ask::LogPhysics { vehicle, on } => play.act(Act::LogPhysics { vehicle, on }),
            Ask::Panels(act) => play.act(Act::Panels(act)),
            Ask::UseRules => self.use_rules(),
            Ask::Realism(set) => self.set(|settings| {
                rsz_launcher_core::settings::set_realism(settings, set);
                Ok(())
            }),
            Ask::Report => play.act(Act::Report(language)),
            _ => {}
        }
    }

    /// The drive which runs goes by the rules of the settings from now on. In the session of somebody else theirs hold.
    pub(super) fn use_rules(&mut self) {
        let State::Playing(play) = &mut self.state else {
            return;
        };
        let rules = play.scene().facts.rules.clone();
        if rules.is_some_and(|rules| !rules.locked) {
            play.act(Act::Rules(Box::new(self.setup.settings.realism.clone())));
        }
    }

    /// Another value for a setting, wherever it is kept.
    pub fn set_entry(&mut self, id: &str, value: &serde_json::Value) {
        if self.windows.panels.set(id, value) {
            self.save_panels();
        } else if self.apart.set(id, value) {
            self.keep_apart();
        } else if Wishes::has(id) {
            self.wish(id, value);
        } else if !self.pages.iter_mut().any(|page| page.set(id, value)) {
            self.set(|settings| settings.set(id, value));
        }
    }

    /// Everything the settings screen shows as it was at first.
    pub(super) fn reset_entries(&mut self) {
        self.windows.panels.reset();
        self.save_panels();
        self.apart.reset();
        self.keep_apart();
        self.wishes = Wishes::default();
        self.keep_wishes();
        self.pages.iter_mut().for_each(|page| page.reset());
        self.set(|settings| settings.reset(None));
    }

    /// The drive is over: the world writes it into the driving log of the player before the game goes.
    pub(super) fn end_drive(&mut self) {
        if let State::Playing(play) = &mut self.state {
            play.end_drive();
        }
    }

    /// The control which does the next step in the picture.
    pub(super) fn mark_of(&self, play: &Play, now: &steps::Now<'_>, size: Vec2) -> Option<Seen> {
        let mark = now.mark()?;
        play.in_picture(&mark, size.x / size.y.max(1.0))
    }

    /// The key of an action, as it is written on the keyboard.
    pub(super) fn key_of(&self, action: rsz_input::Action) -> Option<String> {
        let map = self.input.config().keys(self.input.context());
        let chords = map.chords(action);
        chords.first().map(|chord| chord.label(self.input_language()))
    }

    /// A lesson whose closing words have the keys of the player.
    pub(super) fn with_keys(&self, lesson: &LessonScene) -> LessonScene {
        let mut lesson = lesson.clone();
        if lesson.is_over() {
            let key = |name: &str| {
                let command = Command::from_name(name);
                command
                    .and_then(|command| self.key_of(command.into()))
                    .unwrap_or_default()
            };
            lesson.words.pl = crate::lesson::with_keys(&lesson.words.pl, key);
            lesson.words.en = crate::lesson::with_keys(&lesson.words.en, key);
        }
        lesson
    }

    /// The language of the names of keys.
    pub(super) fn input_language(&self) -> rsz_input::Language {
        match self.language() {
            rsz_launcher_core::text::Language::Polish => rsz_input::Language::Polish,
            rsz_launcher_core::text::Language::English => rsz_input::Language::English,
        }
    }

    /// The keys for what is to be done.
    pub(super) fn keys_for(&self, now: &steps::Now<'_>) -> Vec<Option<String>> {
        let first = |commands: &[Command]| commands.iter().find_map(|command| self.key_of((*command).into()));
        match now {
            steps::Now::Lesson(lesson) => {
                vec![lesson.command.and_then(|command| self.key_of(command.into()))]
            }
            steps::Now::Advice(advice) => {
                vec![
                    advice
                        .command
                        .and_then(|(command, _)| self.key_of(command.into())),
                ]
            }
            steps::Now::Steps(steps) => steps.iter().map(|step| first(step.commands)).collect(),
            steps::Now::Wipers => vec![self.key_of(Command::WiperSwitchIncrease.into())],
            steps::Now::Nothing => Vec::new(),
        }
    }

    /// The keys of the events of the scenery.
    pub(super) fn event_keys(&self) -> [Option<String>; 10] {
        std::array::from_fn(|digit| {
            let has = |action: &&PlayerAction| action.scenery_event().map(usize::from) == Some(digit);
            let action = PlayerAction::ALL.iter().find(has)?;
            self.key_of((*action).into())
        })
    }

    /// Something told of which isn't a message with keys.
    pub(super) fn spoken(text: &str) -> Message {
        plain(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_shown_is_worked_out() {
        let mut scene = Scene::default();
        let panels = Panels::default();
        let on_foot = wanted(&panels, (true, false, false, false), &scene, &[], None);
        assert!(!on_foot.aid && !on_foot.steps && !on_foot.map && on_foot.service);
        scene.drives = true;
        let driving = wanted(&panels, (true, false, false, false), &scene, &[Menu::Map], None);
        assert!(driving.aid && driving.steps && driving.map && !driving.trains && !driving.log);
        let nothing = Panels {
            aid: Amount::Off,
            timetable: Amount::Off,
            ..Panels::default()
        };
        // the orders of the dispatcher are told whatever is shown
        let orders = Wanted {
            service: true,
            ..Wanted::default()
        };
        assert_eq!(
            wanted(&nothing, (false, false, false, false), &scene, &[], None),
            orders
        );
        assert!(
            wanted(
                &nothing,
                (false, false, false, false),
                &scene,
                &[Menu::Quit],
                None
            )
            .log
        );
        // who walks and tells their friends where needs the timetable for it
        scene.drives = false;
        assert!(!wanted(&nothing, (false, false, false, false), &scene, &[], None).service);
        assert!(wanted(&nothing, (false, false, true, false), &scene, &[], None).service);
        assert!(wanted(&nothing, (false, false, false, true), &scene, &[], None).service);
    }
}
