// SPDX-License-Identifier: MPL-2.0
//! Joins [`rsz_diagnostics`] (`DiagnosticChannel` and `InputScript`) to [`Game`].

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec2};
use rsz_diagnostics::{
    ChannelConfig, DiagnosticChannel, FrameTimes, InputScript, MouseButton, PassTime, ScreenshotOutcome,
    SimulationState, Subject, SubjectState, VehicleState, generate_token,
};
use rsz_input::{Action, Command, InputEvent, Key, Modifiers, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::text::Message;

use crate::game::{Event, Game, Progress};
use crate::shell::args::Args;
use crate::text::plain;

/// Maximum tail bytes read from the active log file for the `log` command.
const MAX_LOG_TAIL_BYTES: u64 = 1024 * 1024;
/// Name of the active log file written by `rsz_launcher_core::run::LogFile`.
const LOG_FILE_NAME: &str = "game.log";

/// Active diagnostic channel and/or self-test input script for one run of the game.
pub struct Diagnostics {
    channel: Option<DiagnosticChannel>,
    script: Option<InputScript>,
    log_path: Option<PathBuf>,
}

impl Diagnostics {
    /// Opens the diagnostic channel and/or loads the input script requested on the command line.
    ///
    /// Returns `Ok(None)` when neither `--diagnostics-port` nor `--input-script` was passed.
    /// When `--diagnostics-port` is set without `--diagnostics-token`, a random token is generated
    /// and written to the log.
    pub fn open(args: &Args, folders: Option<&Folders>) -> Result<Option<Self>, Message> {
        if args.diagnostics_port.is_none() && args.input_script.is_none() {
            return Ok(None);
        }
        let channel = match args.diagnostics_port {
            Some(port) => {
                let (token, generated) = match args.diagnostics_token.clone() {
                    Some(token) => (token, false),
                    None => (generate_token(), true),
                };
                let config = ChannelConfig::new(port, Some(token.clone()));
                let channel = DiagnosticChannel::open(config)
                    .map_err(|error| plain(format!("diagnostics: {error}")))?;
                if generated {
                    tracing::info!("diagnostics: token {token}");
                }
                Some(channel)
            }
            None => None,
        };
        let script = match &args.input_script {
            Some(path) => Some(
                InputScript::from_file(path)
                    .map_err(|error| plain(format!("{}: {error}", path.display())))?,
            ),
            None => None,
        };
        let log_path = folders
            .and_then(|folders| folders.logs().ok())
            .and_then(|logs| logs.disk_path(LOG_FILE_NAME).ok());
        Ok(Some(Self {
            channel,
            script,
            log_path,
        }))
    }

    /// Returns `true` while the diagnostic channel or input script holds the mouse.
    pub fn holds_mouse(&self) -> bool {
        self.channel.as_ref().is_some_and(DiagnosticChannel::holds_mouse)
            || self.script.as_ref().is_some_and(InputScript::is_driving)
    }

    /// Whether the script has taken over: the keys of the player are ignored then, as in the original.
    pub fn holds_keys(&self) -> bool {
        self.script.as_ref().is_some_and(InputScript::is_driving)
    }

    /// Does what came in since the last frame, and what the script has for this one. The script begins when it `may_play` and the scenery is
    /// read, as those of the original begin in the mode they are for.
    pub fn pump(&mut self, game: &mut Game, window: [u32; 2], framebuffer: [u32; 2], may_play: bool) {
        let mut subject = GameSubject {
            game,
            window,
            framebuffer,
            log_path: self.log_path.as_deref(),
        };
        if let Some(channel) = &mut self.channel {
            channel.pump(&mut subject);
        }
        if let Some(script) = &mut self.script
            && may_play
            && subject.game.progress() != Some(Progress::Loading)
        {
            script.step(&mut subject);
        }
    }
}

/// [`Subject`] adapter around a live [`Game`] for one frame pump.
struct GameSubject<'a> {
    game: &'a mut Game,
    window: [u32; 2],
    framebuffer: [u32; 2],
    log_path: Option<&'a Path>,
}

impl Subject for GameSubject<'_> {
    fn state(&self) -> SubjectState {
        let (play, renderer) = self.game.measured();
        let mode = match self.game.progress() {
            Some(Progress::Loading) => Some("loading".to_owned()),
            Some(Progress::Playing) => Some(if play.is_some_and(|play| play.scene().drives) {
                "driver".to_owned()
            } else {
                "walking".to_owned()
            }),
            None => Some("menu".to_owned()),
        };
        let cursor = self
            .game
            .pointer_position()
            .map_or([0, 0], |at| [at.x.round() as i32, at.y.round() as i32]);
        let camera = play.map_or([0.0; 3], |play| play.shot().position.to_array());
        let folder = std::env::current_dir().map_or_else(|_| String::new(), utf8_path);
        let screenshots = self
            .game
            .pictures_dir()
            .map_or_else(String::new, |path| utf8_path(path.to_path_buf()));

        let simulation = play.map(|play| {
            let scene = play.scene();
            SimulationState {
                scenery: play.stage.content().scenery.clone(),
                time_seconds: scene.time,
                clock_seconds: scene.weather.seconds,
                paused: scene.pace.paused,
                time_scale: scene.pace.speed,
                vehicle_count: scene.vehicles.len(),
                weather_overcast: scene.weather.overcast,
                rain: scene.weather.rain,
                snow: scene.weather.snow,
            }
        });

        let vehicle = play.and_then(|play| {
            let scene = play.scene();
            let Frame::Vehicle(id) = scene.player?.frame else {
                return None;
            };
            let vehicle = scene.vehicle(id)?;
            let driving = scene.driving.as_deref();
            let desk = scene.cab.as_deref().and_then(|cab| cab.desk.as_ref());
            let cab = if vehicle.works.driven_from != 0 {
                vehicle.works.driven_from
            } else {
                desk.map_or(0, |desk| match desk.cab {
                    1 => 1,
                    2 => -1,
                    _ => 0,
                })
            };
            Some(VehicleState {
                name: vehicle.name.to_string(),
                speed_kmh: driving
                    .map_or_else(|| vehicle.motion.velocity.length() * 3.6, |driving| driving.speed),
                position: vehicle.motion.pose.position.to_array(),
                cab,
                master_controller: driving.map_or(0, |driving| driving.throttle[0]),
                reverser: driving.map_or(0, |driving| driving.direction),
                brake_pipe_bar: driving.map_or_else(
                    || desk.map_or(0.0, |desk| desk.pipe_pressure),
                    |driving| driving.pressures[0],
                ),
                brake_cylinder_bar: driving.map_or_else(
                    || desk.map_or(0.0, |desk| desk.brake_pressure),
                    |driving| driving.pressures[1],
                ),
                main_reservoir_bar: driving.map_or_else(
                    || desk.map_or(0.0, |desk| desk.reservoir_pressure),
                    |driving| driving.pressures[2],
                ),
                line_voltage: desk.map_or(0.0, |desk| desk.hv_voltage),
                battery_on: desk.is_some_and(|desk| desk.lamps.battery),
                // the scene knows only of those which reach the wire
                pantographs_up: vehicle.works.strips.iter().any(|strip| strip.touching),
            })
        });

        let [seconds, work, worst] = self.game.frame_seconds();
        let fps = if seconds > 1e-6 { 1.0 / seconds } else { 0.0 };
        let (world_ms, stage_ms, draw_ms) = play.map_or((0.0, 0.0, 0.0), |play| {
            let (stage, draw) = play.costs();
            (play.step_cost() * 1000.0, stage * 1000.0, draw * 1000.0)
        });
        let (gpu_ms, passes) = renderer.times().map_or((None, Vec::new()), |times| {
            let passes = times
                .passes
                .iter()
                .map(|pass| PassTime {
                    name: pass.name.to_owned(),
                    ms: f64::from(pass.milliseconds),
                })
                .collect();
            (Some(f64::from(times.whole)), passes)
        });
        let frame_times = Some(FrameTimes {
            fps,
            frame_ms: seconds * 1000.0,
            worst_frame_ms: worst * 1000.0,
            cpu_ms: work * 1000.0,
            world_ms,
            stage_ms,
            draw_ms,
            gpu_ms,
            passes,
        });

        SubjectState {
            window: self.window,
            framebuffer: self.framebuffer,
            cursor,
            picking: self.game.is_cursor_shown(),
            camera,
            folder,
            screenshots,
            mode,
            simulation,
            vehicle,
            frame_times,
        }
    }

    fn take_screenshot(&mut self, with_ui: bool) -> Result<ScreenshotOutcome, String> {
        if self.game.pictures_dir().is_none() {
            return Err("screenshots directory is not configured".to_owned());
        }
        self.game.take_picture(with_ui);
        Ok(ScreenshotOutcome::Queued)
    }

    fn key(&mut self, key: Key, pressed: bool, _modifiers: Modifiers) {
        self.game.event(Event::Key(key, pressed));
    }

    fn type_text(&mut self, text: &str) {
        self.game.event(Event::Text(text.to_owned()));
    }

    fn mouse_enter(&mut self, entered: bool) {
        if !entered {
            self.game.event(Event::PointerGone);
        }
    }

    fn mouse_move(&mut self, x: f64, y: f64) {
        self.game.event(Event::Pointer(Vec2::new(x as f32, y as f32)));
    }

    fn mouse_button(&mut self, button: MouseButton, pressed: bool, _modifiers: Modifiers) {
        let key = match button {
            MouseButton::Left => Key::MouseLeft,
            MouseButton::Right => Key::MouseRight,
            MouseButton::Middle => Key::MouseMiddle,
        };
        self.game.event(Event::Key(key, pressed));
    }

    fn mouse_wheel(&mut self, offset: f64, _modifiers: Modifiers) {
        self.game.event(Event::Wheel(offset as f32));
    }

    fn begin_picking(&mut self) -> bool {
        let (play, _) = self.game.measured();
        if play.is_some_and(|play| play.scene().drives || play.scene().stands) {
            self.game.show_cursor(true);
        }
        true
    }

    fn command(&mut self, command: Command, param1: f64, param2: f64, pressed: bool) -> Result<(), String> {
        let event = InputEvent {
            action: Action::Command(command),
            phase: if pressed { Phase::Press } else { Phase::Release },
            value: [param1, param2],
        };
        if self.game.command(&event) {
            Ok(())
        } else {
            Err("nothing is played".to_owned())
        }
    }

    fn teleport_camera(&mut self, position: [f64; 3]) -> Result<(), String> {
        let Some(play) = self.game.play() else {
            return Err("camera works in the driver mode only".to_owned());
        };
        let mut bookmark = play.camera.here();
        bookmark.position = DVec3::new(position[0], position[1], position[2]);
        play.look_from(bookmark);
        Ok(())
    }

    fn is_driver_mode(&self) -> bool {
        self.game.measured().0.is_some()
    }

    fn read_log(&self, max_lines: usize, contains: Option<&str>) -> Result<Vec<String>, String> {
        let Some(path) = self.log_path else {
            return Err("log file is not available".to_owned());
        };
        read_log_tail(path, max_lines, contains)
    }

    fn quit(&mut self) {
        self.game.request_quit();
    }
}

/// Formats a path with forward slashes so tools on every platform read it uniformly.
fn utf8_path(path: PathBuf) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// Reads up to `max_lines` recent lines from `path`, optionally filtered case-insensitively by `contains`.
fn read_log_tail(path: &Path, max_lines: usize, contains: Option<&str>) -> Result<Vec<String>, String> {
    let mut file =
        File::open(path).map_err(|error| format!("cannot open log {}: {error}", path.display()))?;
    let len = file
        .metadata()
        .map_err(|error| format!("cannot stat log {}: {error}", path.display()))?
        .len();
    let start = len.saturating_sub(MAX_LOG_TAIL_BYTES);
    file.seek(SeekFrom::Start(start))
        .map_err(|error| format!("cannot seek log {}: {error}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_LOG_TAIL_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read log {}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let mut lines = text.lines();
    if start > 0 {
        // drop the partial first line after seeking into the middle of the file
        let _ = lines.next();
    }
    let needle = contains.map(str::to_lowercase);
    let mut matched: Vec<String> = lines
        .filter(|line| match &needle {
            Some(needle) => line.to_lowercase().contains(needle),
            None => true,
        })
        .map(str::to_owned)
        .collect();
    if matched.len() > max_lines {
        matched.drain(..matched.len() - max_lines);
    }
    Ok(matched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    fn port_of(diagnostics: &Diagnostics) -> u16 {
        diagnostics.channel.as_ref().expect("a channel").port()
    }

    #[test]
    fn open_without_flags_returns_none() {
        let args = Args::try_parse_from(["ruszyna-game"]).expect("plain args");
        let opened = Diagnostics::open(&args, None).expect("no error");
        assert!(opened.is_none());
    }

    #[test]
    fn open_with_port_generates_token_and_rejects_unauthenticated() {
        let args = Args::try_parse_from(["ruszyna-game", "--diagnostics-port=0"]).expect("port arg");
        let diagnostics = Diagnostics::open(&args, None).expect("opened").expect("active");
        let port = port_of(&diagnostics);
        assert!(port > 0);

        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
        stream.write_all(b"state\n").expect("send");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("reply");
        assert!(line.contains("unauthorized"), "got {line}");
    }

    #[test]
    fn open_with_explicit_token_accepts_auth() {
        let args = Args::try_parse_from([
            "ruszyna-game",
            "--diagnostics-port=0",
            "--diagnostics-token=secret-42",
        ])
        .expect("token args");
        let diagnostics = Diagnostics::open(&args, None).expect("opened").expect("active");
        let port = port_of(&diagnostics);

        let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok();
        stream.write_all(b"auth secret-42\n").expect("auth");
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).expect("reply");
        assert_eq!(line.trim(), r#"{"ok":true}"#);
    }

    #[test]
    fn open_with_script_loads_file_and_errors_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        let script_path = dir.path().join("selftest.txt");
        std::fs::write(&script_path, "# comment\nlog hello\nquit\n").expect("write");

        let args = Args::try_parse_from([
            "ruszyna-game",
            "--input-script",
            script_path.to_str().expect("utf-8"),
        ])
        .expect("script args");
        let diagnostics = Diagnostics::open(&args, None).expect("opened").expect("active");
        assert!(diagnostics.channel.is_none());
        assert!(!diagnostics.holds_mouse() && !diagnostics.holds_keys());

        let missing = dir.path().join("missing.txt");
        let bad_args =
            Args::try_parse_from(["ruszyna-game", "--input-script", missing.to_str().expect("utf-8")])
                .expect("missing args");
        assert!(Diagnostics::open(&bad_args, None).is_err());
    }

    #[test]
    fn read_log_tail_filters_and_caps_lines() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("game.log");
        std::fs::write(
            &path,
            "line 1 alpha\nline 2 Beta\nline 3 alpha\nline 4 gamma\nline 5 ALPHA\n",
        )
        .expect("write log");

        let all = read_log_tail(&path, 2, None).expect("tail");
        assert_eq!(all, vec!["line 4 gamma", "line 5 ALPHA"]);

        let filtered = read_log_tail(&path, 2, Some("alpha")).expect("filtered");
        assert_eq!(filtered, vec!["line 3 alpha", "line 5 ALPHA"]);

        let missing = read_log_tail(&dir.path().join("nope.log"), 10, None);
        assert!(missing.is_err());
    }
}
