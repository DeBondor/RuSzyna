// SPDX-License-Identifier: MPL-2.0
//! What the player sees and hears of the game: the interface over the picture, the picture itself, and the numbers in the corner.

use std::sync::Arc;

use rsz_core::Frame;
use rsz_core::glam::Vec2;
use rsz_input::{Action, Command, PlayerAction};
use rsz_render::capture::Offscreen;
use rsz_render::{Renderer, Target};

use super::{Game, Meter, State};
use crate::camera::View;
use crate::devices::{screen, tooltip};
use crate::play::Play;
use crate::screens::{
    Ask, Menu, conductor, credits, drive, hands, hud, keys, loading, map, pause, realism, settings, steps,
    trains, vehicle, weather,
};
use crate::session::screens as session;
use crate::ui::canvas::Rect;
use crate::world::scene::{Scene, Usable};

impl Game {
    /// Puts the interface together. Returns what the player asked for on it.
    pub(super) fn interface(&mut self, target: &Target<'_>, seconds: f64) -> Option<Ask> {
        let size = Vec2::new(target.size.0 as f32, target.size.1 as f32);
        let held = self.pending.held;
        let mut input = std::mem::take(&mut self.pending);
        self.pending.held = held;
        let shows_pointer = !self.menus.is_empty() || !matches!(self.state, State::Playing(_));
        input.pointer = self.pointer.filter(|_| shows_pointer);
        let interface = &self.settings.interface;
        self.ui.set_look(
            self.settings.language(self.setup.system_language.as_deref()),
            scale_for(size, interface.scale as f32),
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
        let is_free = is_window || matches!(menu, None | Some(Menu::Weather | Menu::Chat));
        if is_free && let Some(session) = &scene.session {
            let fov = (self.settings.graphics.field_of_view as f32).to_radians();
            let labels = play.labels(size, fov);
            let writes = menu == Some(Menu::Chat);
            let talk = self.speech.state();
            session::over(
                &mut self.ui,
                &mut self.session_state,
                session,
                &labels,
                talk,
                writes,
            );
        }
        let mut free = None;
        if is_free {
            let view = play.camera.view();
            let key = |action: Action| self.key_of(action);
            let usable = scene
                .player
                .and_then(|player| player.usable)
                // the way up from the seat of a driver is among the keys below, and who sits elsewhere got there by the same key
                .filter(|usable| view.walks() && !scene.drives && *usable != Usable::StandUp);
            let speaks = self.settings.interface.hints && (scene.drives || scene.stands);
            let steps = scene.facts.steps.as_ref().map(|steps| steps.as_slice());
            let now = match scene.driving.as_deref().filter(|_| speaks) {
                Some(driving) => steps::now(driving, steps),
                None => steps::Now::Nothing,
            };
            let marked = play.marked().filter(|_| menu.is_none());
            let hud = hud::Hud {
                view,
                pointer: self.input.is_cursor_shown(),
                usable: usable
                    .map(hud::Use::Thing)
                    .or(play.is_beside_vehicle().then_some(hud::Use::Vehicle))
                    .filter(|_| menu.is_none())
                    .and_then(|usable| Some((usable, key(PlayerAction::Use.into())?))),
                // a control of the cab has its words beside the pointer
                looked: play.looked().filter(|_| menu.is_none() && marked.is_none()),
                marks: marked.is_some(),
                hints: if self.settings.interface.hints && menu.is_none() {
                    let place = Place {
                        drives: scene.drives,
                        aboard: scene.player.is_some_and(|player| player.frame != Frame::World),
                        wet: wants_wipers(&scene) && play.stage.effects().has_wipers(),
                    };
                    hints(view, place, &key)
                } else {
                    Vec::new()
                },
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
                    shown: speaks.then(|| steps::Shown {
                        keys: self.keys_for(&now),
                        now,
                    }),
                    mark: self.mark_of(play, &now, size),
                    journal: &self.windows.journal,
                    now: scene.weather.seconds,
                    // a window or the board of the weather takes the place of the columns
                    covered: menu,
                },
            };
            free = Some(hud::show(&mut self.ui, &hud));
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
                    let shown = self.pointer.filter(|_| self.input.is_cursor_shown());
                    tooltip::show(&mut self.ui, shown.unwrap_or(whole * 0.5), looked, &tip);
                }
            }
        }
        let asked = menu.and_then(|menu| self.menu(menu, free));
        if let Some(free) = &free {
            hud::words(&mut self.ui, &self.toasts, free);
        }
        asked
    }

    /// The screen on top.
    fn menu(&mut self, menu: Menu, free: Option<hud::Free>) -> Option<Ask> {
        let State::Playing(play) = &self.state else {
            return None;
        };
        let scene = Arc::clone(play.scene());
        match menu {
            Menu::Pause => {
                let report = self.windows.report.as_ref();
                let more = pause::More {
                    drives: self.ways.saves.is_some(),
                    session: scene.session.is_some(),
                    left_out: self.renderer.left_out(),
                };
                pause::show(&mut self.ui, &self.preview.title, report, more)
            }
            Menu::Settings => {
                // the panels and the wishes for the picture are pages as any other, kept where the game needs them
                self.pages.insert(0, Box::new(self.wishes.clone()));
                self.pages.insert(0, Box::new(self.windows.panels.clone()));
                let state = &mut self.settings_state;
                let asked = settings::show(
                    &mut self.ui,
                    state,
                    &self.setup.settings,
                    &self.pages,
                    self.renderer.left_out(),
                );
                self.pages.drain(..2);
                asked
            }
            Menu::Keys => {
                let config = self.input.config();
                let state = self
                    .keys_state
                    .get_or_insert_with(|| keys::State::new(config.clone()));
                keys::show(&mut self.ui, state)
            }
            Menu::Credits => credits::show(&mut self.ui),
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
            Menu::Devices => screen::show(&mut self.ui, &mut self.devices_state, self.input.config()),
            Menu::Layout => screen::layout(&mut self.ui),
            Menu::Quit | Menu::Drive => {
                let log = scene.facts.log.as_ref();
                let leaving = menu == Menu::Quit;
                let how = match &scene.session {
                    Some(session) if session.leads => session::Leaving::Lead,
                    Some(_) => session::Leaving::Visit,
                    None => session::Leaving::Drive {
                        saves: self.ways.saves.is_some(),
                    },
                };
                // in a session there is more to say than how the drive went
                let alone = scene.session.is_none();
                if leaving && !(alone && log.is_some_and(|log| drive::is_worth_telling(log))) {
                    return session::quit(&mut self.ui, how);
                }
                let shown = drive::Shown {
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
                Some(scene) => session::chat(&mut self.ui, &mut self.session_state, scene),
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
            Menu::Drives => {
                let own = scene.session.as_ref().is_none_or(|session| session.leads);
                session::drives(&mut self.ui, &mut self.session_state, own)
            }
            Menu::Realism => {
                let rules = scene.facts.rules.as_deref();
                realism::show(&mut self.ui, &self.setup.settings, rules)
            }
            Menu::Map => {
                let margin = self.ui.px(18.0);
                let whole = self.ui.canvas.whole();
                let right = free.and_then(|free| free.aside).unwrap_or(whole.max.x - margin);
                let shown = map::Shown {
                    facts: scene.facts.map.as_ref(),
                    panels: &self.windows.panels,
                    on_foot: play.is_on_foot(),
                    room: Rect {
                        min: whole.min + margin,
                        max: Vec2::new(right, whole.max.y - margin),
                    },
                };
                map::show(&mut self.ui, &mut self.windows.map, &shown)
            }
            Menu::Trains => {
                let shown = trains::Shown {
                    facts: scene.facts.trains.as_deref(),
                    eyes: play.shot().position,
                    keys: self.event_keys(),
                };
                trains::show(&mut self.ui, &shown)
            }
            Menu::Vehicle => vehicle::show(&mut self.ui, scene.facts.vehicle.as_deref()),
            Menu::Hands => hands::show(&mut self.ui, scene.facts.hands.as_deref()),
            Menu::Conductor => conductor::show(
                &mut self.ui,
                scene.facts.conductor.as_deref(),
                scene.facts.service.as_deref(),
            ),
        }
    }

    pub(super) fn draw(&mut self, target: &Target<'_>, seconds: f64) {
        if let Some(with_interface) = self.picture.take() {
            self.photograph(target.size, with_interface, seconds);
        }
        self.draw_into(target, seconds, true);
    }

    fn draw_into(&mut self, target: &Target<'_>, seconds: f64, with_interface: bool) {
        let gpu = self.renderer.gpu.clone();
        let fov = (self.settings.graphics.field_of_view as f32).to_radians();
        let mut background = Some(wgpu::Color::BLACK);
        // the loading screen hides the world, which is being drawn for another picture then
        if let State::Playing(play) | State::Surroundings(_, play) = &mut self.state
            && !self.postcard.is_taken()
        {
            self.stats = play.draw(&mut self.renderer, target, fov, None, seconds);
            background = None;
        }
        if with_interface {
            self.painter.draw(&gpu, &mut self.ui.canvas, target, background);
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

    pub(super) fn heard(&mut self, seconds: f64) {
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
        self.sound = Some(sound);
    }

    pub(super) fn measure(&mut self, seconds: f64, work: f64) {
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

/// The least room the panels are made for, pixels at a scale of 1.
const LEAST: Vec2 = Vec2::new(960.0, 540.0);

/// The scale of the interface for a picture and the choice of the player. The sizes count for a height of 1080; on smaller screens
/// letters shrink less than the picture does, to be read still. It never gets so large that the panels have no room beside each other.
pub fn scale_for(size: Vec2, chosen: f32) -> f32 {
    let fit = (size.y / 1080.0).powf(0.7).clamp(0.6, 2.5);
    let most = (size / LEAST).min_element().max(0.5);
    (chosen * fit).min(most)
}

/// Something falls on the glass of the driver, and the wipers he could switch on stand.
fn wants_wipers(scene: &Scene) -> bool {
    let riding = match scene.player.map(|player| player.frame) {
        Some(Frame::Vehicle(id)) => scene.vehicle(id),
        _ => None,
    };
    let falls = scene.weather.rain > 0.0 || scene.weather.snow > 0.0;
    scene.drives
        && falls
        && riding.is_some_and(|vehicle| vehicle.works.wipers_stand && !vehicle.works.in_tunnel)
}

/// Where the player is, for the keys which matter there.
#[derive(Clone, Copy)]
struct Place {
    /// At the controls.
    drives: bool,
    /// In a vehicle.
    aboard: bool,
    /// Behind a wet glass, with the wipers off.
    wet: bool,
}

fn hints(
    view: View,
    Place { drives, aboard, wet }: Place,
    key: &dyn Fn(Action) -> Option<String>,
) -> Vec<(String, &'static str)> {
    let mut hints = Vec::new();
    let mut add = |key: Option<String>, text: &'static str| hints.extend(key.map(|key| (key, text)));
    add(key(Command::PauseToggle.into()), "hint.menu");
    add(key(PlayerAction::Map.into()), "map.title");
    if wet {
        add(key(Command::WiperSwitchIncrease.into()), "hint.wipers");
    }
    if drives {
        add(key(PlayerAction::Sit.into()), "use.stand");
        add(key(Command::HornLowActivate.into()), "hint.horn");
    } else if aboard {
        add(key(PlayerAction::Conductor.into()), "conductor.title");
    }
    add(key(PlayerAction::ChangeView.into()), "hint.view");
    add(Some("F6".into()), "hint.free");
    match view {
        View::Eyes | View::Behind => add(key(Command::FlashlightToggle.into()), "hint.torch"),
        // at the controls the camera is quicker with Shift, whatever makes one run on foot
        View::Free => add(
            key(PlayerAction::Run.into()).or(drives.then(|| "Shift".into())),
            "hint.fast",
        ),
        View::Front | View::Rear | View::Bogie => {}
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
