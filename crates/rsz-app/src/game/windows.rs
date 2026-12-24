// SPDX-License-Identifier: MPL-2.0
//! The panels and the windows of a drive: their keys, what they ask of the world, and what becomes of the drive at its end.

use rsz_core::glam::Vec2;
use rsz_input::{Command, InputEvent, Key, Phase, PlayerAction};
use rsz_launcher_core::profile::{Drive, Drives, Mode, ReportForm, Vehicle, drive_report};
use rsz_launcher_core::recordings;
use rsz_launcher_core::text::Message;
use rsz_sim::record::Ended;

use super::{Game, State};
use crate::play::Play;
use crate::screens::pages::Page;
use crate::screens::panels::{Amount, Panels};
use crate::screens::task::Entry;
use crate::screens::{Ask, Menu, drive, map, steps};
use crate::text::plain;
use crate::world::running::facts::Wanted;
use crate::world::{Act, Scene};

/// What the panels and the windows remember.
#[derive(Default)]
pub(super) struct Windows {
    pub panels: Panels,
    pub map: map::State,
    pub steps: steps::State,
    pub journal: crate::screens::task::Journal,
    pub drive: drive::State,
    /// What became of the last report.
    pub report: Option<Message>,
    /// The cursor was hidden before the first window opened.
    pub hides_cursor: bool,
    wanted: Wanted,
    /// When the drive began, seconds since 1970.
    pub began: u64,
}

impl Windows {
    /// As the player left them.
    pub fn new(dir: Option<&rsz_vfs::UserDir>) -> Self {
        Self {
            panels: Panels::load(dir),
            ..Self::default()
        }
    }
}

/// What has to be known of the world for what is shown.
fn wanted(panels: &Panels, hints: bool, scene: &Scene, menus: &[Menu]) -> Wanted {
    let drives = scene.drives;
    Wanted {
        aid: drives && panels.aid != Amount::Off,
        steps: drives && hints,
        service: panels.timetable != Amount::Off || panels.task,
        map: menus.contains(&Menu::Map),
        trains: menus.contains(&Menu::Trains),
        hands: menus.contains(&Menu::Hands),
        log: menus.contains(&Menu::Drive) || menus.contains(&Menu::Quit),
    }
}

impl Game {
    /// Gives the settings a page of another part of the game. Its entries are changed, searched and kept by that part.
    pub fn add_page(&mut self, page: Box<dyn Page>) {
        self.pages.push(page);
    }

    /// The keys of the panels and the windows. True when it was one. They have none with Shift or Ctrl, as in the original.
    pub(super) fn window_key(&mut self, key: Key, pressed: bool) -> bool {
        if !matches!(self.state, State::Playing(_)) || self.modifiers.shift || self.modifiers.ctrl {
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
            Key::F3 => panels.task = !panels.task,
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

    /// Opens a window, or closes it. Another window in its place is closed.
    pub(super) fn toggle_window(&mut self, menu: Menu) {
        match self.menus.last() {
            Some(top) if *top == menu => self.close_menu(),
            Some(top) if top.is_window() => {
                self.close_menu();
                self.open(menu);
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
        let hints = self.settings.interface.hints;
        let wanted = wanted(&self.windows.panels, hints, &scene, &self.menus);
        if wanted != self.windows.wanted {
            self.windows.wanted = wanted;
            play.act(Act::Watch(wanted));
        }
        match scene.driving.as_deref().filter(|_| hints) {
            Some(driving) => {
                let steps = scene.facts.steps.as_ref().map(|steps| steps.as_slice());
                let now = steps::now(driving, steps);
                let passed = if scene.pace.paused { 0.0 } else { seconds };
                self.windows.steps.follow(&now, passed);
            }
            None => self.windows.steps.forget(),
        }
        if self.menus.last() == Some(&Menu::Hands) && !play.is_on_ground() {
            self.close_menu();
        }
    }

    /// Notes something which was told, for the panel of the task.
    pub(super) fn note(&mut self, play: &Play, text: Message, spoken: bool) {
        let at = play.scene().weather.seconds;
        self.windows.journal.add(Entry { at, text, spoken });
    }

    /// What the player asked for in a window.
    pub(super) fn answer_window(&mut self, ask: Ask) {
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
            Ask::Realism(set) => self.set(|settings| {
                rsz_launcher_core::settings::set_realism(settings, set);
                Ok(())
            }),
            Ask::Report => {
                self.windows.report = self.save_report().map(drive::saved);
            }
            _ => {}
        }
    }

    /// Another value for a setting, wherever it is kept.
    pub fn set_entry(&mut self, id: &str, value: &serde_json::Value) {
        if self.windows.panels.set(id, value) {
            self.save_panels();
        } else if !self.pages.iter_mut().any(|page| page.set(id, value)) {
            self.set(|settings| settings.set(id, value));
        }
    }

    /// Everything the settings screen shows as it was at first.
    pub(super) fn reset_entries(&mut self) {
        self.windows.panels.reset();
        self.save_panels();
        self.pages.iter_mut().for_each(|page| page.reset());
        self.set(|settings| settings.reset(None));
    }

    /// Writes the report of the drive as a page. Gives the name of its file, or why there is none.
    fn save_report(&mut self) -> Option<Result<String, String>> {
        let State::Playing(play) = &self.state else {
            return None;
        };
        let log = play.scene().facts.log.clone()?;
        let Some(dir) = &self.setup.reports else {
            let reason = crate::text::say("log.no_folder");
            return Some(Err(reason.text(self.language()).to_owned()));
        };
        let day = crate::world::running::local_time();
        let page = drive_report(&log, ReportForm::Page, self.language(), Some(day), true);
        let name = format!(
            "RuSzyna {:04}-{:02}-{:02} {:02}-{:02}-{:02}.html",
            day.year, day.month, day.day, day.hour, day.minute, day.second
        );
        let written = dir
            .write(&name, page.as_bytes())
            .and_then(|()| dir.disk_path(&name))
            .map(|path| path.display().to_string());
        Some(written.map_err(|error| error.to_string()))
    }

    /// The drive is over: it goes into the driving log of the player, and old recordings go.
    pub(super) fn end_drive(&mut self) {
        let State::Playing(play) = &mut self.state else {
            return;
        };
        let vehicle = play.scene().clone();
        let Some(ended) = play.end_drive() else { return };
        let vehicle = vehicle_of(&vehicle, &ended);
        self.store_drive(*ended, vehicle);
    }

    fn store_drive(&self, ended: Ended, vehicle: Option<Vehicle>) {
        if let Some(rsz_record::blackbox::State::Failed(error)) = &ended.state {
            tracing::warn!("the recording is damaged: {error}");
        }
        let recording = ended.path.as_deref().and_then(|path| path.file_name());
        let recording = recording.map(|name| name.to_string_lossy().into_owned());
        if let Some(profile) = self.setup.profile.clone()
            && drive::is_worth_telling(&ended.log)
        {
            let drive = Drive {
                mode: Mode::Alone,
                recording,
                ..Drive::of_log(&ended.log, self.windows.began, vehicle)
            };
            match Drives::open(profile).add_watched(&drive, &ended.log) {
                Ok(id) => tracing::info!("the drive is in the log as {id}"),
                Err(failure) => tracing::warn!("the drive can't be stored: {failure}"),
            }
        }
        if let Some(dir) = &self.setup.recordings
            && let Err(failure) = recordings::prune(dir, recordings::keep(&self.settings))
        {
            tracing::warn!("old recordings can't be removed: {failure}");
        }
    }

    /// The control which does the next step in the picture, pixels.
    pub(super) fn mark_of(&self, play: &Play, now: &steps::Now<'_>, size: Vec2) -> Option<Vec2> {
        let mark = now.mark()?;
        Some(play.in_picture(&mark, size.x / size.y.max(1.0))? * size)
    }

    /// The key of an action, as it is written on the keyboard.
    pub(super) fn key_of(&self, action: rsz_input::Action) -> Option<String> {
        let language = match self.language() {
            rsz_launcher_core::text::Language::Polish => rsz_input::Language::Polish,
            rsz_launcher_core::text::Language::English => rsz_input::Language::English,
        };
        let map = self.input.config().keys(self.input.context());
        map.chords(action).first().map(|chord| chord.label(language))
    }

    /// The keys for what is to be done.
    pub(super) fn keys_for(&self, now: &steps::Now<'_>) -> Vec<Option<String>> {
        let first = |commands: &[Command]| commands.iter().find_map(|command| self.key_of((*command).into()));
        match now {
            steps::Now::Advice(advice) => {
                vec![
                    advice
                        .command
                        .and_then(|(command, _)| self.key_of(command.into())),
                ]
            }
            steps::Now::Steps(steps) => steps.iter().map(|step| first(step.commands)).collect(),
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

/// The vehicle driven the longest way, as the launcher knows vehicles.
fn vehicle_of(scene: &Scene, ended: &Ended) -> Option<Vehicle> {
    let name = &ended.log.vehicle;
    let driven = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.eq_ignore_ascii_case(name))?;
    let kind = &driven.kind;
    let folder = kind.folder.trim_start_matches("dynamic/").trim_end_matches('/');
    Some(Vehicle {
        folder: folder.to_owned(),
        model: kind.type_name.clone(),
        skin: kind.skin.clone(),
        // the class the library of the launcher has for the skin isn't known here; without one it takes the type as well
        series: kind.type_name.to_uppercase(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_shown_is_worked_out() {
        let mut scene = Scene::default();
        let panels = Panels::default();
        let on_foot = wanted(&panels, true, &scene, &[]);
        assert!(!on_foot.aid && !on_foot.steps && !on_foot.map && on_foot.service);
        scene.drives = true;
        let driving = wanted(&panels, true, &scene, &[Menu::Map]);
        assert!(driving.aid && driving.steps && driving.map && !driving.trains && !driving.log);
        let mut nothing = Panels {
            aid: Amount::Off,
            timetable: Amount::Off,
            ..Panels::default()
        };
        nothing.task = false;
        assert_eq!(wanted(&nothing, false, &scene, &[]), Wanted::default());
        assert!(wanted(&nothing, false, &scene, &[Menu::Quit]).log);
    }
}
