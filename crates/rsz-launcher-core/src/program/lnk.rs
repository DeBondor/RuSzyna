// SPDX-License-Identifier: MPL-2.0
//! A shortcut of Windows, written byte by byte after "[MS-SHLLINK]: Shell Link Binary File Format" of Microsoft. The system's own way of
//! making one is a COM object, which can't be called without `unsafe`.

/// What a shortcut leads to.
pub(super) struct Shortcut<'s> {
    /// The program, a whole path with a drive.
    pub target: &'s str,
    /// The folder it begins in.
    pub folder: &'s str,
    /// What is said when the pointer rests on it.
    pub about: &'s str,
}

const HAS_ID_LIST: u32 = 1;
const HAS_LINK_INFO: u32 = 1 << 1;
const HAS_NAME: u32 = 1 << 2;
const HAS_WORKING_DIR: u32 = 1 << 4;
const HAS_ICON: u32 = 1 << 6;
const IS_UNICODE: u32 = 1 << 7;
const HAS_EXP_STRING: u32 = 1 << 9;

fn wide(text: &str) -> impl Iterator<Item = u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes)
}

/// An item of the list of the shell, with its size before it.
fn item(content: &[u8]) -> Vec<u8> {
    let size = u16::try_from(content.len() + 2).unwrap_or(u16::MAX);
    [&size.to_le_bytes()[..], content].concat()
}

/// The way from "This PC" to the target, as the shell counts it. The names are in UTF-16.
fn id_list(target: &str) -> Vec<u8> {
    const COMPUTER: [u8; 18] = [
        0x1f, 0x50, 0xe0, 0x4f, 0xd0, 0x20, 0xea, 0x3a, 0x69, 0x10, 0xa2, 0xd8, 0x08, 0x00, 0x2b, 0x30, 0x30,
        0x9d,
    ];
    let mut list = item(&COMPUTER);
    let mut parts = target.split('\\').peekable();
    if let Some(drive) = parts.next() {
        let mut content = vec![0x2f];
        content.extend(format!("{drive}\\").bytes());
        content.resize(23, 0);
        list.extend(item(&content));
    }
    while let Some(part) = parts.next() {
        // 0x35 a folder, 0x36 a file, both with a name in UTF-16
        let (kind, attributes) = if parts.peek().is_some() {
            (0x35, 0x10_u16)
        } else {
            (0x36, 0x20)
        };
        let mut content = vec![kind, 0];
        // no size and no time: the shell looks at the file itself
        content.extend([0; 8]);
        content.extend(attributes.to_le_bytes());
        content.extend(wide(part));
        content.extend([0, 0]);
        list.extend(item(&content));
    }
    list.extend([0, 0]);
    list
}

/// Where the target is on a disk of this computer. The path is there twice, the second time in UTF-16.
fn link_info(target: &str) -> Vec<u8> {
    const HEAD: u32 = 0x24;
    // a fixed disk without a number and without a name
    let volume = [0x11_u32, 3, 0, 0x10].map(u32::to_le_bytes).concat();
    let volume = [&volume[..], &[0]].concat();
    let simple: Vec<u8> = (target
        .chars()
        .map(|letter| if letter.is_ascii() { letter as u8 } else { b'?' }))
    .chain([0])
    .collect();
    let at = |lengths: &[usize]| HEAD + lengths.iter().sum::<usize>() as u32;
    let path = at(&[volume.len()]);
    let suffix = at(&[volume.len(), simple.len()]) - 1;
    let wide_path = suffix + 1;
    let unicode: Vec<u8> = wide(target).chain([0, 0]).collect();
    // the suffix is the empty text at the end of the path, in both ways of writing
    let wide_suffix = wide_path + unicode.len() as u32 - 2;
    let size = wide_path + unicode.len() as u32;
    let mut info = [size, HEAD, 1, HEAD, path, 0, suffix, wide_path, wide_suffix]
        .map(u32::to_le_bytes)
        .concat();
    info.extend(volume);
    info.extend(simple);
    info.extend(unicode);
    info
}

fn string(text: &str) -> Vec<u8> {
    let length = u16::try_from(text.encode_utf16().count()).unwrap_or(u16::MAX);
    length.to_le_bytes().into_iter().chain(wide(text)).collect()
}

/// The path once more, for a system which finds nothing by the rest: 260 letters in both ways of writing.
fn environment(target: &str) -> Vec<u8> {
    let mut block = [0x314_u32, 0xa000_0001].map(u32::to_le_bytes).concat();
    let mut simple: Vec<u8> = target
        .chars()
        .map(|letter| if letter.is_ascii() { letter as u8 } else { b'?' })
        .collect();
    simple.resize(260, 0);
    let mut unicode: Vec<u8> = wide(target).collect();
    unicode.resize(520, 0);
    block.extend(simple);
    block.extend(unicode);
    block
}

impl Shortcut<'_> {
    /// The content of the `.lnk`.
    pub fn bytes(&self) -> Vec<u8> {
        const CLASS: [u8; 16] = [0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
        const SHOW_NORMAL: u32 = 1;
        // the block with the path takes 259 letters and a zero
        let short = self.target.encode_utf16().count() < 260;
        let mut flags = HAS_ID_LIST | HAS_LINK_INFO | HAS_NAME | HAS_WORKING_DIR | HAS_ICON | IS_UNICODE;
        if short {
            flags |= HAS_EXP_STRING;
        }
        let mut bytes = 0x4c_u32.to_le_bytes().to_vec();
        bytes.extend(CLASS);
        bytes.extend(flags.to_le_bytes());
        bytes.extend(0x20_u32.to_le_bytes()); // an ordinary file
        bytes.extend([0; 24]); // times
        bytes.extend([0; 8]); // its size, and the number of the icon
        bytes.extend(SHOW_NORMAL.to_le_bytes());
        bytes.extend([0; 12]); // no key, and room which is kept free
        let list = id_list(self.target);
        bytes.extend(u16::try_from(list.len()).unwrap_or(u16::MAX).to_le_bytes());
        bytes.extend(list);
        bytes.extend(link_info(self.target));
        for text in [self.about, self.folder, self.target] {
            bytes.extend(string(text));
        }
        if short {
            bytes.extend(environment(self.target));
        }
        bytes.extend([0; 4]);
        bytes
    }
}

/// The path a shortcut leads to, read from the part in UTF-16. Enough to know our own again.
pub(super) fn target_of(bytes: &[u8]) -> Option<String> {
    let number = |at: usize, size: usize| -> Option<usize> {
        let part = bytes.get(at..at.checked_add(size)?)?;
        Some(
            part.iter()
                .rev()
                .fold(0, |sum, byte| sum << 8 | usize::from(*byte)),
        )
    };
    if number(0, 4)? != 0x4c || number(20, 4)? & 3 != 3 {
        return None;
    }
    let info = 78 + number(76, 2)?;
    if number(info + 4, 4)? < 0x24 {
        return None;
    }
    let path = info.checked_add(number(info + 28, 4)?)?;
    let letters = bytes.get(path..)?.as_chunks::<2>().0;
    let letters: Vec<u16> = letters
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .take_while(|letter| *letter != 0)
        .collect();
    String::from_utf16(&letters).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: &str = r"C:\Users\Łoś Jan\AppData\Local\Programs\RuSzyna\ruszyna-launcher.exe";

    #[test]
    fn a_shortcut_knows_its_target() {
        let made = Shortcut {
            target: TARGET,
            folder: r"C:\Users\Łoś Jan\AppData\Local\Programs\RuSzyna",
            about: "RuSzyna",
        };
        let bytes = made.bytes();
        assert_eq!(target_of(&bytes).as_deref(), Some(TARGET));
        // the header has a size which is written in it, and the last block is empty
        assert_eq!(&bytes[..4], [0x4c, 0, 0, 0]);
        assert_eq!(&bytes[bytes.len() - 4..], [0; 4]);
        assert_eq!(target_of(&bytes[..90]), None);
        assert_eq!(target_of(b"text"), None);
    }

    proptest::proptest! {
        #[test]
        fn garbage_does_no_harm(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..300)) {
            let _ = target_of(&bytes);
            let mut made = Shortcut { target: TARGET, folder: "", about: "" }.bytes();
            for (place, byte) in bytes.iter().enumerate() {
                if let Some(at) = made.get_mut(20 + place * 3) {
                    *at = *byte;
                }
            }
            let _ = target_of(&made);
        }
    }
}
