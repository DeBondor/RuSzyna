// SPDX-License-Identifier: MPL-2.0
//! The mark Windows gives to files from the internet: a small stream beside the content, `Zone.Identifier`. Word opens a document with
//! it in its protected view, and the system asks before it starts such a file. Browsers mark the archive; whoever unpacks it has to
//! hand the mark on.

use std::path::Path;

use crate::content::is_of_game_alone;

/// The zones of Windows from which files are marked: the internet, and places the player has forbidden.
const MARKED: [u8; 2] = [3, 4];

/// The zone an archive came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark(u8);

impl Mark {
    /// That of an archive, if it has one.
    pub fn of(archive: &Path) -> Option<Self> {
        Self::read(&stream::read(archive)?)
    }

    fn read(stream: &[u8]) -> Option<Self> {
        let text = String::from_utf8_lossy(stream);
        let zone = text.lines().find_map(|line| {
            let (name, zone) = line.split_once('=')?;
            let is_zone = name.trim().eq_ignore_ascii_case("ZoneId");
            is_zone.then(|| zone.trim().parse().ok()).flatten()
        });
        zone.filter(|zone| MARKED.contains(zone)).map(Self)
    }

    /// Where the archive was fetched from isn't told: that is nobody's business who gets the file from the player.
    fn text(self) -> String {
        format!("[ZoneTransfer]\r\nZoneId={}\r\n", self.0)
    }

    /// Marks an unpacked file, unless only the game knows what to do with its kind: there are thousands of those. A file system
    /// without streams can't have marks, which is no reason to stop.
    pub fn put(self, file: &Path) {
        if !is_of_game_alone(file) {
            let _no_streams_here = stream::write(file, self.text().as_bytes());
        }
    }
}

#[cfg(windows)]
mod stream {
    use std::fs::File;
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};

    /// More than any mark has.
    const LIMIT: u64 = 64 << 10;

    fn beside(file: &Path) -> io::Result<PathBuf> {
        // whole, or the colon of `a:Zone.Identifier` would be that of a drive
        let mut place = std::path::absolute(file)?.into_os_string();
        place.push(":Zone.Identifier");
        Ok(place.into())
    }

    pub fn read(file: &Path) -> Option<Vec<u8>> {
        let mut content = Vec::new();
        let stream = File::open(beside(file).ok()?).ok()?;
        stream.take(LIMIT).read_to_end(&mut content).ok()?;
        Some(content)
    }

    pub fn write(file: &Path, content: &[u8]) -> io::Result<()> {
        File::create(beside(file)?)?.write_all(content)
    }
}

/// Elsewhere a colon is a letter of a name like any other, and no program looks for the mark.
#[cfg(not(windows))]
mod stream {
    use std::path::Path;

    pub fn read(_: &Path) -> Option<Vec<u8>> {
        None
    }

    pub fn write(_: &Path, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_of_the_internet_alone_are_handed_on() {
        for (stream, zone) in [
            ("[ZoneTransfer]\r\nZoneId=3\r\n", Some(3)),
            (
                "[ZoneTransfer]\r\nReferrerUrl=https://example.org/?ZoneId=0\r\nHostUrl=https://example.org/a.zip\r\nZoneId=3",
                Some(3),
            ),
            ("[ZoneTransfer]\nzoneid = 4\n", Some(4)),
            ("[ZoneTransfer]\r\nZoneId=0\r\n", None),
            ("[ZoneTransfer]\r\nZoneId=1\r\n", None),
            ("[ZoneTransfer]\r\nZoneId=300\r\n", None),
            ("", None),
            ("\0\u{1}=", None),
        ] {
            assert_eq!(Mark::read(stream.as_bytes()), zone.map(Mark), "{stream:?}");
        }
        let mark = Mark(3);
        assert_eq!(Mark::read(mark.text().as_bytes()), Some(mark));
    }

    #[test]
    fn a_place_without_streams_is_no_fault() {
        // there is no such folder, so nothing can be written nor read
        let nowhere = Path::new("no such folder").join("readme.doc");
        Mark(3).put(&nowhere);
        assert_eq!(Mark::of(&nowhere), None);
        assert!(!nowhere.exists());
    }
}
