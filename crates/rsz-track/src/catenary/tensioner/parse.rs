// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_tensioner.cpp
//! Reads the catalogue of the tensioning devices. It goes by lines; what is wrong in one costs that line, and says so.

use rsz_core::glam::DVec3;
use rsz_text::{Files, decode};

use super::super::cantilever::to_number;
use super::catalog::{
    Brackets, DeviceCard, Devices, Frame, Guide, Holds, Lever, Link, OldGuide, Pulley, Ring, Safety, Series,
    Setting, Table, Weight,
};

/// The most lines read of a file.
const MOST_LINES: usize = 200_000;
/// The most weights of a kind in a stack, and the most rods of an old guide.
const MOST: f64 = 200.0;

/// What is open.
enum Open {
    Nothing,
    Table(Table),
    Device(Box<DeviceCard>),
}

struct Reader<'a> {
    source: &'a str,
    line: usize,
    faults: &'a mut Vec<String>,
}

impl Reader<'_> {
    fn report(&mut self, what: &str) {
        self.faults.push(format!("{}:{}: {what}", self.source, self.line));
    }

    /// Takes a number over, if it is one.
    fn number(&self, word: Option<&&str>, into: &mut f64) -> bool {
        let found = word.and_then(|word| to_number(word));
        if let Some(value) = found {
            *into = value;
        }
        found.is_some()
    }

    /// Pairs of a part and its length.
    fn links(&mut self, words: &[&str], links: &mut Vec<Link>) {
        for pair in words[1..].chunks(2) {
            let [name, length] = pair else {
                self.report(&format!("\"{}\": a part without a length", words[0]));
                return;
            };
            let (name, roll) = name
                .split_once('@')
                .map_or((*name, None), |(name, roll)| (name, Some(roll)));
            let mut link = Link::new(name, 0.0);
            if let Some(roll) = roll
                && !self.number(Some(&roll), &mut link.roll)
            {
                self.report(&format!("bad roll in \"{name}@{roll}\""));
            }
            if !self.number(Some(length), &mut link.length) {
                self.report(&format!("bad length \"{length}\""));
                return;
            }
            links.push(link);
        }
    }
}

/// The name of a part; `-` is none.
fn part(word: &str) -> String {
    if word == "-" {
        String::new()
    } else {
        word.to_owned()
    }
}

impl Devices {
    /// Reads `traction_tensioners.txt` in a folder, and tells what is wrong in it. Without the file there is nothing in it.
    pub fn read(files: &dyn Files, folder: &str) -> (Self, Vec<String>) {
        let (mut devices, mut faults) = (Self::default(), Vec::new());
        let path = format!("{folder}traction_tensioners.txt");
        if let Ok(file) = files.open(&path) {
            devices.parse(&decode(file.as_slice()), &path, &mut faults);
            devices.add_halves();
        }
        (devices, faults)
    }

    /// Adds what a text has.
    pub fn parse(&mut self, text: &str, source: &str, faults: &mut Vec<String>) {
        let mut reader = Reader {
            source,
            line: 0,
            faults,
        };
        let mut open = Open::Nothing;
        for line in text.lines().take(MOST_LINES) {
            reader.line += 1;
            let line = line.split("//").next().unwrap_or_default();
            let words: Vec<&str> = line.split_ascii_whitespace().collect();
            if words.is_empty() {
                continue;
            }
            open = match open {
                Open::Nothing => self.entry(&mut reader, &words),
                Open::Table(mut table) => {
                    if table_line(&mut reader, &words, &mut table) {
                        Open::Table(table)
                    } else {
                        self.tables.push(table);
                        Open::Nothing
                    }
                }
                Open::Device(mut device) => {
                    if words[0] == "enddevice" {
                        self.devices.push(*device);
                        Open::Nothing
                    } else {
                        self.device_line(&mut reader, &words, &mut device);
                        Open::Device(device)
                    }
                }
            };
        }
        match open {
            Open::Nothing => {}
            Open::Table(mut table) => {
                reader.report(&format!("table {} without endtable", table.name));
                end_table(&mut reader, &mut table);
                self.tables.push(table);
            }
            Open::Device(device) => {
                reader.report(&format!("device {} without enddevice", device.name));
                self.devices.push(*device);
            }
        }
        // the lengths may stand behind the devices
        for setting in self.devices.iter_mut().flat_map(|device| &mut device.settings) {
            if let Some(length) = self.lengths.get(&setting.clamp) {
                setting.clamp_length = *length;
            }
        }
    }

    fn entry(&mut self, reader: &mut Reader<'_>, words: &[&str]) -> Open {
        match words {
            ["network", symbol, "as", code, ..] => match to_number(code) {
                Some(code) => {
                    self.networks.insert((*symbol).to_owned(), code as i32);
                }
                None => reader.report(&format!("bad network code \"{code}\"")),
            },
            ["table", name, rest @ ..] => {
                let (table, derived) = self.table_head(reader, name, rest);
                if !derived {
                    return Open::Table(table);
                }
                self.tables.push(table);
            }
            ["weight", name, rest @ ..] => self.weights.push(weight(reader, name, rest)),
            ["pulley", name, rest @ ..] => self.pulleys.push(pulley(reader, name, rest)),
            ["lever", name, rest @ ..] => self.levers.push(lever(reader, name, rest)),
            ["part", name, "length", length, ..] => match to_number(length) {
                Some(length) => {
                    self.lengths.insert((*name).to_owned(), length);
                }
                None => reader.report(&format!("part {name}: bad length")),
            },
            ["device", name, rest @ ..] => return Open::Device(Box::new(device_head(reader, name, rest))),
            _ => reader.report(&format!("unknown keyword \"{}\"", words[0])),
        }
        Open::Nothing
    }

    /// A table, and whether it is another one moved, without rows of its own.
    fn table_head(&self, reader: &mut Reader<'_>, name: &str, words: &[&str]) -> (Table, bool) {
        let mut table = Table {
            name: name.to_owned(),
            ..Table::default()
        };
        let (mut shift, mut derived) = ([0.0; 2], false);
        let mut at = 0;
        while let (Some(key), Some(value)) = (words.get(at), words.get(at + 1)) {
            match *key {
                "height" => drop(reader.number(Some(value), &mut table.height)),
                "rod" => drop(reader.number(Some(value), &mut table.rod)),
                "shift_b" => drop(reader.number(Some(value), &mut shift[0])),
                "shift_s" => drop(reader.number(Some(value), &mut shift[1])),
                "formula" => {
                    let numbers: Option<Vec<f64>> = words
                        .get(at + 1..at + 5)
                        .and_then(|words| words.iter().map(|word| to_number(word)).collect());
                    match numbers.and_then(|numbers| <[f64; 4]>::try_from(numbers).ok()) {
                        Some(numbers) => (table.nominal, table.formula) = (numbers, true),
                        None => reader.report(&format!("table {name}: formula needs bn sn tn alpha")),
                    }
                    at += 3;
                }
                "base" => {
                    derived = true;
                    match self.table(value) {
                        Some(base) => {
                            table = Table {
                                name: table.name,
                                height: table.height,
                                rod: table.rod,
                                ..base.clone()
                            };
                        }
                        None => reader.report(&format!("table {name}: no base table {value} before it")),
                    }
                }
                _ => reader.report(&format!("table {name}: unknown keyword \"{key}\"")),
            }
            at += 2;
        }
        if derived {
            table.b.iter_mut().flatten().for_each(|value| *value += shift[0]);
            table.s.iter_mut().flatten().for_each(|value| *value += shift[1]);
            table.nominal[0] += shift[0];
            table.nominal[1] += shift[1];
        }
        (table, derived)
    }

    #[expect(clippy::too_many_lines, reason = "one arm for each word of a device")]
    fn device_line(&self, reader: &mut Reader<'_>, words: &[&str], device: &mut DeviceCard) {
        let chains = &mut device.chains;
        match words {
            ["mount", ..] => reader.links(words, &mut chains.mount),
            ["holder", ..] => reader.links(words, &mut chains.holder),
            ["hanger", ..] => reader.links(words, &mut chains.hanger),
            ["messenger", ..] => reader.links(words, &mut chains.messenger),
            ["contact", ..] => reader.links(words, &mut chains.contact),
            ["cascade", ..] => reader.links(words, &mut chains.cascade),
            ["messenger2", ..] => reader.links(words, &mut chains.messenger2),
            ["messenger_each", ..] => reader.links(words, &mut chains.messenger_each),
            ["contact_each", ..] => reader.links(words, &mut chains.contact_each),
            ["messenger_old", ..] => reader.links(words, &mut chains.messenger_old),
            ["contact_old", ..] => reader.links(words, &mut chains.contact_old),
            ["series", pulley, spacing, end, rest @ ..] => {
                let mut series = Series {
                    pulley: (*pulley).to_owned(),
                    spacing: 0.336,
                    dead_end: 0.703,
                    holder: String::new(),
                };
                if !reader.number(Some(spacing), &mut series.spacing)
                    || !reader.number(Some(end), &mut series.dead_end)
                {
                    reader.report("series: bad numbers");
                }
                if let ["holder", holder, ..] = rest {
                    (*holder).clone_into(&mut series.holder);
                }
                device.series = Some(series);
            }
            ["messenger_equalizer", name, length, rest @ ..] => {
                let equalizer = &mut device.messenger_equalizer;
                (*name).clone_into(&mut equalizer.link.name);
                if !reader.number(Some(length), &mut equalizer.link.length) {
                    reader.report(&format!("bad length \"{length}\""));
                }
                for (at, key) in rest.iter().enumerate() {
                    match *key {
                        "spread" => drop(reader.number(rest.get(at + 1), &mut equalizer.spread)),
                        "z" => equalizer.along_z = true,
                        _ => {}
                    }
                }
            }
            ["only", what, ..] => match *what {
                "messenger" => device.only = Holds::Messenger,
                "contact" => device.only = Holds::Contact,
                _ => reader.report("only: messenger or contact"),
            },
            ["split", messenger, contact, ..] => {
                device.split = Some([(*messenger).to_owned(), (*contact).to_owned()]);
            }
            ["frame", name, length, y, side, rest @ ..] => {
                let owner = rest.first() == Some(&"owner");
                let mut frame = Frame {
                    part: (*name).to_owned(),
                    length: 0.0,
                    y: 0.0,
                    side: -1.0,
                    owner,
                };
                let numbers = [
                    (length, &mut frame.length),
                    (y, &mut frame.y),
                    (side, &mut frame.side),
                ];
                if !numbers
                    .into_iter()
                    .all(|(word, into)| reader.number(Some(word), into))
                {
                    reader.report("frame: bad numbers");
                }
                frame.side = if frame.side < 0.0 { -1.0 } else { 1.0 };
                device.frame = Some(frame);
            }
            ["guide", name, length, rest @ ..] => {
                let mut guide = Guide {
                    part: (*name).to_owned(),
                    length: 4.50,
                    mount: 0.07,
                    bottom: 0.80,
                };
                if !reader.number(Some(length), &mut guide.length) {
                    reader.report(&format!("bad guide length \"{length}\""));
                }
                for pair in rest.as_chunks::<2>().0 {
                    match pair[0] {
                        "mount" => drop(reader.number(Some(&pair[1]), &mut guide.mount)),
                        "bottom" => drop(reader.number(Some(&pair[1]), &mut guide.bottom)),
                        key => reader.report(&format!("unknown guide keyword \"{key}\"")),
                    }
                }
                device.guide = Some(guide);
            }
            ["ring", name, arm, rest @ ..] => {
                let mut ring = Ring {
                    part: (*name).to_owned(),
                    arm: 0.200,
                    turn: 0.0,
                    at: 1.00,
                };
                if !reader.number(Some(arm), &mut ring.arm) {
                    reader.report(&format!("bad ring arm \"{arm}\""));
                }
                for pair in rest.as_chunks::<2>().0 {
                    match pair[0] {
                        "turn" => drop(reader.number(Some(&pair[1]), &mut ring.turn)),
                        "at" => drop(reader.number(Some(&pair[1]), &mut ring.at)),
                        key => reader.report(&format!("unknown ring keyword \"{key}\"")),
                    }
                }
                device.ring = Some(ring);
            }
            ["brackets", _, ..] => {
                device
                    .brackets
                    .push(brackets(reader, &words[1..], "brackets", ["top", "bottom"], 0.04))
            }
            ["ring_brackets", _, ..] => {
                device.ring_brackets.push(brackets(
                    reader,
                    &words[1..],
                    "ring_brackets",
                    ["high", "low"],
                    0.029,
                ));
            }
            ["old_guide", ring, mount, rest @ ..] => {
                device.old_guide = Some(old_guide(reader, ring, mount, rest))
            }
            ["pivot", top, bottom, rest @ ..] => {
                reader.number(Some(top), &mut device.pivot[0]);
                reader.number(Some(bottom), &mut device.pivot[1]);
                if let ["rise", rise, ..] = rest {
                    reader.number(Some(rise), &mut device.pivot[2]);
                }
            }
            ["beam", clamp, reach, shackle, length, ..] => {
                (*clamp).clone_into(&mut device.beam.0);
                (*shackle).clone_into(&mut device.beam.2.name);
                if !reader.number(Some(reach), &mut device.beam.1)
                    || !reader.number(Some(length), &mut device.beam.2.length)
                {
                    reader.report("bad beam fitting");
                }
            }
            [
                key @ ("messenger_clamp" | "contact_clamp" | "contact_clamp_old" | "equalizer"),
                name,
                length,
                rest @ ..,
            ] => {
                let link = match *key {
                    "messenger_clamp" => &mut device.clamps[0],
                    "contact_clamp" => &mut device.clamps[1],
                    "contact_clamp_old" => &mut device.clamps[2],
                    _ => &mut device.equalizer.link,
                };
                (*name).clone_into(&mut link.name);
                if !reader.number(Some(length), &mut link.length) {
                    reader.report(&format!("bad length \"{length}\""));
                }
                if let ("equalizer", ["spread", spread, ..]) = (*key, rest) {
                    reader.number(Some(spread), &mut device.equalizer.spread);
                }
            }
            ["safety", fixed, moving, length, offset, ..] => {
                let mut safety = Safety {
                    arms: [(*fixed).to_owned(), (*moving).to_owned()],
                    length: 1.0,
                    bar: Default::default(),
                };
                reader.number(Some(length), &mut safety.length);
                reader.number(Some(offset), &mut device.safety_offset);
                device.safety = Some(safety);
            }
            ["safety_series", fixed, moving, bar, arm, length, offset, ..] => {
                let arms = [(*fixed).to_owned(), (*moving).to_owned()];
                let mut safety = Safety {
                    arms,
                    length: 0.46268,
                    bar: ((*bar).to_owned(), 1.30),
                };
                reader.number(Some(arm), &mut safety.length);
                reader.number(Some(length), &mut safety.bar.1);
                reader.number(Some(offset), &mut device.safety_offset);
                device.safety_series = Some(safety);
            }
            // only the editor shows it
            ["title", _, ..] => {}
            ["type", code, rest @ ..] => match to_number(code) {
                Some(number) => device
                    .settings
                    .push(self.setting(reader, code, number as i32, rest)),
                None => reader.report(&format!("bad type \"{code}\"")),
            },
            _ => reader.report(&format!("unknown keyword \"{}\" in a device", words[0])),
        }
    }

    fn setting(&self, reader: &mut Reader<'_>, name: &str, code: i32, words: &[&str]) -> Setting {
        let mut setting = Setting {
            code,
            ..Setting::default()
        };
        let mut rest = words;
        while let [key, left @ ..] = rest {
            rest = match (*key, left) {
                ("stack", _) => {
                    let mut left = left;
                    while let [weight, count, after @ ..] = left
                        && self.weight(weight).is_some()
                    {
                        let Some(number) = to_number(count) else {
                            reader.report(&format!("bad count \"{count}\""));
                            break;
                        };
                        setting
                            .stack
                            .push(((*weight).to_owned(), number.clamp(0.0, MOST) as u32));
                        left = after;
                    }
                    left
                }
                ("lever", [a, b, c, after @ ..]) => {
                    setting.holes = [a, b, c].map(|hole| (*hole).to_owned());
                    after
                }
                ("second", [a, b, c, after @ ..]) => {
                    setting.second = [a, b, c].map(|hole| (*hole).to_owned());
                    after
                }
                ("rod", [rod, after @ ..]) => {
                    (*rod).clone_into(&mut setting.rod);
                    after
                }
                ("clamp", [clamp, after @ ..]) => {
                    (*clamp).clone_into(&mut setting.clamp);
                    after
                }
                _ => {
                    reader.report(&format!(
                        "type {name}: unknown keyword \"{key}\" (a weight has to be defined before the device)"
                    ));
                    break;
                }
            };
        }
        setting
    }
}

/// Goes over the end of a table: rows whose numbers aren't as many as the temperatures are dropped.
fn end_table(reader: &mut Reader<'_>, table: &mut Table) {
    let columns = table.temperatures.len();
    for (rows, name) in [(&table.b, "b"), (&table.s, "s")] {
        for _ in rows.iter().filter(|row| row.len() != columns) {
            reader.report(&format!(
                "table {}: a row of {name} has a wrong number of values",
                table.name
            ));
        }
    }
    let good: Vec<bool> = (table.b.iter().zip(&table.s))
        .map(|(b, s)| b.len() == columns && s.len() == columns)
        .collect();
    let keep = |index: &mut usize| {
        *index += 1;
        good[*index - 1]
    };
    let (mut first, mut second, mut third) = (0, 0, 0);
    table.distances.retain(|_| keep(&mut first));
    table.b.retain(|_| keep(&mut second));
    table.s.retain(|_| keep(&mut third));
}

/// False: the table ends here.
fn table_line(reader: &mut Reader<'_>, words: &[&str], table: &mut Table) -> bool {
    match words {
        ["endtable", ..] => {
            end_table(reader, table);
            return false;
        }
        ["temperatures", values @ ..] => {
            table.temperatures.clear();
            for word in values {
                match to_number(word) {
                    Some(value) => table.temperatures.push(value),
                    None => reader.report(&format!("bad temperature \"{word}\"")),
                }
            }
        }
        ["row", distance, values @ ..] if !values.is_empty() => {
            let Some(distance) = to_number(distance) else {
                reader.report(&format!("bad distance \"{distance}\""));
                return true;
            };
            let (mut rows, mut into) = ([Vec::new(), Vec::new()], None);
            for word in values {
                match (*word, to_number(word), into) {
                    ("b", ..) => into = Some(0),
                    ("s", ..) => into = Some(1),
                    (_, Some(value), Some(row)) => rows[row as usize].push(value),
                    _ => reader.report(&format!("bad value \"{word}\"")),
                }
            }
            let [b, s] = rows;
            table.distances.push(distance);
            table.b.push(b);
            table.s.push(s);
        }
        _ => reader.report(&format!("unknown keyword \"{}\" in a table", words[0])),
    }
    true
}

fn weight(reader: &mut Reader<'_>, name: &str, words: &[&str]) -> Weight {
    let mut weight = Weight {
        name: name.to_owned(),
        height: 0.055,
        mass: 27.0,
        turn: 0.0,
        model: String::new(),
        offset: 0,
    };
    for pair in words.as_chunks::<2>().0 {
        match pair[0] {
            "height" => drop(reader.number(Some(&pair[1]), &mut weight.height)),
            "mass" => drop(reader.number(Some(&pair[1]), &mut weight.mass)),
            "turn" => drop(reader.number(Some(&pair[1]), &mut weight.turn)),
            "model" => pair[1].clone_into(&mut weight.model),
            "offset" => weight.offset = to_number(pair[1]).unwrap_or(0.0).clamp(-MOST, MOST) as i32,
            key => reader.report(&format!("weight {name}: unknown keyword \"{key}\"")),
        }
    }
    weight
}

fn pulley(reader: &mut Reader<'_>, name: &str, words: &[&str]) -> Pulley {
    let mut pulley = Pulley {
        name: name.to_owned(),
        diameter: 0.220,
        width: 0.080,
        grooves: 2,
        sheave: String::new(),
    };
    for pair in words.as_chunks::<2>().0 {
        let value = to_number(pair[1]).unwrap_or(0.0);
        match pair[0] {
            "diameter" => pulley.diameter = value,
            "width" => pulley.width = value,
            "grooves" => pulley.grooves = value as i32,
            "sheave" => pair[1].clone_into(&mut pulley.sheave),
            key => reader.report(&format!("pulley {name}: unknown keyword \"{key}\"")),
        }
    }
    pulley
}

fn lever(reader: &mut Reader<'_>, name: &str, words: &[&str]) -> Lever {
    let mut lever = Lever {
        name: name.to_owned(),
        ..Lever::default()
    };
    for hole in words.chunks(4) {
        let ["hole", hole, along, aside] = hole else {
            reader.report(&format!("lever {name}: unknown keyword \"{}\"", hole[0]));
            break;
        };
        match to_number(along).zip(to_number(aside)) {
            Some((along, aside)) => drop(lever.holes.insert((*hole).to_owned(), [along, aside])),
            None => reader.report(&format!("lever {name}: bad hole \"{hole}\"")),
        }
    }
    lever
}

fn device_head(reader: &mut Reader<'_>, name: &str, words: &[&str]) -> DeviceCard {
    let mut device = DeviceCard {
        name: name.to_owned(),
        ..DeviceCard::default()
    };
    let mut rest = words;
    while let [key, value, left @ ..] = rest {
        rest = left;
        match (*key, left) {
            ("table", _) => (*value).clone_into(&mut device.table),
            ("pulley", _) => (*value).clone_into(&mut device.pulley),
            ("lever", _) => (*value).clone_into(&mut device.lever),
            ("lever2", _) => (*value).clone_into(&mut device.lever2),
            ("rod", _) => (*value).clone_into(&mut device.rod),
            // it is drawn in code
            ("rope", _) => {}
            ("rope_diameter", _) => drop(reader.number(Some(value), &mut device.rope_diameter)),
            ("kind", _) => match *value {
                "fixed" => device.fixed = true,
                "split" => device.split = device.split.or_else(|| Some(Default::default())),
                "weights" => {}
                _ => reader.report(&format!("device {name}: unknown kind \"{value}\"")),
            },
            ("rope_eye" | "rope_spacer", [length, left @ ..]) => {
                let into = if *key == "rope_eye" {
                    &mut device.rope_eye
                } else {
                    &mut device.rope_spacer
                };
                (*value).clone_into(&mut into.0);
                reader.number(Some(length), &mut into.1);
                rest = left;
            }
            _ => reader.report(&format!("device {name}: unknown keyword \"{key}\"")),
        }
    }
    device
}

/// `<poles...> [hole <before the face> <under the zero>] [bolt <m>] <upper> <front> <back> <lower> <front> <back>`, where the last two
/// keys are given.
fn brackets(reader: &mut Reader<'_>, words: &[&str], of: &str, keys: [&str; 2], drop: f64) -> Brackets {
    let is_old = of == "ring_brackets";
    let is_key = |word: &&&str| keys.contains(*word) || **word == "hole" || (**word == "bolt" && !is_old);
    let count = words.iter().take_while(|word| !is_key(word)).count();
    let mut set = Brackets {
        poles: words[..count].iter().map(|pole| (*pole).to_owned()).collect(),
        hole: [0.04, drop],
        bolt: if is_old { f64::INFINITY } else { 0.217 },
        top: Default::default(),
        bottom: Default::default(),
    };
    let mut rest = &words[count..];
    while let [key, left @ ..] = rest {
        rest = match left {
            [front, back, left @ ..] if *key == keys[0] => {
                set.top = [part(front), part(back)];
                left
            }
            [front, back, left @ ..] if *key == keys[1] => {
                set.bottom = [part(front), part(back)];
                left
            }
            [out, under, left @ ..] if *key == "hole" => {
                reader.number(Some(out), &mut set.hole[0]);
                reader.number(Some(under), &mut set.hole[1]);
                left
            }
            [bolt, left @ ..] if *key == "bolt" && !is_old => {
                reader.number(Some(bolt), &mut set.bolt);
                left
            }
            _ => {
                reader.report(&format!("unknown {of} keyword \"{key}\""));
                break;
            }
        };
    }
    set
}

fn old_guide(reader: &mut Reader<'_>, ring: &str, mount: &str, words: &[&str]) -> OldGuide {
    let mut guide = OldGuide {
        ring: ring.to_owned(),
        rod: String::new(),
        mount: 0.20322,
        rings: Vec::new(),
        rod_at: DVec3::new(-0.1775, 0.0, 0.03),
        turn: 45.0,
        rods: 4,
    };
    if !reader.number(Some(&mount), &mut guide.mount) {
        reader.report(&format!("old_guide: bad ring mount \"{mount}\""));
    }
    let mut rest = words;
    while let [key, left @ ..] = rest {
        rest = match (*key, left) {
            ("rings", _) => {
                let heights: Vec<f64> = left.iter().map_while(|word| to_number(word)).collect();
                guide.rings.extend(&heights);
                &left[heights.len()..]
            }
            ("rod", [rod, x, y, z, left @ ..]) => {
                (*rod).clone_into(&mut guide.rod);
                let at = &mut guide.rod_at;
                for (word, into) in [(x, &mut at.x), (y, &mut at.y), (z, &mut at.z)] {
                    if !reader.number(Some(word), into) {
                        reader.report("old_guide: bad rod position");
                    }
                }
                left
            }
            ("count", [count, left @ ..]) => {
                guide.rods = (to_number(count).unwrap_or(4.0) + 0.5).clamp(0.0, MOST) as u32;
                left
            }
            ("turn", [turn, left @ ..]) => {
                reader.number(Some(turn), &mut guide.turn);
                left
            }
            _ => {
                reader.report(&format!("unknown old_guide keyword \"{key}\""));
                break;
            }
        };
    }
    if guide.rings.is_empty() {
        reader.report("old_guide: no ring heights (\"rings <z>...\")");
    }
    guide
}
