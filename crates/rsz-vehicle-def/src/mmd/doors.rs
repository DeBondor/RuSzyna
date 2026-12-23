// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/doorwings.h
//! `animdoor:`, a door wing which moves in its own way:
//! `animdoor: <number> { type: <Shift|Rotate|Fold|Plug> range: <m or deg> rangeout: <m> }`, with any of the keys left out.

use rsz_text::{Breaks, Case, Reader, Severity};

use crate::fiz::{DoorKind, Doors};
use crate::macros::{Words, data};

data! {
    /// How one door wing moves, in place of what the `.fiz` says for all of them. It follows the door of its side.
    pub struct DoorWing {
        /// Its number: 1 is the first one. The odd ones are on the left, the even ones on the right.
        pub number: i32,
        /// How it moves.
        pub kind: DoorKind,
        /// How far it slides [m] or turns [deg].
        pub range: f32,
        /// How far a plug door moves out [m].
        pub range_out: f32,
    }
}

/// Reads the entry after its keyword, over what the `.fiz` says. An entry without its `}` ends before the first token which
/// can't belong to it, so that the entries after it are read as ever.
pub(super) fn read(reader: &mut Reader, doors: &Doors, wings: i32) -> Result<DoorWing, String> {
    let mut wing = DoorWing {
        number: 0,
        kind: doors.kind,
        range: doors.range,
        range_out: doors.range_out,
    };
    wing.number = reader.read("the number of the door wing").unwrap_or_default();
    if next(reader).as_deref() != Some("{") {
        return Err("no { after the wing number".to_owned());
    }
    let mut entries = Vec::new();
    loop {
        let Some(key) = next(reader) else {
            return Err("no } after the keys".to_owned());
        };
        if key == "}" {
            break;
        }
        let lower = key.to_ascii_lowercase();
        if !matches!(lower.as_str(), "type:" | "range:" | "rangeout:") {
            reader.put_back();
            return Err(format!("no }} after the keys, \"{key}\" is none of them"));
        }
        match next(reader).as_deref() {
            None => return Err("no } after the keys".to_owned()),
            Some("endmodels") => {
                reader.put_back();
                return Err("no } after the keys, \"endmodels\" is none of them".to_owned());
            }
            Some("}") => {
                entries.push((lower, None));
                break;
            }
            Some(value) => entries.push((lower, Some(value.to_owned()))),
        }
    }
    for (key, value) in entries {
        let value = value.ok_or_else(|| format!("no value for \"{key}\""))?;
        if key == "type:" {
            wing.kind = kind(&value).ok_or_else(|| format!("unknown door type \"{value}\""))?;
            continue;
        }
        let number = value.parse::<f32>().ok().filter(|number| number.is_finite());
        let number = number.ok_or_else(|| format!("bad number \"{value}\" for \"{key}\""))?;
        *(if key == "range:" {
            &mut wing.range
        } else {
            &mut wing.range_out
        }) = number;
    }
    if wing.number < 1 || wing.number > wings {
        return Err(format!("no door wing {} among the door animations", wing.number));
    }
    Ok(wing)
}

/// The kind named as `DoorOpenMethod` of the `.fiz`, in any case.
fn kind(name: &str) -> Option<DoorKind> {
    DoorKind::WORDS
        .iter()
        .find(|(word, _)| word.eq_ignore_ascii_case(name))
        .map(|(_, kind)| *kind)
}

fn next(reader: &mut Reader) -> Option<String> {
    reader
        .token_with(&Breaks::WORDS, Case::Kept)
        .map(|token| token.text.to_owned())
}

/// Reads the entry and keeps it; a later one for the same wing takes the place of the earlier one.
pub(super) fn read_into(reader: &mut Reader, doors: &Doors, count: i32, wings: &mut Vec<DoorWing>) {
    match read(reader, doors, count) {
        Ok(wing) => match wings.iter_mut().find(|known| known.number == wing.number) {
            Some(known) => *known = wing,
            None => wings.push(wing),
        },
        Err(fault) => reader.report(Severity::Error, format!("animdoor: {fault}")),
    }
}

#[cfg(test)]
mod tests {
    use rsz_text::{Diagnostics, NoFiles};

    use super::*;

    /// The entry read over folding doors which turn by 80 degrees, and what follows it.
    fn read_entry(text: &str) -> (Result<DoorWing, String>, Vec<String>) {
        let doors = Doors {
            kind: DoorKind::Fold,
            range: 80.0,
            ..Doors::default()
        };
        let diagnostics = Diagnostics::default();
        let mut reader = Reader::from_text(&NoFiles, "", "doors.mmd", text, &diagnostics);
        let wing = read(&mut reader, &doors, 4);
        (wing, std::iter::from_fn(|| next(&mut reader)).collect())
    }

    fn wing(text: &str) -> DoorWing {
        read_entry(text).0.expect("a good entry")
    }

    #[test]
    fn an_entry_gives_the_wing_its_own_kind_range_and_plug_shift() {
        let plug = DoorWing {
            number: 3,
            kind: DoorKind::Plug,
            range: 0.9,
            range_out: 0.06,
        };
        assert_eq!(wing("3 { type: Plug range: 0.9 rangeout: 0.06 } endmodels"), plug);
    }

    #[test]
    fn the_keys_left_out_keep_the_values_of_the_fiz() {
        let fiz = DoorWing {
            number: 4,
            kind: DoorKind::Fold,
            range: 80.0,
            range_out: 0.0,
        };
        assert_eq!(wing("4 { }"), fiz);
        assert_eq!(
            wing("2 { type: ROTATE }"),
            DoorWing {
                number: 2,
                kind: DoorKind::Rotate,
                ..fiz.clone()
            }
        );
        assert_eq!(
            wing("1 { Range: -95 }"),
            DoorWing {
                number: 1,
                range: -95.0,
                ..fiz
            }
        );
    }

    #[test]
    fn a_faulty_entry_says_what_is_wrong_with_it() {
        for (text, fault) in [
            ("3 type: Shift range: 0.65", "no { after the wing number"),
            ("3 { type: Roll range: 0.65 }", "unknown door type \"Roll\""),
            (
                "3 { type: Shift range: 0,65 }",
                "bad number \"0,65\" for \"range:\"",
            ),
            (
                "3 { type: Shift range: wide }",
                "bad number \"wide\" for \"range:\"",
            ),
            (
                "3 { kind: Shift }",
                "no } after the keys, \"kind:\" is none of them",
            ),
            ("3 { type: Shift range: }", "no value for \"range:\""),
            ("3 { type: Shift range: 0.65", "no } after the keys"),
            ("5 { }", "no door wing 5 among the door animations"),
        ] {
            assert_eq!(read_entry(text).0, Err(fault.to_owned()), "{text}");
        }
    }

    #[test]
    fn an_entry_without_its_end_leaves_the_entries_after_it() {
        let (wing, rest) = read_entry("3 { type: Plug range: 0.9\nsounds: horn.wav\nlights: 1\nendmodels");
        assert!(wing.is_err());
        assert_eq!(rest, ["sounds:", "horn.wav", "lights:", "1", "endmodels"]);
        let (wing, rest) = read_entry("3 { type: Plug range: endmodels");
        assert!(wing.is_err());
        assert_eq!(rest, ["endmodels"]);
        let (wing, rest) = read_entry("3 { type: Plug range: 0.9 } sounds: horn.wav endmodels");
        assert!(wing.is_ok());
        assert_eq!(rest, ["sounds:", "horn.wav", "endmodels"]);
    }

    #[test]
    fn the_latest_entry_of_a_wing_counts() {
        let diagnostics = Diagnostics::default();
        let text = "3 { type: shift } 4 { type: shift } 3 { type: plug }";
        let mut reader = Reader::from_text(&NoFiles, "", "doors.mmd", text, &diagnostics);
        let mut wings = Vec::new();
        for _ in 0..3 {
            read_into(&mut reader, &Doors::default(), 4, &mut wings);
        }
        let kinds: Vec<_> = wings.iter().map(|wing| (wing.number, wing.kind)).collect();
        assert_eq!(kinds, [(3, DoorKind::Plug), (4, DoorKind::Shift)]);
    }
}
