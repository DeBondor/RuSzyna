// SPDX-License-Identifier: MPL-2.0
//! The window with invented data, for looking at it, for pictures and for tests. The launcher underneath is the real one and
//! works in a folder of its own on an invented game, so whatever can be done there is done as it always is. Only what would
//! start a program, go out into the net or look at this computer is made up here.

mod acts;
mod archive;
mod game;
mod pictures;
mod program;
mod records;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use rsz_launcher_core::devices::{DeviceSource, invented_pad};
use rsz_launcher_core::diagnosis::Repair;
use rsz_launcher_core::find::Places;
use rsz_launcher_core::launcher::{Cancel, Event, Options, RecordRequest, RecordResponse, Request, Response};
use rsz_launcher_core::settings::{Experience, LanguageChoice, Quality};
use rsz_launcher_core::text::{Language, Message, Result};

pub use acts::archives;
pub use archive::zip;
pub use game::Size;

use crate::backend::{Backend, Real};
use crate::memory::Memory;

/// How things stand in the invented world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Stand {
    /// Much was driven, and there is everything.
    #[default]
    Ready,
    /// The questions of the first start are answered, and nothing was done yet.
    New,
    /// The launcher was never started.
    First,
    /// There is no MaSzyna.
    NoGame,
    /// Everything takes for ever.
    Loading,
    /// Nothing works but the window.
    Error,
    /// Not even that.
    Broken,
    /// The game ends with a fault whenever it is started, and did so the last time.
    Crash,
}

/// How the invented world is made.
#[derive(Clone, Debug, PartialEq)]
pub struct Invention {
    /// The folder it is in.
    pub home: PathBuf,
    /// How things stand.
    pub stand: Stand,
    /// How much there is.
    pub size: Size,
    /// The language of the system.
    pub language: Language,
    /// How long a drive takes.
    pub drive: Duration,
}

/// The launcher in an invented world.
pub struct Invented {
    real: Real,
    of: Invention,
    /// The folder goes with it when nobody named one.
    own_folder: Option<PathBuf>,
    repaired: Mutex<Vec<Repair>>,
    asked: AtomicU32,
    crashed: AtomicBool,
}

/// Says that the game of a folder is whole, and how much is in it.
const MARK: &str = "invented.txt";

static MADE: AtomicU32 = AtomicU32::new(0);

/// A message of the invented world.
fn say(pl: &str, en: &str) -> Message {
    Message {
        key: "invented".to_owned(),
        pl: pl.to_owned(),
        en: en.to_owned(),
    }
}

impl Invented {
    /// Makes the world, in a folder of its own which goes with it when `home` is empty. A game which is there already is
    /// used again.
    pub fn open(mut of: Invention) -> Result<Self> {
        let own_folder = of.home.as_os_str().is_empty().then(|| {
            let number = MADE.fetch_add(1, Ordering::Relaxed);
            std::env::temp_dir().join(format!("ruszyna-invented-{}-{number}", std::process::id()))
        });
        if let Some(folder) = &own_folder {
            of.home.clone_from(folder);
        }
        let game = of.home.join("game");
        program::publish(&of.home, "0.2.0")?;
        make(&game, of.size).map_err(|error| say("Nie można zapisać gry na niby.", &error.to_string()))?;
        let player = of
            .home
            .join(format!("{:?}-{}", of.stand, of.language.code()).to_lowercase());
        let begins = !player.exists();
        let real = Real::open(Options {
            home: Some(player),
            program: Some(game.join("eu07-x64_2026-12-20_0123456ab.exe")),
            system_language: Some(of.language.code().to_owned()),
            places: Some(Places {
                folders: match of.stand {
                    Stand::NoGame => Vec::new(),
                    _ => vec![game.clone()],
                },
                ..Places::default()
            }),
            // a folder with an installed package, of which the system isn't told
            program_folder: Some(program::installed(&of.home)?),
            program_places: Some(program::places(&of.home)),
            releases: program::releases(&of.home),
            devices: DeviceSource::Given {
                pads: vec![invented_pad(0, PAD)],
                ports: vec!["COM3".to_owned(), "COM5".to_owned()],
            },
            ..Options::default()
        })?;
        let invented = Self {
            real,
            of,
            own_folder,
            repaired: Mutex::new(Vec::new()),
            asked: AtomicU32::new(0),
            crashed: AtomicBool::new(false),
        };
        if begins {
            invented.live(&game)?;
        }
        Ok(invented)
    }

    /// Publishes a version of RuSzyna in the invented world, as the only one.
    pub fn publish(&self, version: &str) -> Result<()> {
        program::publish(&self.of.home, version)
    }

    /// Takes the list of the releases away, as when there is no net.
    pub fn cut_off(&self) -> std::io::Result<()> {
        std::fs::remove_file(self.of.home.join("releases").join("list.json"))
    }

    /// What the player has done before the window opens.
    fn live(&self, game: &Path) -> Result<()> {
        let stand = self.of.stand;
        if stand != Stand::First {
            if stand != Stand::NoGame {
                self.quietly(Request::ChooseGame {
                    path: game.to_path_buf(),
                })?;
            }
            self.quietly(Request::Begin {
                language: match self.of.language {
                    Language::Polish => LanguageChoice::Pl,
                    Language::English => LanguageChoice::En,
                },
                experience: Experience::PlayedALittle,
            })?;
        }
        if matches!(stand, Stand::Ready | Stand::Crash) {
            self.settle(game)?;
        }
        Ok(())
    }

    fn quietly(&self, request: Request) -> Result<Response> {
        self.real.handle(request, &Cancel::default(), &|_| ())
    }

    /// What goes wrong with every request in the stands made for that.
    fn troubles(&self, cancel: &Cancel) -> Result<()> {
        let why = match self.of.stand {
            Stand::Broken => say(
                "Folder z plikami gracza jest tylko do odczytu.",
                "The folder with the player's files is read-only.",
            ),
            Stand::Error => say(
                "Dysk nie odpowiada. Sprawdź, czy jest podłączony.",
                "The disk doesn't answer. See whether it is connected.",
            ),
            Stand::Loading => {
                while Self::wait(cancel, Duration::from_secs(60)) {}
                say("Przerwano.", "Stopped.")
            }
            _ => return Ok(()),
        };
        Err(why.into())
    }

    /// Waits a moment, unless it is told to stop.
    fn wait(cancel: &Cancel, time: Duration) -> bool {
        let step = Duration::from_millis(40);
        let mut left = time;
        while !left.is_zero() {
            if cancel.is_cancelled() {
                return false;
            }
            std::thread::sleep(step.min(left));
            left = left.saturating_sub(step);
        }
        !cancel.is_cancelled()
    }
}

impl Drop for Invented {
    fn drop(&mut self) {
        if let Some(folder) = &self.own_folder {
            // what can't be deleted now is a folder of temporary files, which the system clears
            let _left = std::fs::remove_dir_all(folder);
        }
    }
}

fn make(game: &Path, size: Size) -> std::io::Result<()> {
    let mark = format!("An invented game: {size:?}, 1\n");
    if std::fs::read_to_string(game.join(MARK)).is_ok_and(|known| known == mark) {
        return Ok(());
    }
    game::write(game, size)?;
    std::fs::write(game.join(MARK), mark)
}

impl Backend for Invented {
    fn handle(&self, request: Request, cancel: &Cancel, tell: &(dyn Fn(Event) + Sync)) -> Result<Response> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        // the window itself has to look somehow
        let is_of_the_window = matches!(request, Request::State {} | Request::Settings {});
        if self.of.stand == Stand::Broken || !is_of_the_window {
            if self.of.stand == Stand::Loading && matches!(request, Request::Library { .. }) {
                tell(Event::Progress {
                    text: say("Czytam scenerie", "Reading sceneries"),
                    done: 61,
                    total: 161,
                    item: "wierzbowo_szumin_061.scn".to_owned(),
                });
            }
            self.troubles(cancel)?;
        }
        self.act(request, cancel, tell)
    }

    fn records(
        &self,
        request: RecordRequest,
        cancel: &Cancel,
        tell: &(dyn Fn(Event) + Sync),
    ) -> Result<RecordResponse> {
        self.troubles(cancel)?;
        self.real.records(request, cancel, tell)
    }

    fn language(&self) -> Language {
        self.real.language()
    }

    fn memory(&self) -> Memory {
        self.real.memory()
    }

    fn remember(&self, memory: &Memory) {
        self.real.remember(memory);
    }
}

/// The gamepad of the invented computer.
const PAD: &str = "Pad Sterowniczy 2";
/// The quality the invented computer is good for.
const QUALITY: Quality = Quality::High;

#[cfg(test)]
mod tests;
