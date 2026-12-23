// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/hardwareinfo.cpp, utilities/hardwareinfo.h
//! What a graphics card is, told from its maker and its name.

use serde::{Deserialize, Serialize};

/// NVIDIA.
const NVIDIA: u32 = 0x10de;
/// AMD.
const AMD: u32 = 0x1002;
/// The number of AMD's processors, which some of their graphics show.
const AMD_CPU: u32 = 0x1022;
/// Intel.
const INTEL: u32 = 0x8086;

/// What a graphics card is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    /// Can't be told from the name; never taken for either of the other two.
    #[default]
    Unknown,
    /// A part of the processor, which shares the memory of the computer.
    Integrated,
    /// A card or a chip with a memory of its own.
    Discrete,
    /// Drawn by the processor.
    Software,
}

/// What a card is by the names the makers give their chips. When in doubt it is unknown.
pub(super) fn classify(vendor: u32, name: &str) -> CardKind {
    if is_software(name) {
        return CardKind::Software;
    }
    let words = words(name);
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match vendor {
        // since the nForce days they are all cards or chips with a memory of their own
        NVIDIA => CardKind::Discrete,
        INTEL => classify_intel(&words),
        AMD | AMD_CPU => classify_amd(&words),
        _ => CardKind::Unknown,
    }
}

/// Where the maker has its drivers.
pub(super) fn driver_page(vendor: u32) -> Option<&'static str> {
    match vendor {
        NVIDIA => Some("https://www.nvidia.com/drivers"),
        INTEL => Some("https://www.intel.com/content/www/us/en/download-center/home.html"),
        AMD | AMD_CPU => Some("https://www.amd.com/support"),
        _ => None,
    }
}

fn is_software(name: &str) -> bool {
    let name = name.to_lowercase();
    let names = [
        "llvmpipe",
        "softpipe",
        "swiftshader",
        "gdi generic",
        "software rasterizer",
        "basic render driver",
        "basic display",
    ];
    names.iter().any(|known| name.contains(known))
}

/// In small letters, without the marks (TM) and (R) and without what follows them in brackets: Mesa adds the driver and the
/// chip there, as `AMD Radeon Graphics (radeonsi, renoir, LLVM 15.0.7)`.
fn words(name: &str) -> Vec<String> {
    let name = name.to_lowercase().replace("(tm)", "").replace("(r)", "");
    let name = name.split('(').next().unwrap_or_default();
    let parts = name.split(|letter: char| !letter.is_ascii_alphanumeric());
    parts.filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn classify_intel(words: &[&str]) -> CardKind {
    // Iris Xe MAX is a card for laptops
    if words.windows(3).any(|three| three == ["iris", "xe", "max"]) {
        return CardKind::Discrete;
    }
    // the Arc cards have a letter and a number (A310, A770, B580) or are the Pro ones. A part of the processor are
    // "Arc Graphics" (Meteor Lake), "Arc 140V" (Lunar Lake) and "Arc B370", "Arc B390" (Panther Lake)
    for pair in words.windows(2) {
        let [name, model] = pair else {
            continue;
        };
        if *name != "arc" {
            continue;
        }
        let mut letters = model.chars();
        let (first, second) = (letters.next(), letters.next());
        if *model == "pro" {
            return CardKind::Discrete;
        }
        if model.starts_with("b3") {
            return CardKind::Integrated;
        }
        if first.is_some_and(|letter| letter.is_ascii_alphabetic())
            && second.is_some_and(|digit| digit.is_ascii_digit())
        {
            return CardKind::Discrete;
        }
    }
    CardKind::Integrated
}

fn classify_amd(words: &[&str]) -> CardKind {
    let is_graphics = words.last() == Some(&"graphics");
    // Raven Ridge and Picasso: "Radeon RX Vega 11 Graphics". The cards have no "Graphics" ("Radeon RX Vega 56"), and the
    // chip of Kaby Lake G with its own memory has a letter ("Radeon RX Vega M GH Graphics")
    let is_number = |word: &str| word.bytes().all(|digit| digit.is_ascii_digit());
    let vega = words
        .windows(3)
        .any(|three| matches!(three, ["rx", "vega", number] if is_number(number)));
    if is_graphics && vega {
        return CardKind::Integrated;
    }
    let of_a_card = |word: &&str| ["rx", "firepro", "instinct"].contains(word);
    if words.iter().any(of_a_card)
        || words
            .windows(2)
            .any(|two| two == ["radeon", "pro"] || two == ["radeon", "vii"])
    {
        return CardKind::Discrete;
    }
    // both cards and parts of processors were called Radeon HD or R7
    if is_graphics {
        CardKind::Integrated
    } else {
        CardKind::Unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// tests/unit/test_hardware_info.cpp
    #[test]
    fn names_of_real_cards() {
        use CardKind::{Discrete, Integrated, Software, Unknown};
        let cards = [
            (NVIDIA, "NVIDIA GeForce RTX 3060", Discrete),
            (NVIDIA, "NVIDIA GeForce MX150", Discrete),
            (NVIDIA, "NVIDIA RTX A2000 Laptop GPU", Discrete),
            (INTEL, "Intel(R) UHD Graphics 630", Integrated),
            (INTEL, "Intel(R) HD Graphics 4600", Integrated),
            (INTEL, "Intel(R) Iris(R) Xe Graphics", Integrated),
            (INTEL, "Intel(R) Arc(TM) Graphics", Integrated),
            (INTEL, "Intel(R) Arc(TM) 140V GPU (16GB)", Integrated),
            (INTEL, "Intel(R) Arc(TM) B390 GPU", Integrated),
            (INTEL, "Intel(R) Arc(TM) B370 GPU", Integrated),
            (INTEL, "Intel(R) Arc(TM) A310 Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) A380 Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) A370M Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) B570 Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) A770 Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) B580 Graphics", Discrete),
            (INTEL, "Intel(R) Arc(TM) Pro A60 Graphics", Discrete),
            (INTEL, "Intel(R) Iris(R) Xe MAX Graphics", Discrete),
            (INTEL, "Mesa Intel(R) Arc(tm) A770 Graphics (DG2)", Discrete),
            (AMD, "AMD Radeon RX 6600", Discrete),
            (AMD, "Radeon RX 580 Series", Discrete),
            (AMD, "AMD Radeon Pro W6600", Discrete),
            (AMD, "AMD Radeon VII", Discrete),
            (AMD, "AMD FirePro W5100", Discrete),
            (AMD, "AMD Radeon(TM) Graphics", Integrated),
            (AMD, "AMD Radeon(TM) Vega 8 Graphics", Integrated),
            (AMD, "AMD Radeon 780M Graphics", Integrated),
            (AMD, "AMD Radeon(TM) R7 Graphics", Integrated),
            (AMD, "AMD Radeon(TM) RX Vega 11 Graphics", Integrated),
            (AMD, "AMD Radeon(TM) RX Vega 10 Graphics", Integrated),
            (
                AMD,
                "AMD Radeon Graphics (radeonsi, renoir, LLVM 15.0.7, DRM 3.49)",
                Integrated,
            ),
            (AMD, "Radeon RX Vega", Discrete),
            (AMD, "AMD Radeon RX Vega 56", Discrete),
            (AMD, "Radeon RX Vega M GH Graphics", Discrete),
            (AMD, "AMD Radeon R7 370", Unknown),
            (AMD, "AMD Radeon HD 7850", Unknown),
            (AMD_CPU, "AMD Radeon(TM) Graphics", Integrated),
            (0x15ad, "VMware SVGA 3D", Unknown),
            (0x5143, "Qualcomm(R) Adreno(TM) X1-85 GPU", Unknown),
            (0x1414, "Microsoft Basic Render Driver", Software),
            (0, "llvmpipe (LLVM 15.0.7, 256 bits)", Software),
            (INTEL, "", Integrated),
        ];
        for (vendor, name, kind) in cards {
            assert_eq!(classify(vendor, name), kind, "{name}");
        }
    }
}
