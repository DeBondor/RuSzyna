// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldlogiccache.cpp
//! What tells whether a package is up to date: hashes and stamps of the files it was made from.

use std::time::SystemTime;

use memchr::memmem;

/// The value of a stamp of a file which wasn't there.
const MISSING: u64 = u64::MAX;

/// FNV-1a with 64 bits.
#[derive(Clone, Copy, Debug)]
pub(super) struct Fnv(pub u64);

impl Default for Fnv {
    fn default() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }
}

impl Fnv {
    pub fn bytes(mut self, bytes: &[u8]) -> Self {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01B3);
        }
        self
    }

    pub fn number(self, value: u64) -> Self {
        self.bytes(&value.to_le_bytes())
    }

    /// A text with each `\r\n` as `\n`, so that a file is the same whatever system it was checked out on.
    fn text(self, text: &[u8]) -> Self {
        let mut hash = self;
        let mut from = 0;
        for at in memmem::find_iter(text, b"\r\n") {
            hash = hash.bytes(&text[from..at]);
            from = at + 1;
        }
        hash.bytes(&text[from..])
    }

    fn sized(self, text: &str) -> Self {
        self.bytes(text.as_bytes()).number(text.len() as u64)
    }
}

/// What a package remembers of a file it was made from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stamp {
    /// In bytes.
    pub size: u64,
    /// Of the last change, see [`file_time`].
    pub time: u64,
    /// The hash of the text, with either kind of line ends.
    pub content: u64,
}

impl Stamp {
    /// The stamp of a file with these bytes.
    pub fn of(bytes: &[u8], time: u64) -> Self {
        Self {
            size: bytes.len() as u64,
            time,
            content: Fnv::default().text(bytes).0,
        }
    }

    /// The file wasn't there when the package was made.
    pub fn is_missing(&self) -> bool {
        self.size == MISSING
    }

    /// Whether it is the stamp of these bytes, whenever they were written. Line ends don't matter.
    pub fn is_of(&self, bytes: &[u8]) -> bool {
        // the stamps of the first packages are of the bytes as they are
        Fnv::default().text(bytes).0 == self.content
            || (self.size == bytes.len() as u64 && Fnv::default().bytes(bytes).0 == self.content)
    }
}

/// The time of a file as the stamps have it: 100 ns since the year 1601, as Windows counts.
pub fn file_time(time: SystemTime) -> u64 {
    const TO_1970: i128 = 116_444_736_000_000_000;
    let ticks = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => TO_1970 + (after.as_nanos() / 100) as i128,
        Err(before) => TO_1970 - (before.duration().as_nanos() / 100) as i128,
    };
    u64::try_from(ticks).unwrap_or(0)
}

/// The hash of all the sources: the names and the stamps of the files, and the settings they were read with. Packages are
/// always made with the default settings, with the overhead line and without anything of the planet.
pub(super) fn source_hash(files: &[String], stamps: &[Stamp]) -> u64 {
    let missing = Stamp {
        size: MISSING,
        time: MISSING,
        content: MISSING,
    };
    let mut hash = Fnv::default().bytes(b"eu07 logic cache 2");
    for (index, name) in files.iter().enumerate().filter(|(_, name)| !name.is_empty()) {
        let stamp = stamps.get(index).unwrap_or(&missing);
        hash = hash.sized(name).number(stamp.size).number(stamp.content);
    }
    let [overhead_line, terrain, file_terrain, planet] = [1, 0, 0, 0];
    for setting in [overhead_line, terrain, file_terrain, planet] {
        hash = hash.number(setting);
    }
    // the text put ahead of the scenario, and the trainsets changed in it: none
    hash.sized("").sized("").0
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn hashes_are_those_of_fnv_1a() {
        let hash = |text: &str| Fnv::default().bytes(text.as_bytes()).0;
        assert_eq!(hash(""), 0xCBF2_9CE4_8422_2325);
        assert_eq!(hash("a"), 0xAF63_DC4C_8601_EC8C);
        assert_eq!(hash("foobar"), 0x8594_4171_F739_67E8);
        assert_eq!(Fnv::default().number(0x0061).0, hash("a\0\0\0\0\0\0\0"));
    }

    #[test]
    fn line_ends_do_not_change_a_text() {
        let stamp = Stamp::of(b"one\ntwo\r three\r", 5);
        assert!(stamp.is_of(b"one\r\ntwo\r three\r"));
        assert!(!stamp.is_of(b"one\r\ntwo\r\n three\r"));
        let old = Stamp {
            content: Fnv::default().bytes(b"one\r\n").0,
            ..Stamp::of(b"one\r\n", 5)
        };
        assert!(old.is_of(b"one\r\n") && !old.is_of(b"one\n"));
    }

    #[test]
    fn times_are_counted_as_windows_does() {
        assert_eq!(file_time(SystemTime::UNIX_EPOCH), 116_444_736_000_000_000);
        let later = SystemTime::UNIX_EPOCH + Duration::from_micros(3);
        assert_eq!(file_time(later), 116_444_736_000_000_030);
        let earlier = SystemTime::UNIX_EPOCH - Duration::from_micros(3);
        assert_eq!(file_time(earlier), 116_444_735_999_999_970);
    }
}
