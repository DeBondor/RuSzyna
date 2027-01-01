// SPDX-License-Identifier: MPL-2.0
//! Who draws: the scripts in Python in processes of their own, those in Lua and WebAssembly on threads. Nothing here waits for one.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_pyhost::{KeptFiles, Refresh, Values};
use rsz_render::PreparedTexture;
use rsz_scenery::config::Runtime;
use rsz_script::screen::{self as script, ScriptScreens};
use rsz_vfs::{UserDir, Vfs};

/// A script which draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Artist {
    /// In Python.
    Python(rsz_pyhost::ScreenId),
    /// In Lua or WebAssembly.
    Script(script::ScreenId),
}

/// A finished picture, still where it was drawn.
pub enum Picture {
    /// In the memory shared with the process.
    Python(rsz_pyhost::Picture),
    /// Of Lua or WebAssembly.
    Script(Arc<script::Picture>),
}

impl Picture {
    /// Its width and height, pixels.
    pub fn size(&self) -> (u32, u32) {
        match self {
            Self::Python(picture) => (picture.width(), picture.height()),
            Self::Script(picture) => (
                u32::try_from(picture.width).unwrap_or(0),
                u32::try_from(picture.height).unwrap_or(0),
            ),
        }
    }

    /// Makes it ready for the card, with its smaller levels. That takes some milliseconds for a large one, so it is done on another
    /// thread. Nothing for one of no size.
    pub fn prepare(&self) -> Option<PreparedTexture> {
        let (width, height) = self.size();
        let row = width as usize * 4;
        let mut top_first = Vec::new();
        let texels: &[u8] = match self {
            Self::Python(picture) => {
                top_first.resize(picture.size(), 0);
                if !picture.copy_into(&mut top_first, row) {
                    return None;
                }
                &top_first
            }
            Self::Script(picture) => &picture.pixels,
        };
        if row == 0 {
            return None;
        }
        // the card takes the bottom row first
        let mut texture = Vec::with_capacity(texels.len());
        for row in texels.chunks_exact(row).rev() {
            texture.extend_from_slice(row);
        }
        PreparedTexture::of_rgba(width, height, texture)
    }
}

/// How a script is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// There is no picture yet.
    Waiting,
    /// It draws.
    Drawing,
    /// It has no pictures any more, for this reason.
    Dark(String),
}

/// A command a script gave.
pub struct Given {
    /// Who.
    pub by: Artist,
    /// Its name.
    pub name: String,
    /// Its two numbers.
    pub parameters: [i32; 2],
}

/// Where the program with the Python screens is: beside the game, or in a folder above, as the tests are while developing.
fn program(name: &str, game: &Path) -> Option<PathBuf> {
    let folders = game.ancestors().skip(1).take(6);
    folders
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

/// All who draw.
pub struct Artists {
    files: Vfs,
    cache: Option<PathBuf>,
    kept: Option<UserDir>,
    python: Option<rsz_pyhost::Screens>,
    scripts: ScriptScreens,
    /// The player lets the programs of vehicles and add-ons run.
    may_run: bool,
    /// The kinds of scripts the scenery does without.
    without: Vec<Runtime>,
}

impl Artists {
    /// `cache` is for the copy of the interpreter, `kept` for what the scripts write.
    pub fn new(files: Vfs, cache: Option<&UserDir>, kept: Option<UserDir>) -> Self {
        Self {
            scripts: ScriptScreens::new(script::Settings::new(Arc::new(files.clone()))),
            cache: cache.map(|cache| cache.root().join("screens")),
            files,
            kept,
            python: None,
            may_run: true,
            without: Vec::new(),
        }
    }

    /// The same with so many frames from one picture of a script to the next, in the cab of the player and on other vehicles.
    pub fn every(mut self, frames: [Option<i32>; 2]) -> Self {
        let mut settings = script::Settings::new(Arc::new(self.files.clone()));
        settings.cab_frames = frames[0].unwrap_or(settings.cab_frames);
        settings.external_frames = frames[1].unwrap_or(settings.external_frames);
        self.scripts = ScriptScreens::new(settings);
        self
    }

    /// The same for a scenery which does without the screens of these kinds of scripts.
    pub fn without(mut self, without: &[Runtime]) -> Self {
        self.without = without.to_vec();
        self
    }

    /// Whether the programs of vehicles and add-ons may run. Those asked for before go on.
    pub fn let_run(&mut self, may_run: bool) {
        self.may_run = may_run;
    }

    /// The Python screens, begun when the first is asked for. Without a folder for the interpreter there are none.
    fn python(&mut self) -> Option<&rsz_pyhost::Screens> {
        if self.python.is_none() {
            let installation = self.files.layers().first()?.root().to_owned();
            let cache = self.cache.clone()?;
            let mut settings = rsz_pyhost::Settings::new(installation, cache);
            let game = std::env::current_exe().ok();
            let found = settings.program.file_name().and_then(|name| {
                let name = name.to_string_lossy();
                program(&name, game.as_deref()?)
            });
            if let Some(found) = found {
                settings.program = found;
            }
            let kept = match self.kept.take() {
                Some(folder) => KeptFiles::in_folder(folder),
                None => KeptFiles::in_memory(),
            };
            let files = Arc::new(self.files.clone());
            self.python = Some(rsz_pyhost::Screens::new(settings, files, kept));
        }
        self.python.as_ref()
    }

    /// Adds a screen in Python.
    pub fn add_python(&mut self, request: rsz_pyhost::ScreenRequest) -> Option<Artist> {
        if !self.may_run || self.without.contains(&Runtime::Python) {
            return None;
        }
        self.python().map(|python| Artist::Python(python.add(request)))
    }

    /// Adds one in Lua or WebAssembly.
    pub fn add_script(&mut self, request: script::ScreenRequest) -> Option<Artist> {
        let runtime = match script::ScreenLanguage::of(&request.script) {
            Some(script::ScreenLanguage::Wasm) => Runtime::Wasm,
            _ => Runtime::Lua,
        };
        if !self.may_run || self.without.contains(&runtime) {
            return None;
        }
        self.scripts.add(request).map(Artist::Script)
    }

    /// Lets one go.
    pub fn remove(&self, artist: Artist) {
        match artist {
            Artist::Python(id) => {
                if let Some(python) = &self.python {
                    python.remove(id);
                }
            }
            Artist::Script(id) => self.scripts.remove(id),
        }
    }

    /// How much one in Python matters: nothing is drawn for 0.
    pub fn set_priority(&self, artist: Artist, priority: f32) {
        if let (Artist::Python(id), Some(python)) = (artist, &self.python) {
            python.set_priority(id, priority);
        }
    }

    /// A picture of the game goes by. Returns those in Python who want to be told the state.
    pub fn next_frame(&self, now: Instant) -> Vec<Artist> {
        self.scripts.next_frame();
        let due = self.python.as_ref().map(|python| python.due(now));
        due.unwrap_or_default().into_iter().map(Artist::Python).collect()
    }

    /// Whether one in Lua or WebAssembly wants to be told the state. To be asked only while its picture is seen.
    pub fn is_due(&self, artist: Artist) -> bool {
        matches!(artist, Artist::Script(id) if self.scripts.is_due(id))
    }

    /// Tells one the state, and the places touched since the last time if it is of a cab.
    pub fn submit(&self, artist: Artist, values: Arc<Values>, touches: Vec<[f32; 2]>, now: Instant) {
        match artist {
            Artist::Python(id) => {
                if let Some(python) = &self.python {
                    touches.into_iter().for_each(|point| python.touch(id, point));
                    python.submit(id, values, now);
                }
            }
            Artist::Script(id) => self.scripts.submit(id, values, touches),
        }
    }

    /// The pictures finished since the last time.
    pub fn take_pictures(&self) -> Vec<(Artist, Picture)> {
        let python = self.python.as_ref().map(rsz_pyhost::Screens::take_pictures);
        let python = python.unwrap_or_default().into_iter();
        let python = python.map(|(id, picture)| (Artist::Python(id), Picture::Python(picture)));
        let scripts = self.scripts.take_pictures().into_iter();
        python
            .chain(scripts.map(|(id, picture)| (Artist::Script(id), Picture::Script(picture))))
            .collect()
    }

    /// The last picture of one.
    pub fn picture(&self, artist: Artist) -> Option<Picture> {
        match artist {
            Artist::Python(id) => self.python.as_ref()?.picture(id).map(Picture::Python),
            Artist::Script(id) => self.scripts.picture(id).map(Picture::Script),
        }
    }

    /// The commands given since the last time.
    pub fn take_commands(&self) -> Vec<Given> {
        let python = self.python.as_ref().map(rsz_pyhost::Screens::take_commands);
        let python = python.unwrap_or_default().into_iter().map(|given| Given {
            by: Artist::Python(given.screen),
            name: given.name,
            parameters: given.parameters,
        });
        let scripts = self.scripts.take_commands().into_iter().map(|given| Given {
            by: Artist::Script(given.screen),
            name: given.name,
            parameters: given.parameters,
        });
        python.chain(scripts).collect()
    }

    /// Writes what the scripts and their processes have to say into the log.
    pub fn write_log(&self) {
        for line in self.python.iter().flat_map(rsz_pyhost::Screens::take_log) {
            if line.fault {
                tracing::warn!("a screen, {}: {}", line.script, line.text);
            } else {
                tracing::debug!("a screen, {}: {}", line.script, line.text);
            }
        }
        for line in self.scripts.take_log() {
            match line.line.level {
                rsz_script::lua::Level::Error => {
                    tracing::warn!("a screen, {}: {}", line.script, line.line.text);
                }
                rsz_script::lua::Level::Info => {
                    tracing::debug!("a screen, {}: {}", line.script, line.line.text);
                }
            }
        }
    }

    /// How one is.
    pub fn condition(&self, artist: Artist) -> Condition {
        match artist {
            Artist::Python(id) => {
                use rsz_pyhost::ScreenState as S;
                match self.python.as_ref().and_then(|python| python.state(id)) {
                    Some(S::Waiting) => Condition::Waiting,
                    Some(S::Live | S::Failing(_)) => Condition::Drawing,
                    Some(S::Dark(why)) => {
                        let text = why.cause.text(rsz_pyhost::Language::English);
                        Condition::Dark(format!("{text} {}", why.detail))
                    }
                    None => Condition::Dark("it was let go".to_owned()),
                }
            }
            Artist::Script(id) => match self.scripts.state(id) {
                Some(script::ScreenState::Waiting) => Condition::Waiting,
                Some(script::ScreenState::Live) => Condition::Drawing,
                Some(script::ScreenState::Off(why)) => Condition::Dark(why.to_string()),
                None => Condition::Dark("it was let go".to_owned()),
            },
        }
    }

    /// How the processes of the Python screens are.
    pub fn hosts(&self) -> Vec<rsz_pyhost::HostStatus> {
        self.python
            .as_ref()
            .map(rsz_pyhost::Screens::status)
            .unwrap_or_default()
    }
}

/// When a screen of a cab in Python is drawn (`setup.cpp`). `of_cab` is the time the cab gives for those without their own, `usual` that
/// of the settings, milliseconds.
pub fn refresh_of(own: Option<i32>, of_cab: i32, usual: i32) -> Refresh {
    let milliseconds = match own.unwrap_or(0) {
        0 => usual.max(of_cab),
        -1 => return Refresh::Once,
        own if own > 0 => own.max(usual),
        // that time and no other
        own => own.saturating_neg(),
    };
    Refresh::Every(Duration::from_millis(milliseconds.max(1).unsigned_abs().into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_is_drawn_as_often_as_it_asks_but_not_more_often_than_usual() {
        let every = |milliseconds| Refresh::Every(Duration::from_millis(milliseconds));
        assert_eq!(refresh_of(None, 0, 200), every(200));
        assert_eq!(refresh_of(None, 500, 200), every(500));
        assert_eq!(refresh_of(Some(1000), 500, 200), every(1000));
        assert_eq!(refresh_of(Some(50), 0, 200), every(200));
        assert_eq!(refresh_of(Some(-50), 0, 200), every(50));
        assert_eq!(refresh_of(Some(-1), 0, 200), Refresh::Once);
    }

    #[test]
    fn the_program_is_beside_the_game_or_above_the_tests() {
        let folder = tempfile::tempdir().expect("a folder");
        let deps = folder.path().join("deps");
        std::fs::create_dir(&deps).expect("a folder in it");
        assert_eq!(program("host.exe", &deps.join("test.exe")), None);
        std::fs::write(folder.path().join("host.exe"), "").expect("a file");
        let found = Some(folder.path().join("host.exe"));
        assert_eq!(program("host.exe", &deps.join("test.exe")), found);
        assert_eq!(program("host.exe", &folder.path().join("game.exe")), found);
    }
}
