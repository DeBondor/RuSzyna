// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/blackboxrecorder.cpp (open, update, close)
//! A recording with its file.

use std::io;
use std::path::{Path, PathBuf};

use super::file::{BackgroundFile, State};
use super::recorder::{Due, Map, Recorder, Start, Surroundings};
use super::{LocalTime, file_name};

/// How large a recording may get.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most bytes in the file. The recording ends in order before it gets there.
    pub bytes: u64,
}

impl Default for Limits {
    /// Half a gigabyte: some thirty hours with a hundred trains on the move.
    fn default() -> Self {
        Self { bytes: 512 << 20 }
    }
}

/// A recording which is being written.
///
/// Each frame [`advance`](Self::advance), give the [`recorder`](Self::recorder) what is due, and tell it what happens. What came
/// in a second goes to the file at the next frame. When the file is full or can't be written the recording ends, but the
/// recorder goes on keeping the driving log.
#[derive(Debug)]
pub struct BlackBox {
    recorder: Recorder,
    file: BackgroundFile,
    path: PathBuf,
    limits: Limits,
    looked: bool,
    full: bool,
}

impl BlackBox {
    /// Makes the file in the folder, which is made too if it isn't there, and writes how the session begins.
    pub fn create(
        folder: &Path,
        limits: Limits,
        start: &Start,
        started: LocalTime,
        map: &Map,
        now: &Surroundings<'_>,
    ) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let (file, path) = Self::make(folder, &start.scenery, started)?;
        let mut black_box = Self {
            recorder: Recorder::new(start, started, map, now),
            file,
            path,
            limits,
            looked: true,
            full: false,
        };
        black_box.hand_over();
        Ok(black_box)
    }

    /// A second session begun in the same second gets another name.
    fn make(folder: &Path, scenery: &str, started: LocalTime) -> io::Result<(BackgroundFile, PathBuf)> {
        let mut tried = 1;
        loop {
            let scenery = match tried {
                1 => scenery.to_owned(),
                tried => format!("{}-{tried}", super::scenery_stem(scenery)),
            };
            let path = folder.join(file_name(&scenery, started));
            match BackgroundFile::create(&path) {
                Ok(file) => return Ok((file, path)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && tried < 100 => tried += 1,
                Err(error) => return Err(error),
            }
        }
    }

    /// The file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// How the writing goes.
    pub fn state(&self) -> State {
        self.file.state()
    }

    /// The limit was reached, and the file is closed with the end in it.
    pub fn is_full(&self) -> bool {
        self.full
    }

    /// Where to tell what happens.
    pub fn recorder(&mut self) -> &mut Recorder {
        &mut self.recorder
    }

    /// Lets the time go on and tells what is due now, see [`Recorder::advance`].
    pub fn advance(&mut self, delta: f64) -> Due {
        if std::mem::take(&mut self.looked) {
            self.hand_over();
        }
        let due = self.recorder.advance(delta);
        self.looked = due.look;
        due
    }

    fn hand_over(&mut self) {
        if !self.full && self.recorder.size() > self.limits.bytes {
            // what is too much isn't written; the file ends with the last second which fits
            self.recorder.take_bytes().clear();
            self.recorder.end();
            self.full = true;
            self.file.hand_over(self.recorder.take_bytes());
            self.file.close();
        }
        self.file.hand_over(self.recorder.take_bytes());
    }

    /// Writes the end, closes the file and gives the recorder with the driving log, and how the writing went.
    pub fn finish(mut self) -> (Recorder, State) {
        if !self.full {
            self.recorder.end();
            self.hand_over();
        }
        let state = self.file.close();
        (self.recorder, state)
    }
}
