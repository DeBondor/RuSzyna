// SPDX-License-Identifier: MPL-2.0
//! What the player sees and hears of the game: the interface over the picture, the picture itself, and the numbers in the corner.

use std::sync::Arc;

use rsz_core::Frame;
use rsz_core::glam::Vec2;
use rsz_input::{Action, PlayerAction};
use rsz_render::capture::Offscreen;
use rsz_render::{Renderer, Target};

use super::{Game, Meter, State};
use crate::apart::What;
use crate::camera::View;
use crate::devices::{screen, tooltip};
use crate::play::Play;
use crate::play::Seen;
use crate::screens::{
    Ask, Menu, conductor, credits, debug, drive, hands, hud, keys, loading, map, pause, realism, settings,
    steps, task, timetable, trains, vehicle, weather,
};
use crate::session::chat;
use crate::session::scene::SessionScene;
use crate::session::screens as session;
use crate::ui::canvas::{Rect, Slot};
use crate::world::running::facts::rules::RulesFacts;
use crate::world::running::facts::service::AtStation;
use crate::world::scene::{Scene, Usable};

impl Game {
    /// Puts the interface together. Returns what the player asked for on it.
    pub(super) fn interface(&mut self, size: Vec2, seconds: f64) -> Option<Ask> {
        let held = self.pending.held;
        let mut input = std::mem::take(&mut self.pending);
        self.pending.held = held;
        let shows_pointer = !self.menus.is_empty() || !matches!(self.state, State::Playing(_));
        input.pointer = self.pointed().filter(|_| shows_pointer);
        let interface = &self.settings.interface;
        self.ui.set_look(
            self.settings.language(self.setup.system_language.as_deref()),
            scale_for(size, interface.scale as f32),
            interface.background as f32,
        );
        self.ui.motion.set_still(self.windows.panels.still);
        self.ui.begin(size, input, seconds);
        let pictures = loading::Pictures {
            photo: self.painter.aspect(Slot::Photo),
            train: self.painter.aspect(Slot::Train).is_some(),
        };
        if self.opens && !loading::opens(&mut self.ui, &self.preview, pictures) {
            // nobody sees them any more
            (self.opens, self.preview.photo, self.preview.train) = (false, None, None);
            self.show_preview();
        }
        let asked = match &self.state {
            State::Loading(loader) | State::Surroundings(loader, _) => {
                loading::show(&mut self.ui, &self.preview, &loader.progress(), pictures)
            }
            State::Failed(message) if self.ways.visits && self.ways.again.is_some() => {
                session::ended(&mut self.ui, &mut self.session_state, message, true)
            }
            State::Failed(message) => {
                let reason = self.ui.say(message).to_owned();
                pause::fault(&mut self.ui, &reason)
            }
            State::Playing(_) => self.over_the_game(),
            State::Over => None,
        };
        self.ui.end();
        if let Some(words) = self.ui.take_copies() {
            self.clipboard.put(&words);
        }
        let sounds = self.ui.take_sounds();
        if let Some(sound) = &mut self.sound {
            sound.of_ui(&sounds);
        }
        asked
    }

    fn over_the_game(&mut self) -> Option<Ask> {
        self.note_devices();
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
        let size = self.ui.canvas.whole().max;
        let is_window = menu.is_some_and(Menu::is_window);
        // in a session the world goes on beside every page, and the train wants to be watched
        let goes_on = scene.session.is_some();
        let is_free = is_window || matches!(menu, None | Some(Menu::Weather | Menu::Chat));
        self.ui.dim = if goes_on || is_free { 0.0 } else { DIM };
        let is_over = menu == Some(Menu::Over);
        let shows = (is_free || goes_on && !is_over) && !self.windows.hidden;
        if is_free
            && shows
            && let Some(session) = &scene.session
        {
            let fov = (self.settings.graphics.field_of_view as f32).to_radians();
            let labels = play.labels(size, fov);
            let writes = menu == Some(Menu::Chat);
            session::over(&mut self.ui, &mut self.session_state, session, &labels, writes);
        }
        let mut free = None;
        if shows {
            let view = play.camera.view();
            let key = |action: Action| self.key_of(action);
            let usable = scene
                .player
                .and_then(|player| player.usable)
                // the way up from the seat of a driver is among the keys below, and who sits elsewhere got there by the same key
                .filter(|usable| view.walks() && !scene.drives && *usable != Usable::StandUp);
            let speaks = self.wants_steps() && (scene.drives || scene.stands);
            let steps = scene.facts.steps.as_ref().map(|steps| steps.as_slice());
            let lesson = scene.lesson.as_deref().map(|lesson| self.with_keys(lesson));
            let now = match (&lesson, scene.driving.as_deref().filter(|_| speaks)) {
                (Some(lesson), _) => steps::Now::Lesson(lesson),
                (None, Some(driving)) => steps::now(driving, steps, wants_wipers(&scene)),
                (None, None) => steps::Now::Nothing,
            };
            let mark = self.mark_of(play, &now, size);
            let aboard = scene.player.is_some_and(|player| player.frame != Frame::World);
            let marked = play.marked().filter(|_| menu.is_none());
            // who drives looks at the line and not for something to do
            let dot = view == View::Eyes && !scene.drives && menu.is_none() && !self.input.is_cursor_shown();
            let service = scene.facts.service.as_deref();
            let has_duty = self.windows.duty > 0.0 && self.windows.duty < hud::DUTY;
            let duty_name = self.duty(service);
            let duty_line = service.map_or_else(String::new, |service| {
                self.ui.say(&timetable::departs(service)).to_owned()
            });
            let hud = hud::Hud {
                dot,
                usable: usable
                    .map(hud::Use::Thing)
                    .or(play.is_beside_vehicle().then_some(hud::Use::Vehicle))
                    .filter(|_| menu.is_none())
                    .and_then(|usable| Some((usable, key(PlayerAction::Use.into())?))),
                // a control of the cab has its words beside the pointer
                // who drives looks at the line, and a name in the middle would lie over it
                looked: play
                    .looked()
                    .filter(|_| menu.is_none() && marked.is_none() && !scene.drives),
                marks: marked.is_some(),
                numbers: if self.numbers {
                    numbers(play, &self.renderer, &self.stats, &self.meter)
                } else {
                    Vec::new()
                },
                panel: hud::Panel {
                    panels: &self.windows.panels,
                    driving: scene.driving.as_deref(),
                    facts: &scene.facts,
                    steps: &self.windows.steps,
                    // one thing after another: the step comes where the name of the duty was
                    shown: ((speaks || lesson.is_some()) && !has_duty).then(|| steps::Shown {
                        // a mouse which points at the controls turns the head only with its right button held
                        turn: (lesson.is_some() && matches!(mark, Some(Seen::Towards(_)))).then_some(
                            if self.input.is_cursor_shown() {
                                "lesson.hold_to_look"
                            } else {
                                "lesson.look"
                            },
                        ),
                        keys: self.keys_for(&now),
                        now,
                    }),
                    aboard,
                    // a train at a platform is where its crew has something to do
                    conducts: (aboard && !scene.drives && !scene.stands && menu.is_none())
                        .then(|| scene.facts.service.as_deref())
                        .flatten()
                        .filter(|service| service.at != AtStation::Coming)
                        .and_then(|_| key(PlayerAction::Conductor.into())),
                    moment: scene.moment,
                    mark,
                    moved: &self.windows.moved,
                    duty: has_duty.then_some((duty_name.as_str(), duty_line.as_str(), self.windows.duty)),
                    now: scene.weather.seconds,
                    // a window or the board of the weather takes the place of the columns
                    covered: menu,
                },
            };
            let left = hud::show(&mut self.ui, &hud);
            free = Some(left);
            if let Some(session) = &scene.session {
                let writes = menu == Some(Menu::Chat);
                let (at, width) = (left.notes, hud::column(&self.ui));
                session::notes(
                    &mut self.ui,
                    &self.session_state,
                    session,
                    self.speech.state(),
                    writes,
                    (at, width),
                );
            }
            if let Some((label, corners)) = marked {
                let whole = self.ui.canvas.whole().max;
                let [low, high] = corners.map(|at| (Vec2::new(at.x, -at.y) + 1.0) * 0.5 * whole);
                let rect = Rect::new(low.x, high.y, high.x - low.x, low.y - high.y);
                tooltip::mark(&mut self.ui, rect);
                if let Some(looked) = play.looked() {
                    let tip = if scene.drives || scene.stands {
                        let cab = scene.cab.clone().unwrap_or_default();
                        let config = self.input.config();
                        let keys = config.keys(self.input.context());
                        let mut tip =
                            tooltip::tip_of(&label, config, keys, &cab.controls, self.input_language());
                        if scene.stands {
                            // the keys walk
                            tip.keys.clear();
                        }
                        tip
                    } else {
                        tooltip::Tip::default()
                    };
                    let shown = self
                        .pointed()
                        .filter(|_| self.input.is_cursor_shown() || self.is_worn());
                    tooltip::show(&mut self.ui, shown.unwrap_or(whole * 0.5), looked, &tip);
                }
            }
        }
        let asked = menu.and_then(|menu| self.menu(menu, free));
        self.ui.end_page();
        if let Some(free) = &free {
            hud::words(&mut self.ui, &self.toasts, free);
        }
        asked
    }

    /// The name of what is driven: from where to where, or the title of the scenery.
    fn duty(&self, service: Option<&crate::world::running::facts::service::ServiceFacts>) -> String {
        service
            .and_then(timetable::way)
            .unwrap_or_else(|| self.preview.title.clone())
    }

    /// What the player leaves when they leave now.
    fn leaving(&self, session: Option<&SessionScene>) -> session::Leaving {
        match session {
            Some(session) if session.leads => session::Leaving::Lead,
            Some(_) => session::Leaving::Visit,
            None => session::Leaving::Drive {
                saves: self.ways.saves.is_some(),
            },
        }
    }

    /// Where what stands in the lower corner begins.
    fn foot_of(&self, free: Option<hud::Free>) -> f32 {
        free.map_or(self.ui.canvas.whole().max.y, |free| free.foot)
    }

    /// The screen on top.
    fn menu(&mut self, menu: Menu, free: Option<hud::Free>) -> Option<Ask> {
        let State::Playing(play) = &self.state else {
            return None;
        };
        let scene = Arc::clone(play.scene());
        let foot = self.foot_of(free);
        match menu {
            Menu::Pause => {
                let more = pause::More {
                    drives: self.ways.saves.is_some(),
                    session: scene.session.is_some(),
                    lesson: scene.lesson.is_some(),
                    left_out: self.renderer.left_out(),
                    task: scene
                        .facts
                        .service
                        .as_ref()
                        .and_then(|service| service.task.as_ref()),
                };
                let service = scene.facts.service.as_deref();
                let name = self.duty(service);
                let parts = timetable::parts(service, scene.weather.seconds, self.ui.language());
                pause::show(&mut self.ui, &name, &parts, more)
            }
            Menu::Task => {
                let service = scene.facts.service.as_deref();
                task::page(&mut self.ui, service, &self.windows.journal)
            }
            Menu::Settings | Menu::Realism | Menu::Keys | Menu::Devices | Menu::Credits => {
                self.settings_part(menu, scene.facts.rules.as_deref())
            }
            Menu::Weather => {
                self.weather_state.agreed = self.settings.general.live_weather;
                weather::show(
                    &mut self.ui,
                    &mut self.weather_state,
                    &scene.weather,
                    self.speed,
                    self.live.status(),
                )
            }
            Menu::Layout => screen::layout(&mut self.ui),
            Menu::Quit | Menu::Drive => {
                let log = scene.facts.log.as_ref();
                let leaving = menu == Menu::Quit;
                let how = self.leaving(scene.session.as_deref());
                // in a session there is more to say than how the drive went
                let alone = scene.session.is_none();
                if leaving && !(alone && log.is_some_and(|log| drive::is_worth_telling(log))) {
                    return session::quit(&mut self.ui, how);
                }
                let title = self.duty(scene.facts.service.as_deref());
                let shown = drive::Shown {
                    title: &title,
                    log,
                    leaving,
                    saves: how == session::Leaving::Drive { saves: true },
                    saved: self.windows.report.as_ref(),
                };
                drive::show(&mut self.ui, &mut self.windows.drive, &shown)
            }
            Menu::Session => match &scene.session {
                Some(scene) => session::session(&mut self.ui, &mut self.session_state, scene),
                None => Some(Ask::Back),
            },
            Menu::Chat => match &scene.session {
                Some(scene) => chat::chat(&mut self.ui, &mut self.session_state.chat, scene),
                None => Some(Ask::Back),
            },
            Menu::Over => {
                let reason = self
                    .over
                    .clone()
                    .unwrap_or_else(|| crate::text::say("session.left"));
                session::ended(&mut self.ui, &mut self.session_state, &reason, false)
            }
            Menu::Microphone => session::microphone(&mut self.ui),
            Menu::Invited => {
                let how = self.leaving(scene.session.as_deref());
                session::invited(&mut self.ui, how)
            }
            Menu::Drives => {
                let own = scene.session.as_ref().is_none_or(|session| session.leads);
                session::drives(&mut self.ui, &mut self.session_state, own)
            }
            Menu::Map => {
                let shown = map::Shown {
                    facts: scene.facts.map.as_ref(),
                    panels: &self.windows.panels,
                    on_foot: play.is_on_foot(),
                    // what a driver goes by stays at the foot of the left column
                    foot: self.foot_of(free),
                };
                map::show(&mut self.ui, &mut self.windows.map, &shown)
            }
            Menu::Trains => {
                let shown = trains::Shown {
                    facts: scene.facts.trains.as_deref(),
                    eyes: play.shot().position,
                    keys: self.event_keys(),
                    foot,
                };
                trains::show(&mut self.ui, &shown)
            }
            Menu::Vehicle => {
                let part = &mut self.windows.vehicle_part;
                vehicle::show(&mut self.ui, scene.facts.vehicle.as_deref(), part, foot)
            }
            Menu::Debug => {
                let state = &mut self.windows.debug;
                let rules = scene.facts.rules.as_ref();
                state.mode = rules.map(|rules| (rules.debug, !rules.locked));
                debug::show(&mut self.ui, state, scene.facts.debug.as_ref(), foot)
            }
            Menu::Phone => self.phone.show_panel(&mut self.ui),
            Menu::Hands => hands::show(&mut self.ui, scene.facts.hands.as_deref(), foot),
            Menu::Conductor => conductor::show(
                &mut self.ui,
                scene.facts.conductor.as_deref(),
                scene.facts.service.as_deref(),
                foot,
            ),
        }
    }

    /// The settings with the part of them which is open.
    fn settings_part(&mut self, menu: Menu, rules: Option<&RulesFacts>) -> Option<Ask> {
        // the panels and the wishes for the picture are pages as any other, kept where the game needs them
        self.pages.insert(0, Box::new(self.wishes.clone()));
        self.pages.insert(0, Box::new(self.windows.panels.clone()));
        let settings = &self.setup.settings;
        let mut sections = settings::all_sections(settings, &self.pages);
        crate::settings::rays::explain(&mut sections, self.renderer.gpu.rays());
        self.pages.drain(..2);
        sections.extend(self.apart.section());
        if let Some(state) = self.keys_state.as_mut().filter(|_| menu == Menu::Keys) {
            state.before(&mut self.ui);
        }
        let state = &mut self.settings_state;
        if let Some(sound) = self.sound.as_ref().filter(|_| menu == Menu::Settings) {
            state.sound_devices = sound.devices();
        }
        let (room, asked) = settings::frame(&mut self.ui, state, &sections, menu);
        let own = match menu {
            Menu::Realism => realism::show(&mut self.ui, room, settings, rules),
            Menu::Keys => {
                let config = self.input.config();
                let keys = self
                    .keys_state
                    .get_or_insert_with(|| keys::State::new(config.clone()));
                keys::show(&mut self.ui, room, keys, state.search())
            }
            Menu::Devices => screen::show(&mut self.ui, room, &mut self.devices_state, self.input.config()),
            Menu::Credits => {
                credits::show(&mut self.ui, room);
                None
            }
            _ => {
                let left_out = self.renderer.left_out();
                settings::show(&mut self.ui, room, state, settings, &sections, left_out)
            }
        };
        own.or(asked)
    }

    pub(super) fn draw(&mut self, target: &Target<'_>, seconds: f64, others: &[(&What, Target<'_>)]) {
        if let Some(with_interface) = self.picture.take() {
            self.photograph(target.size, with_interface, seconds);
        }
        self.draw_into(target, seconds, true, others);
        if !others.is_empty() {
            self.draw_apart(others, seconds);
        }
    }

    fn draw_into(
        &mut self,
        target: &Target<'_>,
        seconds: f64,
        with_interface: bool,
        others: &[(&What, Target<'_>)],
    ) {
        let views = if others.is_empty() {
            Vec::new()
        } else {
            self.world_views(others)
        };
        let gpu = self.renderer.gpu.clone();
        let fov = (self.settings.graphics.field_of_view as f32).to_radians();
        let mut background = Some(wgpu::Color::BLACK);
        // the loading screen hides the world, which is being drawn for another picture then
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state
            && !self.postcard.is_taken()
        {
            self.stats = play.draw_with(&mut self.renderer, target, fov, seconds, &views);
            background = None;
        }
        if with_interface {
            if background.is_some() {
                // the letters are written over what the last interface was drawn from; the world has waited for that already
                self.renderer.settle();
            }
            let commands = self.painter.draw(&gpu, &mut self.ui.canvas, target, background);
            if let Some(commands) = commands {
                self.renderer.hand_in(commands);
            }
            // the interface lies on the picture made before this one as it is, too
            if let Some(made) = self.renderer.made_beside(target.view) {
                let made = Target {
                    view: &made,
                    ..*target
                };
                let commands = self.painter.draw(&gpu, &mut self.ui.canvas, &made, None);
                if let Some(commands) = commands {
                    self.renderer.hand_in(commands);
                }
            }
        }
    }

    /// Draws the last frame once more, with the interface or without it.
    pub fn picture_into(&mut self, target: &Offscreen, with_interface: bool) {
        self.draw_into(&target.target(), 0.0, with_interface, &[]);
    }

    fn photograph(&mut self, size: (u32, u32), with_interface: bool, seconds: f64) {
        let gpu = self.renderer.gpu.clone();
        let offscreen = Offscreen::new(&gpu, size.0, size.1);
        self.draw_into(&offscreen.target(), seconds, with_interface, &[]);
        self.save_picture(&offscreen);
    }

    /// Saves a picture, on a thread of its own.
    pub(super) fn save_picture(&mut self, offscreen: &Offscreen) {
        let Some(dir) = self.setup.pictures.clone() else {
            return;
        };
        let image = match self.renderer.read(offscreen) {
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

    pub(super) fn heard(&mut self, seconds: f64) {
        let silent = !self.focused && !self.is_worn() && !self.settings.sound.in_background;
        let volumes = crate::settings::volumes(&self.settings);
        let Some(mut sound) = self.sound.take() else {
            return;
        };
        sound.set_silent(silent, &volumes);
        match &mut self.state {
            State::Playing(play) => play.sound(&mut sound, seconds),
            _ => sound.idle(),
        }
        self.sound = Some(sound);
    }

    pub(super) fn measure(&mut self, seconds: f64, work: f64) {
        let meter = &mut self.meter;
        meter.seconds += (seconds - meter.seconds) * 0.05;
        meter.work += (work - meter.work) * 0.05;
        let made = f64::from(u8::from(self.renderer.has_made()));
        meter.made += (made - meter.made) * 0.05;
        meter.since += seconds;
        if meter.since > 2.0 {
            (meter.since, meter.worst) = (0.0, 0.0);
        }
        meter.worst = meter.worst.max(seconds);
    }
}

/// The picture behind the menu is darker by this share of its light, all of it alike: to the eye it is a quarter.
const DIM: f32 = 0.47;
/// The picture the sizes of the design count for, pixels.
const DESIGNED: Vec2 = Vec2::new(1280.0, 800.0);
/// The least room the interface is made for, pixels at a scale of 1.
const LEAST: Vec2 = Vec2::new(960.0, 540.0);

/// The scale of the interface for a picture and the choice of the player. On smaller screens letters shrink less than the picture does,
/// to be read still, and on larger ones they grow less. It never gets so large that the panels have no room beside each other.
pub fn scale_for(size: Vec2, chosen: f32) -> f32 {
    let fit = (size / DESIGNED).min_element().powf(0.7).clamp(0.75, 2.5);
    let most = (size / LEAST).min_element().max(0.5);
    (chosen * fit).min(most)
}

/// Something falls on the glass of the driver, and the wipers he could switch on stand.
pub(super) fn wants_wipers(scene: &Scene) -> bool {
    let riding = match scene.player.map(|player| player.frame) {
        Some(Frame::Vehicle(id)) => scene.vehicle(id),
        _ => None,
    };
    let falls = scene.weather.rain > 0.0 || scene.weather.snow > 0.0;
    scene.drives
        && falls
        && riding.is_some_and(|vehicle| vehicle.works.wipers_stand && !vehicle.works.in_tunnel)
}

/// The lines in the corner.
fn numbers(play: &Play, renderer: &Renderer, stats: &rsz_render::Stats, meter: &Meter) -> Vec<String> {
    let holdings = renderer.resources.holdings();
    let mb = |bytes: u64| bytes / (1 << 20);
    let counts = stats.counts;
    let rate = 1.0 / meter.seconds.max(1e-4);
    let rates = if renderer.has_pairs() {
        format!("{rate:.0} fps drawn  {:.0} fps shown", rate * (1.0 + meter.made))
    } else {
        format!("{rate:.0} fps")
    };
    let mut lines = vec![
        format!(
            "{rates}  {:.1} ms (max {:.1})  cpu {:.1} ms",
            meter.seconds * 1000.0,
            meter.worst * 1000.0,
            meter.work * 1000.0
        ),
        format!(
            "world {:.2} ms  stage {:.2} ms  drawing {:.2} ms",
            play.step_cost() * 1000.0,
            play.costs().0 * 1000.0,
            play.costs().1 * 1000.0
        ),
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
