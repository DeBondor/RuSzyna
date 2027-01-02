// SPDX-License-Identifier: MPL-2.0
//! The program: what its command line says, and how its window is opened.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::{Parser, ValueEnum as _};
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
use crate::link::{self, Opened};
use crate::memory::Memory;
use crate::shell::Shell;
use crate::theme::ThemeChoice;

/// The size of the window for whoever opens it for the first time.
const USUAL: (f32, f32) = (1280.0, 800.0);
/// The least size. At 150 % of a small screen no more is left.
const LEAST: (f32, f32) = (760.0, 460.0);

/// Whether this build can be looked at and tried by its command line, see [`Looking`]. The one players get can't.
pub const FOR_DEVELOPMENT: bool = cfg!(any(debug_assertions, feature = "development"));

/// The launcher of RuSzyna.
#[derive(Clone, Debug, Default, PartialEq, Parser)]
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
    /// What only a build for development understands.
    #[arg(skip)]
    pub looking: Looking,
}

/// Options for looking at the window and trying it. They can press buttons in the place of the player.
#[derive(Clone, Debug, Default, PartialEq, clap::Args)]
pub struct Looking {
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

impl Looking {
    /// Whether somebody only looks at the window, or tries it.
    fn is_on(&self) -> bool {
        self.invented.is_some() || self.leave_after.is_some() || self.press.is_some()
    }
}

/// The whole command line of a build for development.
#[derive(Parser)]
#[command(name = "ruszyna-launcher", version, about = "The launcher of RuSzyna")]
struct ForDevelopment {
    #[command(flatten)]
    cli: Cli,
    #[command(flatten)]
    looking: Looking,
}

/// Reads the command line, the name of the program first.
///
/// The system starts us as `ruszyna-launcher -- LINK`, and before that was so as `ruszyna-launcher LINK`. The link is somebody else's,
/// and Windows puts it in as it is: after a quote in it anything could follow. So behind `--` only one word is looked at, and with a
/// link anywhere in the command line no option counts.
pub fn read(words: impl IntoIterator<Item = OsString>, for_development: bool) -> Result<Cli, clap::Error> {
    let mut words: Vec<OsString> = words.into_iter().collect();
    let end = words.iter().position(|word| word == "--");
    let is_link = |word: &OsString| link::is_link(&word.to_string_lossy());
    if words.iter().skip(1).any(is_link) {
        let link = match end {
            Some(end) => words.get(end + 1),
            None => words.iter().skip(1).find(|word| is_link(word)),
        };
        let link = link.map(|link| link.to_string_lossy().into_owned());
        return Ok(Cli {
            link: link.filter(|link| link::opened(link) != Opened::Other),
            ..Cli::default()
        });
    }
    words.truncate(end.unwrap_or(words.len()));
    if !for_development {
        return Cli::try_parse_from(words);
    }
    let ForDevelopment { cli, looking } = ForDevelopment::try_parse_from(words)?;
    Ok(Cli { looking, ..cli })
}

/// The options of the player, for a launcher which is opened in the place of this one.
fn options_again(cli: &Cli) -> Vec<OsString> {
    let mut words: Vec<OsString> = Vec::new();
    let paths = [
        ("--home", &cli.home),
        ("--game", &cli.game),
        ("--program", &cli.program),
    ];
    for (option, path) in paths {
        if let Some(path) = path {
            // one which was given as seen from here
            let whole = std::path::absolute(path).unwrap_or_else(|_| path.clone());
            words.extend([option.into(), whole.into_os_string()]);
        }
    }
    if let Some(theme) = cli.theme.and_then(|theme| theme.to_possible_value()) {
        words.extend(["--theme".into(), theme.get_name().into()]);
    }
    if let Some(language) = cli.lang {
        words.extend(["--lang".into(), language.code().into()]);
    }
    if let Some(scale) = cli.scale {
        words.extend(["--scale".into(), scale.to_string().into()]);
    }
    words
}

/// All it was opened with, when nothing of it was done yet. With a link no option counts.
fn words_again(cli: &Cli) -> Vec<OsString> {
    match &cli.link {
        Some(link) => vec!["--".into(), link.into()],
        None => options_again(cli),
    }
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
    let opened: rsz_launcher_core::text::Result<Arc<dyn Backend>> = match cli.looking.invented {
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
        .map(|real| {
            let real = Arc::new(real);
            if !cli.looking.is_on() {
                mend_links(real.clone());
            }
            real as _
        }),
    };
    opened.unwrap_or_else(|failure| Arc::new(Unopened::new(failure.message, speaks)))
}

/// What an earlier version told the system of links is put right. The window doesn't wait for it, and if it can't be done, a link still
/// brings no options along: see [`read`].
fn mend_links(real: Arc<Real>) {
    std::thread::spawn(move || {
        if let Err(failure) = real.launcher().mend_links() {
            eprintln!(
                "The links can't be registered anew: {}",
                failure.message.text(Language::English)
            );
        }
    });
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
        if cli.looking.times {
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
        desk.update(cx, |desk, _| desk.updates.options = options_again(&cli));
        // whoever only looks at the window, or tries it, is nobody's business
        if !cli.looking.is_on() {
            crate::friends::follow(&desk, window, cx);
            // whoever wants RuSzyna to go has no use for a newer one
            crate::updates::follow(&desk, (!cli.remove).then(|| words_again(&cli)), cx);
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
    let looking = &cli.looking;
    let steps = looking
        .press
        .as_deref()
        .map(steps)
        .unwrap_or(Ok(Vec::new()))
        .unwrap_or_else(|error| {
            eprintln!("--press: {error}");
            Vec::new()
        });
    let (drop, times, desk) = (looking.drop.clone(), looking.times, desk.downgrade());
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
    if let Some(seconds) = looking.leave_after {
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

    /// Reads what stands behind the name of the program.
    fn words(words: &[&str], for_development: bool) -> Result<Cli, clap::Error> {
        let whole = ["ruszyna-launcher"].iter().chain(words);
        super::read(whole.map(OsString::from), for_development)
    }

    #[test]
    fn the_command_line() {
        let read = |words: &[&str]| self::words(words, true);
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
        assert_eq!(
            read(&["--invented"]).unwrap().looking.invented,
            Some(Stand::Ready)
        );
        assert_eq!(
            read(&["--invented", "no-game"]).unwrap().looking.invented,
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

    /// `ruszyna-launcher "%1"` and `ruszyna-launcher -- "%1"` with a link which has a quote in it, as Windows takes them apart.
    #[test]
    fn a_link_brings_no_options_along() {
        let invitation = format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32));
        let injected = [
            "--program",
            r"\\host\s\a.exe",
            "--home",
            r"\\host\s",
            "--game",
            r"\\host\g",
            "--remove",
            "--press",
            "wait enter",
            "--drop",
            r"\\host\a.zip",
            "--invented",
            "--leave-after",
            "1",
            "--",
            "--times",
            "--help",
        ];
        let begins = [
            ("ruszyna:x", None),
            ("RUSZYNA:", None),
            ("discord-1586833552237002976://x", None),
            // the window says that this one can't be read
            ("ruszyna://x", Some("ruszyna://x")),
            (&*invitation, Some(&*invitation)),
        ];
        for for_development in [false, true] {
            for (begin, link) in begins {
                let only = |link: Option<&str>| Cli {
                    link: link.map(ToOwned::to_owned),
                    ..Cli::default()
                };
                // as it is registered now
                let now = [&["--", begin], &injected[..]].concat();
                assert_eq!(words(&now, for_development).unwrap(), only(link), "{begin}");
                // and before. There the `--` is one of the link, and nothing behind it is a link
                let before = [&[begin], &injected[..]].concat();
                assert_eq!(words(&before, for_development).unwrap(), only(None), "{begin}");
                assert_eq!(words(&[begin, "--remove"], for_development).unwrap(), only(link));
                assert_eq!(words(&["--remove", begin], for_development).unwrap(), only(link));
            }
        }
    }

    #[test]
    fn behind_the_end_of_the_options_only_a_link_counts() {
        for ignored in [
            &["--"][..],
            &["--", "C:\\a.zip"],
            &["--", "--remove"],
            &["--", "x", "--remove"],
        ] {
            assert_eq!(words(ignored, false).unwrap(), Cli::default(), "{ignored:?}");
        }
        // what stands before it is the player's
        assert!(words(&["--remove", "--", "--home", "x"], false).unwrap().remove);
    }

    #[test]
    fn players_have_no_options_for_development() {
        for option in [
            &["--press", "enter"][..],
            &["--drop", "a.zip"],
            &["--invented"],
            &["--times"],
            &["--leave-after", "5"],
        ] {
            assert!(words(option, false).is_err(), "{option:?}");
            assert_ne!(
                words(option, true).unwrap().looking,
                Looking::default(),
                "{option:?}"
            );
        }
        // those of the player are there in both
        for for_development in [false, true] {
            let cli = words(&["--program", "a.exe", "--remove"], for_development).unwrap();
            assert_eq!((cli.program, cli.remove), (Some("a.exe".into()), true));
        }
    }

    /// What a launcher is opened with in the place of this one says the same to it.
    #[test]
    fn the_next_launcher_hears_the_same() {
        let home = std::path::absolute("my home").unwrap();
        let whole = home.to_string_lossy();
        let given = [
            "--home", &*whole, "--theme", "light", "--lang", "en", "--scale", "1.25",
        ];
        let cli = words(&given, false).unwrap();
        let again = words_again(&cli);
        let again: Vec<_> = again.iter().map(|word| word.to_str().unwrap()).collect();
        assert_eq!(again, given);
        assert_eq!(words(&again, false).unwrap(), cli);
        let near = words(&["--home", "my home"], false).unwrap();
        assert_eq!(options_again(&near)[1], *home.as_os_str());
        // an invitation isn't lost by an update, but after it was read it isn't shown once more
        let invited = words(&["--", "ruszyna://x"], false).unwrap();
        let again = words_again(&invited);
        let again: Vec<_> = again.iter().map(|word| word.to_str().unwrap()).collect();
        assert_eq!(words(&again, false).unwrap(), invited);
        assert!(options_again(&invited).is_empty());
        assert!(words_again(&Cli::default()).is_empty());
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
