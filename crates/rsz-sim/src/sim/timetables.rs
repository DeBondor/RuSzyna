// SPDX-License-Identifier: MPL-2.0
//! The timetables of the installation, for the drivers.

use rsz_ai::{DepartureCall, Timetables};
use rsz_scenery::timetable::{Timetable, Unread};
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

/// The endings of recordings.
const SOUNDS: [&str; 3] = ["ogg", "flac", "wav"];

/// Timetables read from the files as they are asked for: a driver reads his once.
pub(crate) struct Files<'a> {
    pub files: &'a Vfs,
    /// All times are moved by so much \[min\].
    pub minutes_later: i32,
}

impl Timetables for Files<'_> {
    fn timetable(&self, name: &str) -> Result<Timetable, Box<Unread>> {
        let read = Timetable::load(self.files, name, &Diagnostics::default())?;
        Ok(if self.minutes_later == 0 {
            read
        } else {
            read.moved(self.minutes_later)
        })
    }

    fn departure_call(&self, name: &str) -> Option<DepartureCall> {
        // beside the scenery or among the sounds: the one of the conductor on the platform goes before the one by radio
        let has = |name: String| {
            let folders = ["scenery/", "sounds/"];
            let mut paths = folders.into_iter().flat_map(|folder| {
                let name = &name;
                SOUNDS.map(move |ending| format!("{folder}{name}.{ending}"))
            });
            paths.any(|path| self.files.find(&path).is_some())
        };
        if has(name.to_owned()) {
            Some(DepartureCall { by_radio: false })
        } else {
            has(format!("{name}radio")).then_some(DepartureCall { by_radio: true })
        }
    }
}
