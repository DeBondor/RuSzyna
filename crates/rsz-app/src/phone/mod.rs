// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/phonepanel.cpp, application/screensnapshot.cpp
//! Phone / tablet remote timetable and cab screens over the local network.
//!
//! Off by default: while off there is no background thread, no open port, and only a single boolean check per frame. When enabled, a
//! dedicated HTTP/SSE server runs on the configured port (default 7424), serves the self-contained HTML page with per-run token and
//! XSalsa20-Poly1305 encryption, captures watched cab screen images at most 5 times per second (encoding JPEG off the game thread), and
//! routes phone taps either to cab controls overlaid on the screen or to the screen script.

pub mod crypto;
pub mod page;
pub mod panel;
pub mod server;
pub mod taps;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use rsz_core::glam::{Mat4, Vec2, Vec3};
use rsz_input::{InputConfig, InputEvent, Phase};
use rsz_launcher_core::text::Language;
use rsz_scenery::timetable::Timetable;

use crate::camera::View;
use crate::play::Play;
use crate::screens::Ask;
use crate::ui::Ui;
use crate::world::Act;
use server::{LanAddress, MOST_SCREENS, PhoneSecrets, PhoneServer, PhoneTimes};

/// Ports tried upwards from the configured port if one is already taken.
const PORT_ATTEMPTS: usize = 10;
/// Timetable & state broadcast check interval while a device is watching.
const PUBLISH_TIME: Duration = Duration::from_millis(500);
/// Timetable broadcast interval while idle (for external readers of `/api/timetable.json`).
const IDLE_TIME: Duration = Duration::from_secs(5);
/// Minimum interval between screen captures (at most 5 images per second, matching C++).
const SCREEN_TIME: Duration = Duration::from_millis(200);
/// LAN interface list refresh interval while the panel is open.
const LIST_TIME: Duration = Duration::from_secs(5);
/// Delay before showing firewall/network troubleshooting hints when 0 devices are connected.
const HINT_TIME: Duration = Duration::from_secs(20);

/// One monitor of a cab screen exposed to the phone (a single texture may be split into several monitors, e.g. Vectron).
#[derive(Clone, Debug)]
struct Monitor {
    /// Index into `Displays`'s current cab screens list.
    screen_index: usize,
    /// UV sub-rectangle of the texture for this monitor.
    part: taps::Part,
    /// Submodel triangles sharing this screen's material (in each submodel's local space), for 3D tap hit-testing.
    surfaces: Arc<[ScreenSurface]>,
}

/// Triangles on one submodel that display a cab screen's material.
#[derive(Clone, Debug)]
pub(crate) struct ScreenSurface {
    /// Submodel index in the cab model.
    pub submodel: u32,
    /// Lower-case submodel name (for checking whether the screen itself is a clickable cab control).
    pub name: String,
    /// Local-space triangles with UVs (`v` from bottom up).
    pub triangles: Vec<[(Vec3, Vec2); 3]>,
}

/// Metadata for one cab screen handed from [`crate::displays::Displays`] to [`Phone`].
#[derive(Clone, Debug)]
pub(crate) struct ScreenMeta {
    /// Index in the cab's screen list.
    pub index: usize,
    /// Target submodel name (used as the screen's display name).
    pub name: String,
    /// All submodels sharing this screen's material.
    pub surfaces: Vec<ScreenSurface>,
}

/// Coordinates the optional phone/tablet server, its UI panel, and its data/tap bridge with [`Play`].
pub struct Phone {
    enabled: bool,
    asked_port: u16,
    local_only: bool,
    server: Option<PhoneServer>,
    failure: String,
    secrets: PhoneSecrets,
    addresses: Vec<LanAddress>,
    /// The thread which looks for the addresses answers here: the system may take seconds.
    looking: Option<Receiver<Vec<LanAddress>>>,
    /// It has answered at least once.
    has_looked: bool,
    language: Language,
    panel: panel::State,
    monitors: Vec<Monitor>,
    screen_names: Vec<String>,
    generation: u64,
    watched: u64,
    sent: [u64; MOST_SCREENS],
    /// The drawing of the timetable written out, with the timetable it is of.
    card: Option<(Arc<Timetable>, String)>,
    started: Option<Instant>,
    published: Option<Instant>,
    timetabled: Option<Instant>,
    listed: Option<Instant>,
    drawn: Option<Instant>,
}

impl Default for Phone {
    fn default() -> Self {
        Self {
            enabled: false,
            asked_port: server::DEFAULT_PORT,
            local_only: false,
            server: None,
            failure: String::new(),
            secrets: PhoneSecrets::default(),
            addresses: Vec::new(),
            looking: None,
            has_looked: false,
            language: Language::Polish,
            panel: panel::State::default(),
            monitors: Vec::new(),
            screen_names: Vec::new(),
            generation: 0,
            watched: 0,
            sent: [0; MOST_SCREENS],
            card: None,
            started: None,
            published: None,
            timetabled: None,
            listed: None,
            drawn: None,
        }
    }
}

impl Phone {
    /// Applies settings (`general.phone_view` and `general.phone_port`). Turning it off stops the server immediately and frees the port.
    pub fn configure(&mut self, enabled: bool, asked_port: u32) {
        let port = PhoneServer::port_of(i32::try_from(asked_port).unwrap_or(0));
        let port_changed = port != self.asked_port;
        self.asked_port = port;
        if !enabled {
            self.enabled = false;
            self.stop();
            return;
        }
        if !self.enabled {
            self.enabled = true;
            self.failure.clear();
        } else if port_changed {
            // Started on the newly chosen port by the next update, also after the one before couldn't be had.
            self.stop();
            self.failure.clear();
        }
    }

    /// Starts the server bound strictly to `127.0.0.1` on `port` (0 picks a free port). Used by tests so no firewall prompt opens.
    pub fn start_local(&mut self, port: u16, language: Language) -> Result<u16, String> {
        self.stop();
        self.enabled = true;
        self.local_only = true;
        self.asked_port = port;
        self.language = language;
        self.failure.clear();
        self.start_server(1)?;
        Ok(self.server.as_ref().map_or(0, PhoneServer::port))
    }

    /// Stops the server if running, joining its thread and closing its listening port immediately.
    pub fn stop(&mut self) {
        self.server = None;
        // the next run has others
        self.secrets = PhoneSecrets::default();
        self.panel.forget_code();
        self.looking = None;
        self.has_looked = false;
        self.card = None;
        self.started = None;
        self.published = None;
        self.timetabled = None;
        self.listed = None;
        self.drawn = None;
        self.watched = 0;
        self.sent = [0; MOST_SCREENS];
        self.generation = 0;
        self.monitors.clear();
        self.screen_names.clear();
    }

    /// Whether it is switched on. While it isn't, nothing else has to be done each frame.
    pub fn is_on(&self) -> bool {
        self.enabled
    }

    /// Whether the phone server is currently listening.
    pub fn is_running(&self) -> bool {
        self.server.is_some()
    }

    /// The bound TCP port when listening.
    pub fn port(&self) -> Option<u16> {
        self.server.as_ref().map(PhoneServer::port)
    }

    /// Current session secrets (token and 32-byte key).
    pub fn secrets(&self) -> &PhoneSecrets {
        &self.secrets
    }

    /// Current list of monitor names exposed to phones.
    pub fn screen_names(&self) -> &[String] {
        &self.screen_names
    }

    /// Advances the phone bridge for one frame. When disabled, returns immediately with zero work. A tap does what `config` gives the
    /// mouse on the same control.
    pub fn update(&mut self, play: &mut Play, config: &InputConfig, language: Language, panel_open: bool) {
        if !self.enabled {
            if self.server.is_some() {
                self.stop();
            }
            return;
        }
        if self.server.is_some() && self.language != language {
            self.language = language;
            if let Some(server) = &self.server {
                server.publish_full_note(page::full_note_json(language));
            }
            self.published = None;
            self.timetabled = None;
        }
        if self.server.is_none() && self.failure.is_empty() {
            self.language = language;
            if let Err(reason) = self.start_server(PORT_ATTEMPTS) {
                self.failure = reason;
                tracing::error!("phone view: can't start: {}", self.failure);
                return;
            }
        }
        if self.server.is_none() {
            return;
        }

        let now = Instant::now();
        if panel_open && !self.local_only {
            self.look_for_addresses(now);
        }

        // Handle phone taps before inspecting/changing the screens list.
        self.take_touches(play, config);

        if self
            .published
            .is_none_or(|t| now.duration_since(t) >= PUBLISH_TIME)
        {
            self.publish_timetable_and_state(play, now);
        }

        let devices = self.server.as_ref().map_or(0, PhoneServer::devices);
        if (panel_open || devices > 0) && self.drawn.is_none_or(|t| now.duration_since(t) >= SCREEN_TIME) {
            self.publish_screens(play, now);
        }

        if let Some(server) = &self.server {
            for reason in server.take_failures() {
                tracing::warn!("phone view: {reason}");
            }
        }
    }

    /// Draws the "Phone / tablet" page.
    pub fn show_panel(&mut self, ui: &mut Ui) -> Option<Ask> {
        let now = Instant::now();
        let devices = self.server.as_ref().map_or(0, PhoneServer::devices);
        let show_hint = self
            .started
            .is_some_and(|started| now.duration_since(started) >= HINT_TIME);
        let status = panel::Status {
            enabled: self.enabled,
            port: self.port(),
            failure: &self.failure,
            secrets: &self.secrets,
            addresses: &self.addresses,
            has_looked: self.has_looked,
            screens: &self.screen_names,
            devices,
            show_hint,
        };
        let outcome = panel::show(ui, &mut self.panel, &status);
        if outcome.retry {
            self.failure.clear();
        }
        outcome.ask
    }

    fn start_server(&mut self, attempts: usize) -> Result<(), String> {
        let token_bytes = crypto::random(8).map_err(|e| format!("random token: {e}"))?;
        let key = crypto::random(crypto::KEY_BYTES).map_err(|e| format!("random key: {e}"))?;
        let secrets = PhoneSecrets {
            token: crypto::hex(&token_bytes),
            key,
        };
        let html = page::phone_page(page::scan_again_text(self.language));
        let server = PhoneServer::start(
            self.asked_port,
            attempts,
            html,
            self.local_only,
            secrets.clone(),
            PhoneTimes::default(),
        )?;
        server.publish_full_note(page::full_note_json(self.language));
        for reason in server.rejected() {
            tracing::info!("phone view: can't listen on {reason}");
        }
        tracing::info!("phone view: listening on port {}", server.port());
        let now = Instant::now();
        self.secrets = secrets;
        self.server = Some(server);
        self.started = Some(now);
        Ok(())
    }

    /// Keeps the list of addresses fresh. A thread asks for it, as the system asks the router for its own address meanwhile, which
    /// takes seconds when that is silent.
    fn look_for_addresses(&mut self, now: Instant) {
        match self.looking.as_ref().map(Receiver::try_recv) {
            Some(Ok(addresses)) => {
                self.looking = None;
                self.take_addresses(addresses);
            }
            Some(Err(TryRecvError::Empty)) => return,
            Some(Err(TryRecvError::Disconnected)) => self.looking = None,
            None => {}
        }
        if self.listed.is_some_and(|t| now.duration_since(t) < LIST_TIME) {
            return;
        }
        self.listed = Some(now);
        let (answer, looking) = channel();
        let started = std::thread::Builder::new()
            .name("rsz-phone-lan".to_owned())
            .spawn(move || {
                // nobody waits any more: it was switched off
                let _ = answer.send(server::lan_addresses());
            });
        match started {
            Ok(_) => self.looking = Some(looking),
            Err(error) => tracing::warn!("phone view: no thread to look for the addresses: {error}"),
        }
    }

    /// The choice stays with the address, wherever it is on the new list.
    fn take_addresses(&mut self, addresses: Vec<LanAddress>) {
        self.has_looked = true;
        let before = self
            .addresses
            .get(self.panel.chosen_address)
            .map(|a| a.ip.clone());
        self.addresses = addresses;
        self.panel.chosen_address = before
            .and_then(|ip| self.addresses.iter().position(|a| a.ip == ip))
            .unwrap_or(0);
    }

    fn publish_timetable_and_state(&mut self, play: &Play, now: Instant) {
        let Some(server) = &self.server else { return };
        self.published = Some(now);
        let scene = play.scene();
        let service = scene.facts.service.as_deref();
        if server.devices() > 0 || self.timetabled.is_none_or(|t| now.duration_since(t) >= IDLE_TIME) {
            self.timetabled = Some(now);
            // written out again only for another timetable: a drawing has thousands of elements
            let drawn = service.and_then(|facts| {
                let card = facts.timetable.card.as_ref();
                Some((&facts.timetable, card.filter(|card| !card.pages.is_empty())?))
            });
            if let Some((timetable, card)) = drawn
                && !(self.card.as_ref()).is_some_and(|(of, _)| Arc::ptr_eq(of, timetable))
            {
                self.card = Some((Arc::clone(timetable), page::card_json(card)));
            }
            let card = self.card.as_ref().filter(|_| drawn.is_some());
            let card = card.map(|(_, json)| json.as_str());
            server.publish_timetable(page::timetable_json(service, self.language, card));
        }
        let outside = play.camera.view() != View::Eyes || !scene.drives;
        let paused = scene.pace.paused;
        server.publish_state(page::state_json(service, scene.weather.seconds, outside, paused));
    }

    fn publish_screens(&mut self, play: &Play, now: Instant) {
        if self.server.is_none() {
            return;
        }
        self.drawn = Some(now);
        let current_gen = play.displays().phone_generation();
        if current_gen != self.generation
            || (self.monitors.is_empty() && !play.displays().phone_screens().is_empty())
        {
            self.generation = current_gen;
            self.sent = [0; MOST_SCREENS];
            if let Some(server) = &self.server {
                server.drop_frames();
            }
            self.rebuild_monitors(play);
            if let Some(server) = &self.server {
                server.publish_screens(&self.screen_names);
            }
        }

        let Some(server) = &self.server else { return };
        let watching = server.watched();
        let count = self.monitors.len().min(MOST_SCREENS);
        for (number, monitor) in self.monitors.iter().take(count).enumerate() {
            let bit = 1_u64 << number;
            if (watching & bit) == 0 {
                continue;
            }
            if (self.watched & bit) == 0 {
                self.sent[number] = 0;
            }
            if !server.ready(number) {
                continue;
            }
            let (screen, sent) = (monitor.screen_index, &mut self.sent[number]);
            if let Some(make) = play.displays().phone_frame(screen, monitor.part, sent) {
                server.publish_frame(number, make);
            }
        }
        self.watched = watching;
    }

    fn rebuild_monitors(&mut self, play: &Play) {
        self.monitors.clear();
        self.screen_names.clear();
        for meta in play.displays().phone_screens() {
            let uvs: Vec<[Vec2; 3]> = meta
                .surfaces
                .iter()
                .flat_map(|surface| surface.triangles.iter().map(|tri| [tri[0].1, tri[1].1, tri[2].1]))
                .collect();
            let mut parts = taps::find_parts(&uvs);
            if parts.is_empty() {
                parts.push(taps::Part::default());
            }
            let multi = parts.len() > 1;
            let surfaces: Arc<[ScreenSurface]> = meta.surfaces.into();
            for (i, part) in parts.into_iter().enumerate() {
                let name = if multi {
                    format!("{} {}", meta.name, i + 1)
                } else {
                    meta.name.clone()
                };
                tracing::info!(
                    "phone view: screen \"{name}\" at {:.3} {:.3} {:.3} {:.3}",
                    part.left,
                    part.top,
                    part.right,
                    part.bottom
                );
                self.screen_names.push(name);
                self.monitors.push(Monitor {
                    screen_index: meta.index,
                    part,
                    surfaces: Arc::clone(&surfaces),
                });
            }
        }
    }

    fn take_touches(&mut self, play: &mut Play, config: &InputConfig) {
        let touches = match &self.server {
            Some(server) => server.take_touches(),
            None => return,
        };
        if touches.is_empty() {
            return;
        }
        let scene = Arc::clone(play.scene());
        if scene.pace.paused || play.camera.view() != View::Eyes || !scene.drives {
            return;
        }
        if play.displays().phone_generation() != self.generation {
            return;
        }
        let cab_vehicle = play.displays().phone_cab_vehicle();
        for touch in touches {
            let Some(monitor) = self.monitors.get(touch.screen) else {
                continue;
            };
            let uv = taps::place(monitor.part, touch.x, touch.y);
            let controls = cab_vehicle
                .and_then(|id| scene.vehicle(id))
                .map(|vehicle| controls_at(play, vehicle, &monitor.surfaces, uv))
                .unwrap_or_default();

            if let Some(over) = controls.over.as_deref()
                && let Some(command) = taps::click_command(config, over)
            {
                send_click(play, command);
                continue;
            }
            play.displays_mut()
                .phone_touch(monitor.screen_index, [uv.x, uv.y]);
            if let Some(screen) = controls.screen.as_deref()
                && let Some(command) = taps::click_command(config, screen)
            {
                send_click(play, command);
            }
        }
    }
}

fn send_click(play: &mut Play, command: rsz_input::Command) {
    play.act(Act::Input(InputEvent::new(command, Phase::Press)));
    play.act(Act::Input(InputEvent::new(command, Phase::Release)));
}

/// Finds the topmost cab control lying over a screen tap (up to [`taps::OVER_REACH`]) and whether the screen itself is a control.
fn controls_at(
    play: &Play,
    vehicle: &crate::world::scene::VehicleScene,
    surfaces: &[ScreenSurface],
    uv: Vec2,
) -> taps::ControlsAt {
    let mut spots: Vec<(String, taps::Spot)> = Vec::new();
    let mut result = taps::ControlsAt::default();
    let mut highest = 0.0_f32;

    play.stage
        .for_each_cab_controls(vehicle, |controls, pose, is_shown| {
            let pose_at = |submodel: u32| -> Mat4 {
                pose.and_then(|p| p.get(submodel as usize).copied())
                    .or_else(|| controls.rest_transform(submodel as usize))
                    .unwrap_or(Mat4::IDENTITY)
            };
            let mut local_spots = Vec::new();
            for surface in surfaces {
                if !is_shown(surface.submodel) {
                    continue;
                }
                let frame = pose_at(surface.submodel);
                for tri in &surface.triangles {
                    let corners = [
                        frame.transform_point3(tri[0].0),
                        frame.transform_point3(tri[1].0),
                        frame.transform_point3(tri[2].0),
                    ];
                    let uvs = [tri[0].1, tri[1].1, tri[2].1];
                    if let Some(spot) = taps::spot_of(corners, uvs, uv) {
                        local_spots.push((surface.name.clone(), spot));
                    }
                }
            }
            if local_spots.is_empty() {
                return;
            }
            controls.for_each_visible_control(pose, is_shown, |submodel, control_submodel, corners| {
                // a screen which is a control itself, or hangs on one, doesn't lie over itself
                if surfaces.iter().any(|surface| surface.submodel == submodel) {
                    return;
                }
                let Some(rsz_vehicle_def::cab::Shows::Control(control)) =
                    vehicle.kind.control_at(control_submodel)
                else {
                    return;
                };
                let label = control.key();
                for (_, spot) in &local_spots {
                    if let Some(distance) = taps::over(*spot, corners, taps::OVER_REACH)
                        && distance > highest
                    {
                        highest = distance;
                        result.over = Some(label.to_owned());
                    }
                }
            });
            spots.extend(local_spots);
        });

    if let Some((screen_name, _)) = spots.first()
        && let Some(rsz_vehicle_def::cab::Shows::Control(control)) = vehicle.kind.control_at(screen_name)
    {
        result.screen = Some(control.key().to_owned());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_run_has_its_own_secrets_and_leaves_none() {
        let mut phone = Phone::default();
        let mut before = Vec::new();
        for _ in 0..2 {
            phone.start_local(0, Language::English).expect("start");
            let secrets = phone.secrets().clone();
            assert_eq!((secrets.token.len(), secrets.key.len()), (16, crypto::KEY_BYTES));
            assert!(!before.contains(&secrets.key) && !before.contains(&secrets.token.clone().into_bytes()));
            before.extend([secrets.key, secrets.token.into_bytes()]);
        }
        phone.configure(false, 7424);
        assert!(!phone.is_on() && !phone.is_running());
        assert!(phone.secrets().token.is_empty() && phone.secrets().key.is_empty());
    }

    /// One which couldn't be had is tried again only when asked for, or for another number.
    #[test]
    fn another_port_is_tried_after_one_which_could_not_be_had() {
        let mut phone = Phone::default();
        phone.configure(true, 7000);
        phone.failure = "taken".to_owned();
        phone.configure(true, 7000);
        assert_eq!(phone.failure, "taken");
        phone.configure(true, 7001);
        assert!(phone.failure.is_empty());
        assert!(!phone.is_running(), "only the game starts it");
        phone.configure(true, 70_000);
        assert_eq!(phone.asked_port, server::DEFAULT_PORT);
    }

    #[test]
    fn chosen_address_stays_chosen_on_another_list() {
        let list = |ips: &[&str]| -> Vec<LanAddress> {
            let of = |ip: &&str| LanAddress {
                ip: (*ip).to_owned(),
                adapter: String::new(),
            };
            ips.iter().map(of).collect()
        };
        let mut phone = Phone::default();
        phone.take_addresses(list(&["10.0.0.1", "10.0.0.2"]));
        phone.panel.chosen_address = 1;
        phone.take_addresses(list(&["10.0.0.3", "10.0.0.1", "10.0.0.2"]));
        assert_eq!(phone.panel.chosen_address, 2);
        phone.take_addresses(list(&["10.0.0.3"]));
        assert_eq!(phone.panel.chosen_address, 0);
    }
}
