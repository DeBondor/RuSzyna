// SPDX-License-Identifier: MPL-2.0
//! What the tests with a real interpreter have in common: files in memory, a game which waits for its pictures.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_pyhost::content::{Kind, Refusal};
use rsz_pyhost::{
    Content, Interpreter, KeptFiles, Limits, LogLine, Picture, Refresh, ScreenId, ScreenRequest, ScreenState,
    Screens, Settings, Values,
};

/// The installation whose interpreter is used, if there is one. Says so when there isn't.
pub fn installation() -> Option<PathBuf> {
    let found = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from);
    match found.as_deref().map(Interpreter::find) {
        Some(Ok(_)) => found,
        Some(Err(error)) => {
            println!("skipped: {error}");
            None
        }
        None => {
            println!("skipped: RSZ_MASZYNA_DIR isn't set, so there is no Python");
            None
        }
    }
}

/// A folder for what the tests write, in that of the build.
pub fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
}

pub fn settings(installation: PathBuf) -> Settings {
    Settings {
        program: env!("CARGO_BIN_EXE_rsz-pyhost").into(),
        hosts: 1,
        ..Settings::new(installation, folder().join("interpreter"))
    }
}

/// The files of a small game.
#[derive(Default)]
pub struct Files(pub BTreeMap<String, Vec<u8>>);

impl Files {
    pub fn new(files: &[(&str, &str)]) -> Self {
        Self(
            files
                .iter()
                .map(|(path, text)| ((*path).to_owned(), text.as_bytes().to_vec()))
                .collect(),
        )
    }
}

impl Content for Files {
    fn read(&self, path: &str, limit: u64) -> Result<Vec<u8>, Refusal> {
        let file = self.0.get(path).ok_or(Refusal::Missing)?;
        if file.len() as u64 > limit {
            Err(Refusal::TooLarge)
        } else {
            Ok(file.clone())
        }
    }

    fn look(&self, path: &str) -> Option<Kind> {
        match self.0.get(path) {
            Some(file) => Some(Kind::File(file.len() as u64)),
            None => self
                .0
                .keys()
                .any(|file| file.starts_with(&format!("{path}/")))
                .then_some(Kind::Folder),
        }
    }

    fn names(&self, folder: &str) -> Result<Vec<String>, Refusal> {
        let within = self
            .0
            .keys()
            .filter_map(|file| file.strip_prefix(folder)?.strip_prefix('/')?.split('/').next());
        Ok(within.map(str::to_owned).collect())
    }
}

/// A game which waits for each picture, as a real one never does.
pub struct Game {
    pub screens: Screens,
    pub log: Vec<LogLine>,
}

impl Game {
    pub fn new(settings: Settings, files: Files) -> Self {
        Self {
            screens: Screens::new(settings, Arc::new(files), KeptFiles::in_memory()),
            log: Vec::new(),
        }
    }

    pub fn add(&self, script: &str) -> ScreenId {
        self.add_with(script, "", &[])
    }

    pub fn add_with(&self, script: &str, owner: &str, parameters: &[(&str, &str)]) -> ScreenId {
        let parameters: Vec<_> = parameters
            .iter()
            .map(|&(name, value)| (name.to_owned(), value.to_owned()))
            .collect();
        self.screens.add(ScreenRequest {
            script: script.to_owned(),
            parameters: Values::of_parameters(&parameters),
            owner: owner.to_owned(),
            refresh: Refresh::Every(Duration::ZERO),
            priority: 1.0,
        })
    }

    /// Orders a picture and waits for what comes of it.
    pub fn draw(&mut self, id: ScreenId, values: Values) -> Result<Picture, ScreenState> {
        let pictures = self.screens.timing(id).unwrap().pictures;
        self.screens.submit(id, Arc::new(values), Instant::now());
        let begin = Instant::now();
        // the time of the board is what it is told: far enough on, only work in progress keeps a screen from being due
        while !self
            .screens
            .due(Instant::now() + Duration::from_secs(3600))
            .contains(&id)
        {
            if matches!(self.screens.state(id), Some(ScreenState::Dark(_))) {
                break;
            }
            assert!(
                begin.elapsed() < Duration::from_secs(90),
                "no answer in 90 s: {:?}",
                self.screens.status()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        self.log.extend(self.screens.take_log());
        if self.screens.timing(id).unwrap().pictures > pictures {
            Ok(self.screens.picture(id).unwrap())
        } else {
            Err(self.screens.state(id).unwrap())
        }
    }

    /// Draws and gives what the script has printed.
    pub fn say(&mut self, script: &str) -> String {
        let id = self.add(script);
        self.log.clear();
        let result = self.draw(id, Values::default());
        assert!(result.is_ok(), "{script}: {result:?}, {:?}", self.log);
        self.log
            .iter()
            .map(|line| line.text.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub fn quick(limits: Limits) -> Limits {
    Limits {
        load: Duration::from_secs(10),
        draw: Duration::from_millis(700),
        ..limits
    }
}
