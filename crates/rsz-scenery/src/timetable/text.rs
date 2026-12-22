// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/timetablereader.cpp
//! Timetables drawn with letters: a box with the train above a table with two rows for each stop.
//!
//! The original goes through the words of the file one by one and looks for the next bracket or line, so what it makes of
//! a table drawn otherwise depends on each of its steps. The steps here are the same ones.

use rsz_text::{Diagnostics, Location, Severity, leading_f64, leading_i64};

use super::{Clock, Fault, MOST_STOPS, ServiceFlags, StationName, Stop, Timetable, Unread, choose_channel};

/// The words of a text, read as the streams of C++ do: a word which can't be read leaves the last one as it was.
#[derive(Debug)]
pub(super) struct Words<'t> {
    text: &'t str,
    pub pos: usize,
    /// The end was reached.
    pub eof: bool,
    /// Something couldn't be read, and nothing more will be.
    pub fail: bool,
}

fn is_blank(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

impl<'t> Words<'t> {
    pub fn new(text: &'t str) -> Self {
        Self {
            text,
            pos: 0,
            eof: false,
            fail: false,
        }
    }

    fn good(&self) -> bool {
        !self.eof && !self.fail
    }

    fn rest(&self) -> &'t str {
        self.text.get(self.pos..).unwrap_or_default()
    }

    /// Goes to the next word; false if there is none.
    fn skip_blanks(&mut self) -> bool {
        if !self.good() {
            self.fail = true;
            return false;
        }
        self.pos += self.rest().bytes().take_while(|&byte| is_blank(byte)).count();
        if self.rest().is_empty() {
            (self.eof, self.fail) = (true, true);
        }
        !self.fail
    }

    /// Reads the next word into the variable.
    fn word(&mut self, word: &mut String) -> bool {
        if !self.skip_blanks() {
            return false;
        }
        let rest = self.rest();
        let end = rest.bytes().position(is_blank).unwrap_or(rest.len());
        word.clear();
        word.push_str(rest.get(..end).unwrap_or_default());
        self.pos += end;
        self.eof = self.rest().is_empty();
        true
    }

    /// Reads a number; 0 if there is something else, and that is the end of the reading.
    fn number(&mut self, number: &mut f64) {
        if !self.skip_blanks() {
            return;
        }
        let rest = self.rest();
        match leading_f64(rest) {
            Some((value, after)) => {
                *number = value;
                self.pos += rest.len() - after.len();
                self.eof = after.is_empty();
            }
            None => {
                *number = 0.0;
                self.fail = true;
            }
        }
    }

    fn line(&mut self) -> &'t str {
        let rest = self.rest();
        if let Some(end) = rest.find('\n') {
            self.pos += end + 1;
            return rest.get(..end).unwrap_or_default();
        }
        self.pos = self.text.len();
        (self.eof, self.fail) = (true, rest.is_empty());
        rest
    }

    /// Whether only blanks are left.
    fn nothing_left(&mut self) -> bool {
        self.pos += self.rest().bytes().take_while(|&byte| is_blank(byte)).count();
        if self.rest().is_empty() {
            (self.eof, self.fail) = (true, true);
        }
        !self.good()
    }

    fn line_number(&self) -> u32 {
        let read = self.text.as_bytes().get(..self.pos).unwrap_or_default();
        1 + memchr::memchr_iter(b'\n', read).count() as u32
    }
}

fn decimal(text: &str) -> f64 {
    leading_f64(text).map_or(0.0, |(number, _)| number)
}

fn whole(text: &str) -> i32 {
    leading_i64(text).map_or(0, |(number, _)| {
        number.clamp(i32::MIN.into(), i32::MAX.into()) as i32
    })
}

pub(super) fn read(
    name: &str,
    text: &str,
    file: &str,
    diagnostics: &Diagnostics,
) -> Result<Timetable, Box<Unread>> {
    let mut reader = TextReader::new(name, text, file, diagnostics);
    reader.read();
    let fault = reader.fault;
    let read = reader.into_timetable();
    match fault {
        Some(fault) => Err(Box::new(Unread { fault, read })),
        None => Ok(read),
    }
}

/// A stop as the original keeps it: -1 for what isn't there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub stop: Stop,
    pub speed: f32,
    /// The hour and the minute.
    pub arrival: (i32, f32),
    pub departure: (i32, f32),
}

impl Default for Row {
    fn default() -> Self {
        Self {
            stop: Stop {
                station: StationName::new("nowhere"),
                tracks: 1,
                ..Stop::default()
            },
            speed: -1.0,
            arrival: (-1, -1.0),
            departure: (-1, -1.0),
        }
    }
}

pub(super) struct TextReader<'t> {
    pub words: Words<'t>,
    file: &'t str,
    diagnostics: &'t Diagnostics,
    /// The word read last.
    s: String,
    end: bool,
    speed: f64,
    pub fault: Option<Fault>,
    channel: Option<u8>,
    pub timetable: Timetable,
    /// The first one stands for the train before its first stop.
    pub rows: Vec<Row>,
}

impl<'t> TextReader<'t> {
    pub fn new(name: &str, text: &'t str, file: &'t str, diagnostics: &'t Diagnostics) -> Self {
        Self {
            words: Words::new(text),
            file,
            diagnostics,
            s: String::new(),
            end: false,
            speed: -1.0,
            fault: None,
            channel: None,
            timetable: Timetable {
                train: name.to_owned(),
                ..Timetable::default()
            },
            rows: vec![Row::default()],
        }
    }

    fn into_timetable(self) -> Timetable {
        let clock = |(hour, minute): (i32, f32)| (hour >= 0).then_some(Clock { hour, minute });
        let stops = self.rows.into_iter().skip(1).map(|row| Stop {
            speed: (row.speed != -1.0).then_some(row.speed),
            arrival: clock(row.arrival),
            departure: clock(row.departure),
            ..row.stop
        });
        Timetable {
            stops: stops.collect(),
            ..self.timetable
        }
    }

    pub fn read(&mut self) {
        while self.words.good() && self.fault.is_none() && !self.end {
            let line = self.words.line();
            if line.contains("___________________") {
                self.skip_train_label();
            } else if line.is_empty() {
                break;
            }
            self.word();
            self.timetable.train.clone_from(&self.s);
            while self.word() {
                if self.read_train_row() {
                    break;
                }
            }
            self.read_header();
            self.read_stops();
        }
    }

    fn word(&mut self) -> bool {
        self.words.word(&mut self.s)
    }

    /// Reads words, at least one, until one is right or there are no more.
    fn until(&mut self, right: impl Fn(&str) -> bool) {
        loop {
            self.word();
            if right(&self.s) || self.words.fail {
                return;
            }
        }
    }

    fn until_word(&mut self, word: &str) {
        self.until(|s| s == word);
    }

    /// Reads words until one has the part in it, none if the last one has it.
    fn advance_to(&mut self, part: &str) {
        while !self.s.contains(part) && !self.words.fail {
            self.word();
        }
    }

    fn report(diagnostics: &Diagnostics, file: &str, line: u32, message: String) {
        diagnostics.report(Severity::Warning, Location::new(file, line), message);
    }

    fn warn(&self, message: String) {
        Self::report(self.diagnostics, self.file, self.words.line_number(), message);
    }

    /// `[ Rodzaj i numer pociagu |`, after the top of the box.
    fn skip_train_label(&mut self) {
        self.word();
        if self.s == "[" {
            self.word();
            if self.s == "Rodzaj" {
                self.until_word("|");
            }
        }
    }

    /// A row of the first box by the word read from it. True at the line under the box.
    fn read_train_row(&mut self) -> bool {
        if self.s.contains("_______|") {
            return true;
        }
        match self.s.as_str() {
            "Kategoria" => {
                self.until_word("|");
                self.words.word(&mut self.timetable.category);
            }
            "Nazwa" => {
                self.until_word("|");
                self.words.word(&mut self.timetable.label);
            }
            "Flagi" => {
                let under_box = self.read_header_flags();
                // the words of this row don't count as the word read last
                "Flagi".clone_into(&mut self.s);
                return under_box;
            }
            _ => {}
        }
        false
    }

    /// The flags up to the closing bracket. True if a row without one ran into the line under the box.
    fn read_header_flags(&mut self) -> bool {
        self.until_word("|");
        while self.word() {
            if self.s.starts_with('[') {
                let train = &self.timetable.train;
                self.warn(format!("row \"Flagi\" of {train} without the closing bracket"));
                return self.s.contains("_______|");
            }
            let entries = self.s.strip_suffix(']').unwrap_or(&self.s);
            let line = self.words.line_number();
            let mut report = |message| Self::report(self.diagnostics, self.file, line, message);
            for entry in entries.split(',').filter(|entry| !entry.is_empty()) {
                if !self.timetable.flags.read(entry, &mut report) {
                    let train = &self.timetable.train;
                    report(format!("unknown flag \"{entry}\" in row \"Flagi\" of {train}"));
                }
            }
            if self.s.ends_with(']') {
                break;
            }
        }
        false
    }

    fn read_header(&mut self) {
        self.until_word("[");
        while self.word() && self.s == "|" {}
        if self.s != "|" {
            self.timetable.from = StationName::new(self.s.as_str());
        } else {
            self.fault = Some(Fault::NoRelation);
        }
        self.until_word("Relacja");
        self.until_word("|");
        let mut to = String::new();
        if self.words.word(&mut to) {
            self.timetable.to = StationName::new(to);
        }
        self.until_word("Wymagany");
        while self.word() && self.s != "|" {}
        self.word();
        let percent = self.s.split('%').next().unwrap_or_default();
        self.timetable.brake_percent = decimal(percent);
        self.until_word("Seria");
        self.until_word("|");
        self.words.word(&mut self.timetable.engine);
        self.words.number(&mut self.timetable.load);
        self.until(|s| s.contains("[______________"));
    }

    fn read_stops(&mut self) {
        // the flags of the header hold from the start
        if let Some(first) = self.rows.first_mut() {
            first.stop.flags = self.timetable.flags;
        }
        self.channel = None;
        while !self.words.fail && !self.end {
            if self.rows.len() > MOST_STOPS {
                // one with the end of the file where its bottom should be is cut short, not too long
                if !self.words.nothing_left() {
                    self.fault = Some(Fault::TooLong);
                }
                break;
            }
            let previous = self.rows.last().cloned().unwrap_or_default();
            // in the list from the start, as the changes of the speed go back to the rows without one
            self.rows.push(Row::default());
            let mut row = Row::default();
            self.read_arrival_row(&mut row, &previous);
            self.read_departure_row(&mut row, &previous);
            self.read_separator();
            if let Some(last) = self.rows.last_mut() {
                row.speed = last.speed;
                *last = row;
            }
        }
        if !self.end && self.fault.is_none() {
            self.fault = Some(Fault::Truncated);
        }
    }

    /// The column with the speed: a number, the line which ends a speed, or nothing.
    fn read_speed(&mut self) {
        if self.s.contains("|_____|") {
            let speed = self.speed as f32;
            for row in self.rows.iter_mut().rev() {
                if row.speed != -1.0 {
                    break;
                }
                row.speed = speed;
            }
        } else {
            self.word();
            if !self.s.contains('|') {
                self.speed = decimal(&self.s);
            }
        }
        self.advance_to("|");
    }

    /// The time in the word read last. A number without the hour is in the hour before.
    fn read_time(&self, previous: i32, time: &mut (i32, f32)) {
        *time = match self.s.split_once('.') {
            Some((hour, minute)) => (whole(hour), decimal(minute) as f32),
            None => (previous, decimal(&self.s) as f32),
        };
    }

    fn read_ride(&mut self, row: &mut Row) {
        self.until(|s| s != "|");
        if self.s != "]" {
            row.stop.ride = decimal(&self.s) as f32;
        }
    }

    /// The first row of a stop: its place, its name and the arrival.
    fn read_arrival_row(&mut self, row: &mut Row, previous: &Row) {
        self.until_word("[");
        if self.s == "[" {
            self.word();
        } else {
            self.fault = Some(Fault::NoRow);
        }
        if !self.s.contains('|') {
            row.stop.km = decimal(&self.s) as f32;
            self.word();
        }
        self.read_speed();
        let mut name = String::new();
        if self.words.word(&mut name) {
            row.stop.station = StationName::new(name);
        }
        self.until(|s| s == "1" || s == "2");
        row.stop.tracks = whole(&self.s);
        self.word();
        if self.s != "|" {
            self.read_time(previous.arrival.0, &mut row.arrival);
        }
        self.read_ride(row);
    }

    /// The second row of a stop: what the station has, and the departure.
    fn read_departure_row(&mut self, row: &mut Row, previous: &Row) {
        self.until_word("[");
        self.word();
        if !self.s.contains('|') {
            self.word();
        }
        self.read_speed();
        let mut ware = String::new();
        self.word();
        while !(self.s == "1" || self.s == "2" || self.words.fail) {
            ware.push_str(&self.s);
            self.word();
        }
        row.stop.flags = previous.stop.flags;
        let line = self.words.line_number();
        row.stop.ware = take_flags(&mut row.stop.flags, &ware, self.diagnostics, self.file, line);
        row.stop.technical = row.stop.ware.contains("pt");
        row.stop.radio_channel = choose_channel(&row.stop.ware, &mut self.channel);
        row.stop.tracks = whole(&self.s);
        self.word();
        if self.s != "|" {
            self.read_time(previous.departure.0, &mut row.departure);
        } else {
            // the delay is counted by it, at the last stop as well
            row.departure = row.arrival;
        }
        self.read_ride(row);
    }

    /// The line under a stop, or the bottom of the table.
    fn read_separator(&mut self) {
        self.until(|s| s.contains('['));
        if !self.s.contains("_|_") {
            self.word();
        }
        if !self.s.contains('|') {
            self.word();
        }
        self.read_speed();
        self.advance_to("]");
        if self.s.contains("_|_") {
            self.end = true;
        }
    }
}

/// Takes the service flags out of the station ware.
pub(super) fn take_flags(
    flags: &mut ServiceFlags,
    ware: &str,
    diagnostics: &Diagnostics,
    file: &str,
    line: u32,
) -> String {
    flags.take_from(ware, &mut |message| {
        diagnostics.report(Severity::Warning, Location::new(file, line), message);
    })
}
