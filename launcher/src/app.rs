// SPDX-License-Identifier: MPL-2.0
//! The program: what its command line says, and how its window is opened.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Entity, InputEvent as _, KeyUpEvent, Keystroke, OperatingSystem, PlatformInput,
    TitlebarOptions, Window, WindowBounds, WindowOptions, px, size,
};
use rsz_launcher_core::launcher::Options;
use rsz_launcher_core::text::Language;

use crate::assets::{Assets, add_fonts};
use crate::backend::{Backend, Real, Unopened};
use crate::desk::{Desk, Forced, News, Screen};
use crate::invented::{Invented, Invention, Size, Stand};
use crate::memory::Memory;
use crate::shell::Shell;
use crate::theme::ThemeChoice;

/// The size of the window for whoever opens it for the first time.
const USUAL: (f32, f32) = (1280.0, 800.0);
/// The least size. At 150 % of a small screen no more is left.
const LEAST: (f32, f32) = (760.0, 460.0);

/// The launcher of RuSzyna.
#[derive(Clone, Debug, Default, Parser)]
#[command(name = "ruszyna-launcher", version, about = "The launcher of RuSzyna")]
pub struct Cli {
    /// An invitation (ruszyna://...). It is shown, and nothing happens before the player says so.
    pub link: Option<String>,
    /// Ask whether RuSzyna is to be removed from this computer. The system's list of programs starts it so.
    #[arg(long)]
    pub remove: bool,
    /// Keep the files of the player in this folder instead of the usual ones.
    #[arg(long, value_name = "FOLDER")]
    pub home: Option<PathBuf>,
    /// Use the installation of MaSzyna in this folder.
    #[arg(long, value_name = "FOLDER")]
    pub game: Option<PathBuf>,
    /// The program of RuSzyna's game, if it isn't beside this one.
    #[arg(long, value_name = "FILE")]
    pub program: Option<PathBuf>,
    /// Begin at this place.
    #[arg(long, value_name = "PLACE")]
    pub screen: Option<Screen>,
    /// Use this theme for now.
    #[arg(long)]
    pub theme: Option<ThemeChoice>,
    /// Speak this language for now: pl or en.
    #[arg(long, value_name = "LANGUAGE", value_parser = language)]
    pub lang: Option<Language>,
    /// Open the window in this size, as 1280x720.
    #[arg(long, value_name = "SIZE", value_parser = window_size)]
    pub size: Option<(f32, f32)>,
    /// Show everything this much larger, as 1.25.
    #[arg(long, value_name = "NUMBER")]
    pub scale: Option<f32>,
    /// Show invented data and touch nothing of the player: for looking at the window.
    #[arg(long, value_name = "STAND", num_args = 0..=1, default_missing_value = "ready", hide = true)]
    pub invented: Option<Stand>,
    /// Press these keys when the window is there, as "tab*3 enter wait down", and use the mouse, as "click:200,300 down:40,50 move:90,50 up:90,50".
    #[arg(long, value_name = "KEYS", hide = true)]
    pub press: Option<String>,
    /// Drop this file into the window when it is there.
    #[arg(long, value_name = "FILE", hide = true)]
    pub drop: Vec<PathBuf>,
    /// Say how long it took until the window was there, and when it is done with --press.
    #[arg(long, hide = true)]
    pub times: bool,
    /// Close the window after so many seconds.
    #[arg(long, value_name = "SECONDS", hide = true)]
    pub leave_after: Option<u64>,
}

fn language(text: &str) -> Result<Language, String> {
    Language::from_code(text).ok_or_else(|| "pl or en".to_owned())
}

fn window_size(text: &str) -> Result<(f32, f32), String> {
    let side = |text: &str| {
        text.trim()
            .parse()
            .ok()
            .filter(|side| (320.0..=16_384.0).contains(side))
    };
    let sides = text
        .split_once('x')
        .and_then(|(width, height)| Some((side(width)?, side(height)?)));
    sides.ok_or_else(|| "a width and a height, as 1280x720".to_owned())
}

/// A step of `--press`.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A key, with what is held.
    Press(Keystroke),
    /// The mouse, at a place in the window.
    Mouse(Mouse, f32, f32),
    /// Time for the launcher to answer.
    Wait,
}

/// What the mouse does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouse {
    /// It goes there.
    Move,
    /// Its left button is pressed.
    Down,
    /// The button is let go.
    Up,
}

impl Mouse {
    fn event(self, x: f32, y: f32, pressed: bool) -> PlatformInput {
        let position = gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y));
        let button = gpui_kit::MouseButton::Left;
        match self {
            Self::Move => PlatformInput::MouseMove(gpui_kit::MouseMoveEvent {
                position,
                pressed_button: pressed.then_some(button),
                ..Default::default()
            }),
            Self::Down => PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
            Self::Up => PlatformInput::MouseUp(gpui_kit::MouseUpEvent {
                button,
                position,
                click_count: 1,
                ..Default::default()
            }),
        }
    }
}

fn mouse(word: &str) -> Option<Result<Vec<Step>, String>> {
    let (what, place) = word.split_once(':')?;
    let what: &[Mouse] = match what {
        "move" => &[Mouse::Move],
        "down" => &[Mouse::Move, Mouse::Down],
        "up" => &[Mouse::Move, Mouse::Up],
        "click" => &[Mouse::Move, Mouse::Down, Mouse::Up],
        _ => return None,
    };
    let place = place
        .split_once(',')
        .and_then(|(x, y)| Some((x.parse().ok()?, y.parse().ok()?)));
    Some(
        place
            .map(|(x, y)| what.iter().map(|what| Step::Mouse(*what, x, y)).collect())
            .ok_or_else(|| format!("no place in {word}")),
    )
}

/// Reads `--press`: keys apart by spaces, `wait` for a moment, and `*5` for five times.
pub fn steps(text: &str) -> Result<Vec<Step>, String> {
    let mut steps = Vec::new();
    for word in text.split_whitespace() {
        if let Some(moves) = mouse(word) {
            steps.extend(moves?);
            continue;
        }
        let (word, times) = match word.rsplit_once('*') {
            Some((word, times)) if !word.is_empty() => {
                (word, times.parse().map_err(|_| format!("{word}*{times}"))?)
            }
            _ => (word, 1_usize),
        };
        let step = if word == "wait" {
            Step::Wait
        } else {
            Step::Press(
                Keystroke::parse_with_os(word, OperatingSystem::Unknown)
                    .map_err(|_| format!("no key {word}"))?,
            )
        };
        steps.extend(std::iter::repeat_n(step, times.min(500)));
    }
    Ok(steps)
}

/// Who does the work behind the window.
pub fn backend(cli: &Cli) -> Arc<dyn Backend> {
    let speaks = cli.lang.or_else(system_language).unwrap_or(Language::Polish);
    let opened: rsz_launcher_core::text::Result<Arc<dyn Backend>> = match cli.invented {
        Some(stand) => Invented::open(Invention {
            home: cli.home.clone().unwrap_or_default(),
            stand,
            size: Size::FULL,
            language: speaks,
            // one which ends with a fault ends soon
            drive: Duration::from_secs(if stand == Stand::Crash { 1 } else { 20 }),
        })
        .map(|made| Arc::new(made) as _),
        None => Real::open(Options {
            home: cli.home.clone(),
            game: cli.game.clone(),
            program: cli.program.clone(),
            ..Options::default()
        })
        .map(|real| Arc::new(real) as _),
    };
    opened.unwrap_or_else(|failure| Arc::new(Unopened::new(failure.message, speaks)))
}

fn system_language() -> Option<Language> {
    Language::from_code(&rsz_launcher_core::system::language()?)
}

/// The window on the screen: as large as it was the last time, but never larger than the screen.
fn bounds(cli: &Cli, memory: &Memory, cx: &App) -> WindowBounds {
    let (mut width, mut height) = cli.size.or(memory.size).unwrap_or(USUAL);
    if let Some(screen) = cx.primary_display() {
        let room = screen.visible_bounds().size;
        width = width.min(room.width.as_f32());
        height = height.min(room.height.as_f32());
    }
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    if memory.maximized && cli.size.is_none() {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// Makes the content of the window. Tests use this as well.
pub fn content(
    backend: Arc<dyn Backend>,
    forced: Forced,
    window: &mut Window,
    cx: &mut App,
) -> (Entity<Desk>, Entity<Shell>) {
    let system = window.appearance();
    let desk = cx.new(|cx| Desk::new(backend, forced, system, cx));
    let shell = cx.new(|cx| Shell::new(desk.clone(), window, cx));
    (desk, shell)
}

/// Opens the window and stays until it is closed.
pub fn run(cli: Cli) {
    let began = Instant::now();
    let (sender, links) = mpsc::unbounded::<String>();
    let app = gpui_kit::application().with_assets(Assets);
    // on macOS links come this way, also while the program runs
    app.on_open_urls(move |urls| {
        for url in urls {
            // when the window is gone nobody wants them any more
            let _gone = sender.unbounded_send(url);
        }
    });
    app.run(move |cx| {
        gpui_kit::init(cx);
        if let Err(error) = add_fonts(cx) {
            eprintln!("The letters can't be used: {error}");
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        open(cli, links, began, cx);
    });
}

fn open(cli: Cli, mut links: mpsc::UnboundedReceiver<String>, began: Instant, cx: &mut App) {
    let backend = backend(&cli);
    let options = WindowOptions {
        window_bounds: Some(bounds(&cli, &backend.memory(), cx)),
        titlebar: Some(TitlebarOptions {
            title: Some("RuSzyna".into()),
            // the bar over the picture is ours; it has the buttons of the window where the system has none
            appears_transparent: cfg!(any(windows, target_os = "macos")),
            traffic_light_position: Some(gpui_kit::point(px(16.0), px(17.0))),
        }),
        window_min_size: Some(size(px(LEAST.0), px(LEAST.1))),
        app_id: Some("ruszyna-launcher".to_owned()),
        ..WindowOptions::default()
    };
    let forced = Forced {
        theme: cli.theme,
        language: cli.lang,
        scale: cli.scale,
    };
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        let (desk, shell) = content(backend.clone(), forced, window, cx);
        desk.update(cx, |desk, cx| {
            if let Some(screen) = cli.screen {
                desk.go(screen, cx);
            }
            if let Some(link) = &cli.link {
                desk.opened(link, cx);
            }
            if cli.remove {
                cx.emit(News::Remove);
            }
        });
        let closing = desk.clone();
        window.on_window_should_close(cx, move |window, cx| {
            let size = match window.window_bounds() {
                WindowBounds::Windowed(bounds)
                | WindowBounds::Maximized(bounds)
                | WindowBounds::Fullscreen(bounds) => bounds.size,
            };
            let mut memory = closing.read(cx).memory.clone();
            memory.maximized = window.is_maximized();
            memory.size = Some((size.width.as_f32(), size.height.as_f32()));
            // the program ends right after, so this one time the window waits for the disk
            backend.remember(&memory);
            true
        });
        if cli.times {
            window.on_next_frame(move |_, _| println!("window {} ms", began.elapsed().as_millis()));
        }
        let watched = desk.downgrade();
        cx.spawn(async move |cx| {
            while let Some(link) = links.next().await {
                if watched.update(cx, |desk, cx| desk.opened(&link, cx)).is_err() {
                    return;
                }
            }
        })
        .detach();
        // whoever only looks at the window, or tries it, is nobody's business
        if cli.invented.is_none() && cli.leave_after.is_none() && cli.press.is_none() {
            crate::friends::follow(&desk, window, cx);
        }
        act(&cli, &desk, window, cx);
        cx.new(|cx| gpui_kit::base::Root::new(shell, window, cx))
    });
    cx.spawn(async move |cx| {
        if let Err(error) = opened.await {
            eprintln!("The window can't be opened: {error}");
            cx.update(|cx| cx.quit());
        }
    })
    .detach();
}

/// Does what the command line asks for, so that every state of the window can be looked at.
fn act(cli: &Cli, desk: &Entity<Desk>, window: &mut Window, cx: &mut App) {
    let steps = cli
        .press
        .as_deref()
        .map(steps)
        .unwrap_or(Ok(Vec::new()))
        .unwrap_or_else(|error| {
            eprintln!("--press: {error}");
            Vec::new()
        });
    let (drop, times, desk) = (cli.drop.clone(), cli.times, desk.downgrade());
    if !steps.is_empty() || !drop.is_empty() || times {
        window
            .spawn(cx, async move |cx| {
                let pause = async |time| cx.background_executor().timer(Duration::from_millis(time)).await;
                pause(1500).await;
                if !drop.is_empty() {
                    let _gone = desk.update(&mut cx.clone(), |_, cx| cx.emit(News::Dropped(drop)));
                    pause(1000).await;
                }
                let mut pressed = false;
                for step in steps {
                    match step {
                        Step::Mouse(what, x, y) => {
                            pressed = pressed && what != Mouse::Up || what == Mouse::Down;
                            let event = what.event(x, y, pressed);
                            let _gone = cx.clone().update(|window, cx| window.dispatch_event(event, cx));
                            pause(60).await;
                        }
                        Step::Wait => pause(700).await,
                        Step::Press(stroke) => {
                            let _gone = cx.clone().update(|window, cx| {
                                window.dispatch_keystroke(stroke.clone(), cx);
                                // buttons do their work when the key is let go
                                window
                                    .dispatch_event(KeyUpEvent { keystroke: stroke }.to_platform_input(), cx);
                            });
                            pause(40).await;
                        }
                    }
                }
                pause(500).await;
                if times {
                    println!("ready");
                }
            })
            .detach();
    }
    if let Some(seconds) = cli.leave_after {
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            cx.update(|cx| cx.quit());
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line() {
        let read = |words: &[&str]| Cli::try_parse_from([&["ruszyna-launcher"], words].concat());
        let cli = read(&[
            "--screen", "train", "--theme", "light", "--lang", "en", "--size", "1024x576", "--scale", "1.25",
        ])
        .unwrap();
        assert_eq!(
            (cli.screen, cli.theme),
            (Some(Screen::Train), Some(ThemeChoice::Light))
        );
        assert_eq!(
            (cli.lang, cli.size),
            (Some(Language::English), Some((1024.0, 576.0)))
        );
        assert_eq!(read(&["--invented"]).unwrap().invented, Some(Stand::Ready));
        assert_eq!(
            read(&["--invented", "no-game"]).unwrap().invented,
            Some(Stand::NoGame)
        );
        assert_eq!(
            read(&["ruszyna://join/x"]).unwrap().link.as_deref(),
            Some("ruszyna://join/x")
        );
        for wrong in [
            ["--size", "big"],
            ["--size", "1x1"],
            ["--lang", "xx"],
            ["--screen", "nowhere"],
        ] {
            assert!(read(&wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn keys_to_press() {
        let read = steps("tab*2 wait ctrl-2 *").unwrap();
        assert_eq!(read.len(), 5);
        assert_eq!(read[0], read[1]);
        assert_eq!(read[2], Step::Wait);
        assert!(matches!(&read[3], Step::Press(stroke) if stroke.modifiers.control && stroke.key == "2"));
        assert!(matches!(&read[4], Step::Press(stroke) if stroke.key == "*"));
        assert!(steps("tab*x").is_err());
        let read = steps("down:4,5 move:6,7.5 up:6,8 click:1,2").unwrap();
        assert_eq!(
            read[1..3],
            [
                Step::Mouse(Mouse::Down, 4.0, 5.0),
                Step::Mouse(Mouse::Move, 6.0, 7.5)
            ]
        );
        assert_eq!(
            (read.len(), read[4].clone()),
            (8, Step::Mouse(Mouse::Up, 6.0, 8.0))
        );
        assert!(steps("click:4").is_err());
        assert_eq!(steps("tab*99999999").unwrap().len(), 500);
    }
}
