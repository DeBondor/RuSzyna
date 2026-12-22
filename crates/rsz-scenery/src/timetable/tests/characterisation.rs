// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_timetable_reader_characterisation.cpp
//! What the reader makes of a timetable, every field and every step, compared with what the C++ one makes. The texts go
//! through every branch of the reader, and the sweeps through the ways a file can be cut short or damaged.

use rsz_text::encode_1250;

use super::super::text::{Row, TextReader};
use super::*;

/// A timetable with all the reader knows.
static FULL: &str = "\
\x20___________________________________________________________________
[ Rodzaj i numer pociagu                         | Os1234           ]
[ Kategoria                                      | Os               ]
[ Nazwa                                          | Halny            ]
[ Flagi AI                                       | kierownik=nie, proba_hamulca=nie ]
[________________________________________________|__________________]
[                                                | Górna            ]
[ Relacja pociagu                                | Dolna            ]
[________________________________________________|__________________]
[ Wymagany % ciezaru hamujacego                  |  60%             ]
[________________________________________________|__________________]
[ Seria i obciazenie lokomotywy                  |  EN57  120.5     ]
[________________________________________________|__________________]
[ 1.13  | 60  | Górna                            1    |    |        ]
[       |     | R2 H                             1  12.47  |        ]
[       |     |----------------------------------1---------|--------]
[ 5.06  |_____| Srodkowa                         1  12.54  | 7      ]
[       | 40  | po,R1,R2                         1  55     | 1      ]
[       |     |----------------------------------1---------|--------]
[       |     | Mijanka                          1    |    |        ]
[  x    |     | pt,R11,Rx,stopien=tak            1  12.58.5  |      ]
[       | 50  |----------------------------------1---------|--------]
[ 7.5   |     | Łąka_Wąska                       2  3      | 4.5    ]
[       |_____|                                  2  13.00  |        ]
[  x    | 70  |----------------------------------2---------|-------- ]
[ 9.16  |     | Dolna                            2  13.01  | 6      ]
[       |     | R3,@                             2    |    |        ]
[_______|_____|__________________________________2_________|________]
";
/// What the C++ makes of the texts of [`cases`], one after another.
const EXPECTED: &str = include_str!("data/characterisation.txt");

fn replaced(text: &str, from: &str, to: &str) -> String {
    assert!(text.contains(from), "{from}");
    text.replacen(from, to, 1)
}

/// The text in the code page 1250, with `\xNN` for what isn't ASCII.
fn printable(text: &str) -> String {
    let byte = |byte: u8| match byte {
        b' '..=b'~' => char::from(byte).to_string(),
        _ => format!("\\x{byte:02X}"),
    };
    encode_1250(text).into_iter().map(byte).collect()
}

fn flags_text(flags: &ServiceFlags) -> String {
    let one = |flag| match flag {
        None => '-',
        Some(true) => 'y',
        Some(false) => 'n',
    };
    [
        flags.central_doors,
        flags.doorstep,
        flags.conductor,
        flags.brake_test,
    ]
    .map(one)
    .into_iter()
    .collect()
}

fn row_text(row: &Row) -> String {
    let stop = &row.stop;
    let [name, label, ware] =
        [&stop.station.ascii, &stop.station.written, &stop.ware].map(|text| printable(text));
    format!(
        "{}|{}|{name}|{label}|{ware}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        stop.km,
        row.speed,
        stop.tracks,
        row.arrival.0,
        row.arrival.1,
        row.departure.0,
        row.departure.1,
        stop.ride,
        stop.technical,
        stop.radio_channel.map_or(-1, i32::from),
        flags_text(&stop.flags),
    )
}

/// Reads the text and writes down all that came of it, as the C++ test does. Rows left as they are made aren't listed,
/// but for the first one.
fn dump(text: &str) -> String {
    let diagnostics = Diagnostics::default();
    let mut reader = TextReader::new("file", text, "", &diagnostics);
    reader.read();
    let data = &reader.timetable;
    let mut result = format!(
        "error {}\n{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}\n",
        reader.fault.map_or(0, Fault::code),
        printable(&data.train),
        printable(&data.category),
        printable(&data.label),
        printable(&data.from.ascii),
        printable(&data.to.ascii),
        printable(&data.from.written),
        printable(&data.to.written),
        data.brake_percent,
        printable(&data.engine),
        data.load,
        flags_text(&data.flags),
        reader.rows.len() - 1,
    );
    let untouched = row_text(&Row::default());
    for (index, row) in reader.rows.iter().enumerate() {
        let row = row_text(row);
        if index == 0 || row != untouched {
            result += &format!("{index}: {row}\n");
        }
    }
    for fault in diagnostics.list() {
        for _ in 0..fault.count {
            result += &format!("log: Bad timetable: {}\n", printable(&fault.message));
        }
    }
    let words = &reader.words;
    let at = encode_1250(&text[..words.pos]).len();
    result + &format!("stream: eof {} fail {} at {at}\n", words.eof, words.fail)
}

fn cases() -> Vec<String> {
    let label = "[ Rodzaj i numer pociagu                         |";
    let flags = "kierownik=nie, proba_hamulca=nie ]";
    let without_rows = FULL
        .lines()
        .filter(|line| {
            !["[ Kategoria", "[ Nazwa", "[ Flagi"]
                .iter()
                .any(|row| line.starts_with(row))
        })
        .fold(String::new(), |text, line| text + line + "\n");
    let no_relation = replaced(FULL, "| Górna            ]", "|");
    let radio = replaced(FULL, "R2 H    ", "R,R-3,RT");
    let radio = replaced(&radio, "po,R1,R2", "R-3,R4  ");
    let no_bracket = replaced(FULL, "[ 9.16  |     | Dolna ", "  9.16  |     | Dolna ");
    let cut = no_bracket[..no_bracket.find("  9.16").unwrap()].to_owned();
    vec![
        FULL.to_owned(),
        format!("\n{FULL}"),
        format!("// rozklad\n{FULL}"),
        replaced(FULL, label, "Os77"),
        replaced(FULL, &label[2..], "Os78 Rodzaj |"),
        String::new(),
        without_rows,
        replaced(FULL, flags, "ogrzewanie=tak,,stopien=moze,drzwi_centralne=1]"),
        replaced(FULL, flags, "kierownik=nie\n[ Nazwa | Drugi ]"),
        replaced(FULL, flags, "stopien=nie"),
        no_relation[..no_relation.find("[ Relacja").unwrap()].to_owned(),
        replaced(&replaced(FULL, "60%", "75.5"), "120.5", "brak"),
        replaced(&radio, "pt,R11,Rx,stopien=tak", "R4,R5,R10,R11        "),
        no_bracket,
        cut,
    ]
}

#[test]
fn every_case_reads_as_in_the_original() {
    let expected: Vec<String> = EXPECTED
        .split("\n\n")
        .map(|text| format!("{}\n", text.trim_end()))
        .collect();
    let cases = cases();
    assert_eq!(cases.len(), expected.len());
    for (index, (text, expected)) in cases.iter().zip(&expected).enumerate() {
        assert_eq!(&dump(text), expected, "case {index}");
    }
}

/// FNV-1a.
fn digest(text: &str) -> u64 {
    text.bytes().fold(14_695_981_039_346_656_037, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
    })
}

#[test]
fn full_tables_read_as_in_the_original() {
    let at = |mark: &str| FULL.find(mark).unwrap();
    let (first, begin, end) = (at("[ 1.13"), at("[ 5.06"), at("[ 9.16"));
    let stations = FULL[begin..end].repeat(MOST_STOPS / 3);
    let full = dump(&[&FULL[..first], &stations, &FULL[end..]].concat());
    assert_eq!(
        (full.lines().next(), digest(&full)),
        (Some("error 0"), 7_628_966_715_972_977_678)
    );
    let more = dump(&[&FULL[..begin], &stations, &FULL[end..]].concat());
    assert_eq!(
        (more.lines().next(), digest(&more)),
        (Some("error -10"), 15_571_384_187_094_406_144)
    );
    let open = dump(&[&FULL[..begin], &stations].concat());
    assert_eq!(
        (open.lines().next(), digest(&open)),
        (Some("error -9"), 226_497_511_280_018_844)
    );
}

#[test]
fn damage_at_every_word_reads_as_in_the_original() {
    let words: Vec<(usize, usize)> = FULL
        .split_ascii_whitespace()
        .map(|word| {
            let begin = word.as_ptr().addr() - FULL.as_ptr().addr();
            (begin, begin + word.len())
        })
        .collect();
    assert_eq!(words.len(), 163);
    let sweep = |text: &dyn Fn(usize, usize) -> String| {
        let dumps: String = words
            .iter()
            .map(|&(begin, end)| dump(&text(begin, end)))
            .collect();
        digest(&dumps)
    };
    assert_eq!(sweep(&|_, end| FULL[..end].to_owned()), 8_219_030_312_839_835_044);
    assert_eq!(
        sweep(&|begin, end| [&FULL[..begin], &FULL[end..]].concat()),
        1_422_515_862_070_641_745
    );
    assert_eq!(
        sweep(&|begin, end| [&FULL[..end], " ", &FULL[begin..]].concat()),
        1_220_784_204_730_305_963
    );
}

#[test]
fn pt_makes_a_stop_technical() {
    let technical = |text: &str| -> Vec<bool> {
        read(text)
            .unwrap()
            .stops
            .iter()
            .map(|stop| stop.technical)
            .collect()
    };
    assert_eq!(technical(FULL), [false, false, true, false, false]);
    // among other words, not the first
    assert_eq!(
        technical(&replaced(FULL, "po,R1,R2", "po,R1 pt")),
        [false, true, true, false, false]
    );
}

#[test]
fn radio_channels() {
    // the ware of the second station; the first one gives R2
    for (ware, channel) in [
        ("po,,R4", Some(4)),
        (",R4", Some(4)),
        ("R4,", Some(4)),
        ("R-", None),
        ("R-,R4", Some(4)),
        ("R99999999999", None),
        ("R99999999999,R4", Some(4)),
        ("R", None),
        ("R0", None),
        ("R-3", None),
        ("R-3,R4", Some(4)),
        // one which is no channel doesn't count as the one in use
        ("R-3,R2,R4", Some(4)),
        ("R2,R-3", Some(2)),
        ("R1", Some(1)),
        ("R10", Some(10)),
        ("R11", None),
        ("R307", None),
        ("R3H", Some(3)),
        ("RT,Rd1,R5", Some(5)),
    ] {
        let read = read(&replaced(FULL, "po,R1,R2", ware)).unwrap();
        assert_eq!(read.stops[1].radio_channel, channel, "{ware}");
    }
}
