// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/uitranscripts.cpp, audio/audio.cpp (fetch_caption)
//! What is spoken, as a text: the files which stand beside the recordings, and their lines in their time. The world tells them, so
//! who plays without sound reads them too.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_vfs::Vfs;

/// The endings of recordings, in the order they are looked for.
pub const ENDINGS: [&str; 3] = ["ogg", "flac", "wav"];
/// The language of the texts. The recordings are in Polish, and so are nearly all the files beside them.
const LANGUAGE: &str = "pl";
/// Seconds of a unit of the times of a file, for the beginning of a line and for its end.
const UNIT: [f64; 2] = [0.10, 0.12];
/// More lines than one recording ever has, and than wait at a time.
const MOST_LINES: usize = 200;
const MOST_WAITING: usize = 400;
/// The longest a line is kept back, seconds.
const LATEST: f64 = 600.0;

/// A line of what is spoken.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds after the recording begins.
    pub at: f64,
    /// Seconds after it when the line is over.
    pub until: f64,
    /// What is said.
    pub text: String,
}

/// Reads the lines of a file: `[begin][end]text`, in tenths of a second. What has no times is a line of its own.
pub fn read(text: &str) -> Vec<Line> {
    let mut lines = Vec::new();
    for row in text.lines() {
        // more than one may stand in a row
        let mut parts = row
            .split(['[', ']'])
            .map(str::trim)
            .filter(|part| !part.is_empty());
        while let Some(first) = parts.next() {
            if lines.len() == MOST_LINES {
                return lines;
            }
            let number = |part: &str| part.parse::<f64>().ok().filter(|number| number.is_finite());
            let Some(begin) = number(first) else {
                push(&mut lines, 0.0, UNIT[1] * first.chars().count() as f64, first);
                continue;
            };
            let (Some(end), Some(said)) = (parts.next().and_then(number), parts.next()) else {
                break;
            };
            if begin != end {
                push(&mut lines, UNIT[0] * begin, UNIT[1] * end, said);
            }
        }
    }
    lines
}

fn push(lines: &mut Vec<Line>, at: f64, until: f64, text: &str) {
    // the old files have a bar for a new line
    let text = text.replace('|', " ").trim().to_owned();
    if !text.is_empty() {
        lines.push(Line {
            at: at.clamp(0.0, LATEST),
            until: until.clamp(0.0, LATEST),
            text,
        });
    }
}

/// The texts of recordings, and those which are to be shown soon.
#[derive(Default)]
pub(super) struct Speech {
    known: HashMap<String, Arc<[Line]>>,
    waiting: Vec<(f64, String)>,
}

impl Speech {
    fn lines(&mut self, files: &Vfs, recording: &str) -> Arc<[Line]> {
        if let Some(known) = self.known.get(recording) {
            return Arc::clone(known);
        }
        let folder_end = recording.rfind('/').map_or(0, |at| at + 1);
        let stem = match recording[folder_end..].rfind('.') {
            Some(dot) => &recording[..folder_end + dot],
            None => recording,
        };
        let read: Arc<[Line]> = files
            .find(&format!("{stem}-{LANGUAGE}.txt"))
            .and_then(|file| file.read().ok())
            .map(|bytes| read(rsz_text::decode(&bytes).trim_start_matches('\u{feff}')))
            .unwrap_or_default()
            .into();
        self.known.insert(recording.to_owned(), Arc::clone(&read));
        read
    }

    /// These recordings begin one after another at a time. Whether any of them has a text.
    pub fn begin(&mut self, files: &Vfs, recordings: &[String], now: f64) -> bool {
        let mut start = now;
        let mut any = false;
        for recording in recordings {
            let lines = self.lines(files, recording);
            for line in &*lines {
                if self.waiting.len() < MOST_WAITING {
                    self.waiting.push((start + line.at, line.text.clone()));
                    any = true;
                }
            }
            // how long a recording is isn't known here, but how long one speaks in it
            start += lines.iter().map(|line| line.until).fold(0.0, f64::max);
        }
        any
    }

    /// The lines whose time has come.
    pub fn take(&mut self, now: f64) -> Vec<String> {
        if self.waiting.iter().all(|(at, _)| *at > now) {
            return Vec::new();
        }
        let (mut due, waiting): (Vec<_>, Vec<_>) = std::mem::take(&mut self.waiting)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        self.waiting = waiting;
        due.sort_by(|one, other| one.0.total_cmp(&other.0));
        due.into_iter().map(|(_, text)| text).collect()
    }
}

/// The file of a recording by its name as the content writes it, in the first of the folders which has it.
pub fn recording(files: &Vfs, folders: &[&str], name: &str) -> Option<String> {
    let name = name.trim().replace('\\', "/").to_lowercase();
    let name = name.trim_start_matches('/');
    if name.is_empty() {
        return None;
    }
    let folder_end = name.rfind('/').map_or(0, |at| at + 1);
    let stem = match name[folder_end..].rfind('.') {
        Some(dot) => &name[..folder_end + dot],
        None => name,
    };
    folders
        .iter()
        .flat_map(|folder| ENDINGS.map(|ending| format!("{folder}{stem}.{ending}")))
        .find(|path| files.find(path).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_lines_have_their_times() {
        let lines = read("[0][60]Good morning, a shunter.\n[67][110]One|two\r\n\n");
        assert_eq!(lines.len(), 2);
        assert_eq!((lines[0].at, lines[0].until), (0.0, 0.12 * 60.0));
        assert!((lines[1].at - 6.7).abs() < 1e-12);
        assert_eq!(lines[1].text, "One two");
        // a remark, whose times are the same, and a text without any
        assert_eq!(read("[5][5]nobody says this"), []);
        assert_eq!(read("Only words")[0].text, "Only words");
        assert_eq!(read("[1][2]"), []);
    }

    #[test]
    fn what_is_said_comes_in_its_time_and_one_after_another() {
        let folder = tempfile::tempdir().expect("a folder");
        let write = |name: &str, text: &str| {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().expect("a folder")).expect("it");
            std::fs::write(path, text).expect("a file");
        };
        write("sounds/one.ogg", "");
        write("sounds/one-pl.txt", "[0][10]first\n[20][30]second");
        write("sounds/sip/two.wav", "");
        write("sounds/sip/two-pl.txt", "[0][10]third");
        let files = crate::content::files::mount(folder.path(), None, None, false).expect("a view");
        let one = recording(&files, &["scenery/", "sounds/"], "One.wav").expect("the recording");
        assert_eq!(one, "sounds/one.ogg");
        let two = recording(&files, &["sounds/sip/"], "two").expect("the other");
        assert_eq!(recording(&files, &["sounds/"], "none.at.all"), None);
        let mut speech = Speech::default();
        assert!(speech.begin(&files, &[one, two], 10.0));
        assert_eq!(speech.take(10.0), ["first"]);
        assert_eq!(speech.take(11.9), Vec::<String>::new());
        assert_eq!(speech.take(12.1), ["second"]);
        // the second one begins as the first has spoken: 3.6 s
        assert_eq!(speech.take(13.7), ["third"]);
        assert!(!speech.begin(&files, &["sounds/none.ogg".to_owned()], 0.0));
    }

    proptest! {
        #[test]
        fn no_file_is_too_odd(text in "[\\[\\]0-9a|. \n]{0,200}") {
            for line in read(&text) {
                prop_assert!(!line.text.is_empty() && line.at <= LATEST);
            }
        }
    }
}
