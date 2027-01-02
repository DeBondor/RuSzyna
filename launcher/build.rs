// SPDX-License-Identifier: MPL-2.0
//! What Windows wants to know of the launcher. The main thread gets more room: GPUI lays the whole window out there by
//! functions which call each other, and Windows gives a program 1 MB unless it asks for more. And the program gets its icon,
//! as a file written here, since the resource compilers of Windows and of MinGW are not on every computer.
//!
//! GPUI brings resources as well: the manifest, without which Windows doesn't start the program. The linker of Microsoft puts files `.res` of
//! both together. The resources of an object file it may only lay beside them, where Windows doesn't find the manifest: so it was with the
//! launchers of 0.1.0 and 0.2.0 from GitHub.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    if of("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let msvc = of("CARGO_CFG_TARGET_ENV") == "msvc";
    let wish = if msvc {
        "/STACK:8388608"
    } else {
        "-Wl,--stack,8388608"
    };
    println!("cargo:rustc-link-arg-bins={wish}");
    // the processor in the header of an object file, and its kind of address counted from the start of the program
    let machine = match of("CARGO_CFG_TARGET_ARCH").as_str() {
        "x86_64" => (0x8664, 3),
        "aarch64" => (0xaa64, 2),
        _ => return,
    };
    let icon = std::fs::read("assets/icon.ico").expect("assets/icon.ico is a part of the launcher");
    let (name, content) = if msvc {
        ("icon.res", resources(&icon))
    } else {
        ("icon.o", object(&icon, machine))
    };
    let to = Path::new(&of("OUT_DIR")).join(name);
    std::fs::write(&to, content).expect("the folder for what is built can be written");
    println!("cargo:rustc-link-arg-bins={}", to.display());
}

/// The pictures of an icon, and the list of them as it stands in a program.
fn parts(icon: &[u8]) -> (Vec<&[u8]>, Vec<u8>) {
    let word = |at: usize| u16::from_le_bytes([icon[at], icon[at + 1]]);
    let long = |at: usize| u32::from_le_bytes([icon[at], icon[at + 1], icon[at + 2], icon[at + 3]]) as usize;
    let count = usize::from(word(4));
    let mut group = icon[..6].to_vec();
    let mut pictures = Vec::new();
    for number in 0..count {
        let entry = 6 + number * 16;
        // in a program the number of the picture stands where the file has its place
        group.extend(&icon[entry..entry + 12]);
        group.extend((number as u16 + 1).to_le_bytes());
        pictures.push(&icon[long(entry + 12)..][..long(entry + 8)]);
    }
    (pictures, group)
}

/// A file `.res` with the pictures of the icon (type 3) and the list of them (type 14, number 1, which GPUI looks for).
fn resources(icon: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut add = |kind: u16, number: u16, data: &[u8]| {
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(32_u32.to_le_bytes()); // the length of this head
        for id in [kind, number] {
            file.extend(0xffff_u16.to_le_bytes()); // a number and not a name
            file.extend(id.to_le_bytes());
        }
        file.extend([0; 16]);
        file.extend(data);
        file.resize(file.len().next_multiple_of(4), 0);
    };
    // such a file begins with an empty one
    add(0, 0, &[]);
    let (pictures, group) = parts(icon);
    for (number, picture) in pictures.iter().enumerate() {
        add(3, number as u16 + 1, picture);
    }
    add(14, 1, &group);
    file
}

/// An object file with the same in its section `.rsrc`.
fn object(icon: &[u8], (machine, relative): (u16, u16)) -> Vec<u8> {
    let (mut pictures, group) = parts(icon);
    let count = pictures.len();

    let folder = |section: &mut Vec<u8>, entries: &[(usize, usize, bool)]| {
        section.extend([0; 12]);
        section.extend(0_u16.to_le_bytes());
        section.extend((entries.len() as u16).to_le_bytes());
        for (id, at, is_folder) in entries {
            section.extend((*id as u32).to_le_bytes());
            section.extend((*at as u32 | u32::from(*is_folder) << 31).to_le_bytes());
        }
    };
    let long_folder = |entries: usize| 16 + entries * 8;
    // types, then the pictures and the list, then the languages of each, then where the data are, then the data
    let pictures_at = long_folder(2);
    let list_at = pictures_at + long_folder(count);
    let languages_at = list_at + long_folder(1);
    let entries_at = languages_at + (count + 1) * long_folder(1);
    let mut data_at = entries_at + (count + 1) * 16;
    let mut section = Vec::new();
    folder(&mut section, &[(3, pictures_at, true), (14, list_at, true)]);
    let language = |number: usize| languages_at + number * long_folder(1);
    let all: Vec<_> = (0..count)
        .map(|number| (number + 1, language(number), true))
        .collect();
    folder(&mut section, &all);
    folder(&mut section, &[(1, language(count), true)]);
    for number in 0..=count {
        folder(&mut section, &[(0, entries_at + number * 16, false)]);
    }
    pictures.push(&group);
    for data in &pictures {
        section.extend((data_at as u32).to_le_bytes());
        section.extend((data.len() as u32).to_le_bytes());
        section.extend([0; 8]);
        data_at += data.len().next_multiple_of(8);
    }
    for data in &pictures {
        section.extend(*data);
        section.resize(section.len().next_multiple_of(8), 0);
    }

    const HEADERS: usize = 20 + 40;
    let relocations_at = HEADERS + section.len();
    let symbols_at = relocations_at + pictures.len() * 10;
    let mut file = Vec::new();
    file.extend(machine.to_le_bytes());
    file.extend(1_u16.to_le_bytes()); // sections
    file.extend([0; 4]);
    file.extend((symbols_at as u32).to_le_bytes());
    file.extend(1_u32.to_le_bytes()); // symbols
    file.extend([0; 4]);
    file.extend(b".rsrc\0\0\0");
    file.extend([0; 8]);
    file.extend((section.len() as u32).to_le_bytes());
    file.extend((HEADERS as u32).to_le_bytes());
    file.extend((relocations_at as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((pictures.len() as u16).to_le_bytes());
    file.extend([0; 2]);
    file.extend(0x4030_0040_u32.to_le_bytes()); // data which are only read, on every fourth byte
    file.extend(&section);
    for number in 0..pictures.len() {
        // the address of each picture is known only when the program is put together
        file.extend(((entries_at + number * 16) as u32).to_le_bytes());
        file.extend(0_u32.to_le_bytes());
        file.extend(relative.to_le_bytes());
    }
    file.extend(b".rsrc\0\0\0");
    file.extend(0_u32.to_le_bytes());
    file.extend(1_u16.to_le_bytes()); // it is of the first section
    file.extend(0_u16.to_le_bytes());
    file.extend([3, 0]); // known only here
    file.extend(4_u32.to_le_bytes()); // a string table with nothing in it
    file
}
