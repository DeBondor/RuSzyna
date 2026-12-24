// SPDX-License-Identifier: MPL-2.0
//! What the player sees and hears of the game: the interface over the picture, the picture itself, and the numbers in the corner.

use std::sync::Arc;

use rsz_core::glam::Vec2;
use rsz_input::{Action, Command, PlayerAction};
use rsz_launcher_core::text::Language;
use rsz_render::capture::Offscreen;
use rsz_render::{Renderer, Target};

use super::{Game, Meter, State};
use crate::camera::View;
use crate::play::Play;
use crate::screens::{Ask, Menu, credits, hud, keys, loading, pause, settings, weather};
use crate::session::screens as session;

impl Game {
    /// Puts the interface together. Returns what the player asked for on it.
    pub(super) fn interface(&mut self, target: &Target<'_>, seconds: f64) -> Option<Ask> {
        let size = Vec2::new(target.size.0 as f32, target.size.1 as f32);
        let held = self.pending.held;
        let mut input = std::mem::take(&mut self.pending);
        self.pending.held = held;
        let shows_pointer = !self.menus.is_empty() || !matches!(self.state, State::Playing(_));
        input.pointer = self.pointer.filter(|_| shows_pointer);
        // the sizes count for a height of 1080; on smaller screens letters shrink less than the picture does, to be read still
        let fit = (size.y / 1080.0).powf(0.7).clamp(0.6, 2.5);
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
            State::Failed(message) if self.ways.visits && self.ways.again.is_some() => {
                session::ended(&mut self.ui, &mut self.windows, message, true)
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
        if let Some(session) = &scene.session
            && matches!(menu, None | Some(Menu::Weather | Menu::Chat))
        {
            let fov = (self.settings.graphics.field_of_view as f32).to_radians();
            let labels = play.labels(size_of(&self.ui), fov);
            let writes = menu == Some(Menu::Chat);
            let talk = self.speech.state();
            session::over(&mut self.ui, &mut self.windows, session, &labels, talk, writes);
        }
        if matches!(menu, None | Some(Menu::Weather | Menu::Chat)) {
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
                // the way up from the seat of a driver is among the keys below
                .filter(|_| view.walks() && !scene.drives);
            let hud = hud::Hud {
                view,
                pointer: self.input.is_cursor_shown(),
                usable: usable.and_then(|usable| Some((usable, key(PlayerAction::Use.into())?))),
                looked: play.looked().filter(|_| menu.is_none()),
                hints: if self.settings.interface.hints && menu.is_none() {
                    hints(view, scene.drives, &key)
                } else {
                    Vec::new()
                },
                numbers: if self.numbers {
                    numbers(play, &self.renderer, &self.stats, &self.meter)
                } else {
                    Vec::new()
                },
                driving: scene.driving.as_deref().map(|panel| hud::Driving {
                    panel,
                    key: panel
                        .advice
                        .as_ref()
                        .and_then(|advice| key(advice.command?.0.into())),
                    advises: self.settings.interface.hints && menu.is_none(),
                }),
            };
            hud::show(&mut self.ui, &hud, &self.toasts);
        }
        match menu? {
            Menu::Pause => {
                let more = [
                    self.ways
                        .saves
                        .is_some()
                        .then_some(("pause.drives", Ask::Open(Menu::Drives))),
                    scene
                        .session
                        .is_some()
                        .then_some(("pause.session", Ask::Open(Menu::Session))),
                ];
                let more: Vec<_> = more.into_iter().flatten().collect();
                pause::show(&mut self.ui, &self.preview.title, &more)
            }
            Menu::Settings => settings::show(&mut self.ui, &mut self.settings_state, &self.setup.settings),
            Menu::Keys => {
                let config = self.input.config();
                let state = self
                    .keys_state
                    .get_or_insert_with(|| keys::State::new(config.clone()));
                keys::show(&mut self.ui, state)
            }
            Menu::Credits => credits::show(&mut self.ui),
            Menu::Weather => weather::show(
                &mut self.ui,
                &mut self.weather_state,
                &scene.weather,
                self.speed,
                self.live.status(),
            ),
            Menu::Quit => {
                let how = match &scene.session {
                    Some(session) if session.leads => session::Leaving::Lead,
                    Some(_) => session::Leaving::Visit,
                    None => session::Leaving::Drive {
                        saves: self.ways.saves.is_some(),
                    },
                };
                session::quit(&mut self.ui, how)
            }
            Menu::Session => match &scene.session {
                Some(scene) => session::session(&mut self.ui, &mut self.windows, scene),
                None => Some(Ask::Back),
            },
            Menu::Chat => match &scene.session {
                Some(scene) => session::chat(&mut self.ui, &mut self.windows, scene),
                None => Some(Ask::Back),
            },
            Menu::Over => {
                let reason = self
                    .over
                    .clone()
                    .unwrap_or_else(|| crate::text::say("session.left"));
                session::ended(&mut self.ui, &mut self.windows, &reason, false)
            }
            Menu::Microphone => session::microphone(&mut self.ui),
            Menu::Drives => {
                let own = scene.session.as_ref().is_none_or(|session| session.leads);
                session::drives(&mut self.ui, &mut self.windows, own)
            }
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
        for text in sound.take_captions() {
            self.caption(text);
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

fn size_of(ui: &crate::ui::Ui) -> Vec2 {
    let whole = ui.canvas.whole();
    Vec2::new(whole.width(), whole.height())
}

fn hints(view: View, drives: bool, key: &dyn Fn(Action) -> Option<String>) -> Vec<(String, &'static str)> {
    let mut hints = Vec::new();
    let mut add = |key: Option<String>, text: &'static str| hints.extend(key.map(|key| (key, text)));
    add(key(Command::PauseToggle.into()), "hint.menu");
    if drives {
        add(key(PlayerAction::Sit.into()), "use.stand");
        add(key(Command::HornLowActivate.into()), "hint.horn");
    }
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
