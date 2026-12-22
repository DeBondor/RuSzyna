// SPDX-License-Identifier: MPL-2.0

/// What an archive may ask for. The defaults let an archive of the whole game through (89 thousand files, 125 GB) and
/// little more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most files and folders.
    pub files: usize,
    /// The size of all the files unpacked, in bytes.
    pub total_size: u64,
    /// The size of one file, in bytes. The largest terrains have a few gigabytes.
    pub file_size: u64,
    /// How many times larger than the archive its files may be. Real add-ons are 2 to 20 times larger, a bomb thousands.
    pub ratio: u64,
    /// An archive which unpacks to no more than this is no bomb whatever its ratio, in bytes.
    pub ratio_free: u64,
    /// The memory for unpacking, in bytes: the size of the dictionary of a 7z.
    pub memory: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: 300_000,
            total_size: 200 << 30,
            file_size: 16 << 30,
            ratio: 150,
            ratio_free: 256 << 20,
            memory: 1200 << 20,
        }
    }
}
