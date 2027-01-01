// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): starter/eu07_starter.cpp
// The order of the programs comes from StarterNG (MPL-2.0): Infrastructure/Settings/ExecutableLocator.cs
//! The program of the original: which file it is, whether this computer can run it, and what its last word meant.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::text::{Message, say};

/// Files which begin as the program does and aren't one.
const NOT_PROGRAMS: [&str; 12] = [
    "ini", "log", "txt", "json", "dll", "pdb", "zip", "7z", "dmp", "xml", "md", "cfg",
];
/// The beginning of the name of a build which needs no AVX2.
const NO_AVX2: &str = "_noavx2";
/// The most of a program read to look at its imports.
const HEAD_LIMIT: u64 = 256 << 20;
/// The most libraries looked at.
const MAX_IMPORTS: usize = 1000;

/// The programs of an installation, the one to start first in front. Builds are called `eu07.exe` or
/// `eu07-x64_<day>_<commit>.exe`; the starter and the program of the first attempts at multiplayer aren't the game.
pub fn executables(root: &Path) -> Vec<PathBuf> {
    ordered(root, cfg!(windows), has_avx2())
}

fn ordered(root: &Path, windows: bool, avx2: bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut programs: Vec<(PathBuf, String)> = entries
        .flatten()
        .filter(|entry| entry.metadata().is_ok_and(|data| data.is_file()))
        .map(|entry| (entry.path(), entry.file_name().to_string_lossy().to_lowercase()))
        .filter(|(path, name)| {
            let extension = path
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase();
            let is_program = match windows {
                true => extension == "exe",
                // a build may have a name with a point in it
                false => !NOT_PROGRAMS.contains(&extension.as_str()),
            };
            name.starts_with("eu07")
                && is_program
                && !name.contains("starter")
                && !name.contains("multiplayer")
        })
        .collect();
    let stem = |name: &str| name.strip_suffix(".exe").unwrap_or(name).to_owned();
    programs.sort_by_key(|(_, name)| {
        let stem = stem(name);
        // the slower build only where the other one can't run; then the plain name; then the newest day, which stands at
        // the same place in the names; a name longer than the others is an experiment
        let day = stem
            .split('_')
            .find_map(crate::date::Date::parse)
            .map_or(0, |day| -day.days());
        (
            stem.contains(NO_AVX2) == avx2,
            stem.replace(NO_AVX2, "") != "eu07",
            day,
            stem.len(),
            stem,
        )
    });
    programs.into_iter().map(|(path, _)| path).collect()
}

/// Whether the processor knows AVX2, which the usual builds of the original need.
pub fn has_avx2() -> bool {
    #[cfg(any(target_arch = "x86_64", target_arch = "x86"))]
    {
        std::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "x86")))]
    {
        false
    }
}

/// What a program file is made for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Portable {
    /// 64 bits for the processors of PCs.
    x64: bool,
    /// The libraries it can't start without, in small letters.
    imports: Vec<String>,
}

/// Reads the head of a program for Windows. `None` when it isn't one.
fn read_portable(bytes: &[u8]) -> Option<Portable> {
    let u16_at = |at: usize| {
        Some(u16::from_le_bytes(
            bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
        ))
    };
    let u32_at = |at: usize| {
        Some(u32::from_le_bytes(
            bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    if bytes.get(..2)? != b"MZ" {
        return None;
    }
    let head = u32_at(0x3c)? as usize;
    if bytes.get(head..head.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let machine = u16_at(head + 4)?;
    let sections = usize::from(u16_at(head + 6)?);
    let optional = head + 24;
    let table = optional + usize::from(u16_at(head + 20)?);
    let wide = u16_at(optional)? == 0x20b;
    let mut portable = Portable {
        x64: machine == 0x8664,
        imports: Vec::new(),
    };
    let directory = optional + if wide { 112 } else { 96 } + 8;
    // an address in memory as a place in the file
    let place = |address: u32| {
        (0..sections).find_map(|number| {
            let section = table + 40 * number;
            let (size, start) = (u32_at(section + 8)?, u32_at(section + 12)?);
            let (raw_size, raw) = (u32_at(section + 16)?, u32_at(section + 20)?);
            let within = address.checked_sub(start)?;
            (within < size.max(raw_size)).then(|| raw.checked_add(within).map(|place| place as usize))?
        })
    };
    let Some(mut entry) = u32_at(directory).filter(|address| *address != 0).and_then(place) else {
        return Some(portable);
    };
    while portable.imports.len() < MAX_IMPORTS {
        let Some(name) = u32_at(entry + 12).filter(|name| *name != 0).and_then(place) else {
            break;
        };
        let name = bytes.get(name..)?.iter().take(260).take_while(|byte| **byte != 0);
        portable
            .imports
            .push(name.map(|byte| char::from(byte.to_ascii_lowercase())).collect());
        entry += 20;
    }
    Some(portable)
}

/// Whether `bytes` start with a Mach-O single-architecture or universal binary header.
fn is_mach_o(bytes: &[u8]) -> bool {
    matches!(
        bytes.get(..4),
        Some(
            b"\xCF\xFA\xED\xFE" // 64-bit little-endian (Apple silicon, x86_64)
            | b"\xFE\xED\xFA\xCF" // 64-bit big-endian
            | b"\xCE\xFA\xED\xFE" // 32-bit little-endian
            | b"\xCA\xFE\xBA\xBE" // universal (fat) binary
            | b"\xBE\xBA\xFE\xCA" // universal (fat) byte-swapped
        )
    )
}

/// The libraries of the Visual C++ runtime, which the installer of Microsoft brings.
const RUNTIME: [&str; 6] = [
    "msvcp140.dll",
    "msvcp140_1.dll",
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "concrt140.dll",
    "ucrtbase.dll",
];

/// Why this computer can't start a program, as far as it can be told without starting it. Nothing when all looks well.
pub fn preflight(program: &Path) -> Vec<Message> {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(program).and_then(|file| file.take(HEAD_LIMIT).read_to_end(&mut bytes));
    if let Err(error) = read {
        return vec![say!("error.io", path = program.display(), reason = error)];
    }
    let name = program
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut problems = Vec::new();
    match read_portable(&bytes) {
        Some(portable) if cfg!(windows) => {
            if !portable.x64 && cfg!(target_arch = "aarch64") {
                problems.push(say!("classic.other_processor", file = &name));
            }
            let folder = program.parent().unwrap_or(Path::new("."));
            let system = std::env::var_os("SystemRoot").map(|root| PathBuf::from(root).join("System32"));
            let missing: Vec<&str> = portable
                .imports
                .iter()
                .map(String::as_str)
                .filter(|library| RUNTIME.contains(library))
                .filter(|library| {
                    !folder.join(library).is_file()
                        && system
                            .as_ref()
                            .is_some_and(|system| !system.join(library).is_file())
                })
                .collect();
            if !missing.is_empty() {
                problems.push(say!("classic.no_runtime", files = missing.join(", ")));
            }
        }
        Some(_) => {}
        None if cfg!(windows)
            || (cfg!(target_os = "macos") && !is_mach_o(&bytes))
            || (!cfg!(target_os = "macos") && !bytes.starts_with(b"\x7fELF")) =>
        {
            problems.push(say!("classic.not_a_program", file = &name));
        }
        None => {}
    }
    if cfg!(any(target_arch = "x86_64", target_arch = "x86"))
        && !has_avx2()
        && !name.to_lowercase().contains(NO_AVX2)
    {
        problems.push(say!("classic.no_avx2"));
    }
    problems
}

/// What the code a program ended with says. `None` for one which ended well or was closed on purpose.
pub fn explain_exit(code: i32) -> Option<Message> {
    let status = code as u32;
    let hexadecimal = || format!("0x{status:08X}");
    Some(match status {
        // closed with Ctrl+C or together with its console
        0 | 0xC000_013A | 130 | 143 => return None,
        0xC000_0135 => say!("exit.library_missing"),
        0xC000_0139 => say!("exit.library_too_old"),
        0xC000_007B => say!("exit.library_wrong"),
        0xC000_0142 => say!("exit.library_failed"),
        0xC000_001D | 132 => say!("exit.instruction"),
        0xC000_0409 => say!("exit.check_failed", code = hexadecimal()),
        0xC000_0005 | 139 => say!("exit.memory", code = hexadecimal()),
        0xC000_00FD => say!("exit.stack"),
        0xC000_0374 => say!("exit.heap"),
        137 => say!("exit.killed"),
        0xC000_0000..=0xCFFF_FFFF => say!("exit.crash", code = hexadecimal()),
        134..=136 => say!("exit.crash", code = code),
        _ => say!("exit.code", code = code),
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use proptest::prelude::*;

    use super::*;

    fn names(root: &Path, windows: bool, avx2: bool) -> Vec<String> {
        let programs = ordered(root, windows, avx2);
        programs
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn which_program_is_started() {
        let folder = tempfile::tempdir().unwrap();
        for name in [
            "eu07-x64_2026-12-20_d289d952a.exe",
            "eu07-x64_2026-11-02_aaaaaaaaa.exe",
            "eu07-x64_noavx2_2026-12-20_d289d952a.exe",
            "eu07_starter.exe",
            "eu07-multiplayer.exe",
            "eu07.ini",
            "Rainsted.exe",
        ] {
            fs::write(folder.path().join(name), "").unwrap();
        }
        let with = names(folder.path(), true, true);
        assert_eq!(with[0], "eu07-x64_2026-12-20_d289d952a.exe");
        assert_eq!(with.len(), 3);
        assert!(with[2].contains("noavx2"));
        assert!(names(folder.path(), true, false)[0].contains("noavx2"));
        fs::write(folder.path().join("EU07.EXE"), "").unwrap();
        assert_eq!(names(folder.path(), true, true)[0], "EU07.EXE");
        fs::write(folder.path().join("eu07"), "").unwrap();
        assert!(names(folder.path(), false, true).contains(&"eu07".to_owned()));
    }

    /// A program with one section and the given imports.
    fn program(imports: &[&str]) -> Vec<u8> {
        let mut bytes = vec![0; 0x200];
        bytes[..2].copy_from_slice(b"MZ");
        bytes[0x3c] = 0x80;
        bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
        bytes[0x84..0x86].copy_from_slice(&0x8664_u16.to_le_bytes());
        bytes[0x86] = 1;
        bytes[0x94] = 0xf0;
        bytes[0x98..0x9a].copy_from_slice(&0x20b_u16.to_le_bytes());
        // the second directory: imports at 0x1000
        bytes[0x98 + 120..0x98 + 124].copy_from_slice(&0x1000_u32.to_le_bytes());
        let section = 0x98 + 0xf0;
        for (at, value) in [(8, 0x1000_u32), (12, 0x1000), (16, 0x1000), (20, 0x200)] {
            bytes[section + at..section + at + 4].copy_from_slice(&value.to_le_bytes());
        }
        let mut names = Vec::new();
        let mut entries = Vec::new();
        for name in imports {
            let address = 0x1000 + 20 * (imports.len() as u32 + 1) + names.len() as u32;
            entries.extend([0; 12]);
            entries.extend(address.to_le_bytes());
            entries.extend([0; 4]);
            names.extend(name.as_bytes());
            names.push(0);
        }
        entries.extend([0; 20]);
        [bytes, entries, names].concat()
    }

    #[test]
    fn heads_of_programs() {
        let bytes = program(&["KERNEL32.dll", "MSVCP140.dll"]);
        let head = read_portable(&bytes).unwrap();
        assert!(head.x64);
        assert_eq!(head.imports, ["kernel32.dll", "msvcp140.dll"]);
        assert_eq!(read_portable(b"\x7fELF"), None);
        assert!(is_mach_o(b"\xCF\xFA\xED\xFE\x0C\x00\x00\x01"));
        assert!(is_mach_o(b"\xCA\xFE\xBA\xBE\x00\x00\x00\x02"));
        assert!(!is_mach_o(b"\x7fELF"));
        assert!(!is_mach_o(b"MZ"));
        // cut anywhere, it is read as far as it goes
        for end in 0..bytes.len() {
            read_portable(&bytes[..end]);
        }
    }

    #[test]
    fn codes_of_the_end() {
        assert_eq!(explain_exit(0), None);
        assert_eq!(explain_exit(0xC000_013A_u32 as i32), None);
        let key = |code: u32| explain_exit(code as i32).unwrap().key;
        assert_eq!(key(0xC000_0135), "exit.library_missing");
        assert_eq!(key(0xC000_001D), "exit.instruction");
        assert_eq!(key(1), "exit.code");
        let other = explain_exit(0xC000_0FFF_u32 as i32).unwrap();
        assert!(other.en.contains("0xC0000FFF"), "{other}");
    }

    proptest! {
        #[test]
        fn anything_can_be_looked_at(noise in proptest::collection::vec((0usize..0x260, any::<u8>()), 0..40)) {
            let mut bytes = program(&["a.dll", "b.dll"]);
            for (at, byte) in noise {
                if let Some(place) = bytes.get_mut(at) {
                    *place = byte;
                }
            }
            read_portable(&bytes);
        }
    }
}
