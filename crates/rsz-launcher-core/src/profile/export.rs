// SPDX-License-Identifier: MPL-2.0
//! The log of the drives as a file, for a school or for the player's own tables. No name is in it unless the player wants it.

use serde::{Deserialize, Serialize};

use super::{Drive, Statistics, statistics};
use crate::date::stamp;
use crate::text::{Language, Message, Value, say};

/// What the file is to be.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// A page to read and to print.
    #[default]
    Html,
    /// A table for a spreadsheet, parted by semicolons as those of Polish programs.
    Csv,
}

/// Makes the file. `name` is that of the player, if they want it in there.
pub fn export(drives: &[Drive], name: Option<&str>, format: ExportFormat, language: Language) -> String {
    match format {
        ExportFormat::Html => html(drives, name, language),
        ExportFormat::Csv => csv(drives, language),
    }
}

fn headings() -> [Message; 9] {
    [
        say!("export.began"),
        say!("export.time"),
        say!("export.scenery"),
        say!("export.train"),
        say!("export.vehicle"),
        say!("export.kilometres"),
        say!("export.on_time"),
        say!("export.mistakes"),
        say!("export.score"),
    ]
}

fn duration(seconds: u64) -> String {
    format!("{}:{:02}", seconds / 3600, seconds / 60 % 60)
}

fn number(value: f64, digits: usize, language: Language) -> String {
    say!("plain", text = Value::Decimal(value, digits))
        .text(language)
        .to_owned()
}

fn cells(drive: &Drive, language: Language) -> [String; 9] {
    let (mistakes, further) = (&drive.mistakes, &drive.further);
    let said = [
        (mistakes.crashed, say!("export.crashed")),
        (
            mistakes.signals_passed > 0,
            say!("export.signals", count = mistakes.signals_passed),
        ),
        (
            mistakes.speeding >= 1.0,
            say!("export.speeding", seconds = Value::Decimal(mistakes.speeding, 0)),
        ),
        (
            mistakes.emergency_brakings > 0,
            say!("export.emergency", count = mistakes.emergency_brakings),
        ),
        (
            mistakes.hard_couplings > 0,
            say!("export.couplings", count = mistakes.hard_couplings),
        ),
        (
            further.protection_brakings > 0,
            say!("export.protection", count = further.protection_brakings),
        ),
        (further.jolts > 0, say!("export.jolts", count = further.jolts)),
        (
            further.hard_brakings > 0,
            say!("export.hard_brakings", count = further.hard_brakings),
        ),
    ];
    let said = said
        .iter()
        .filter(|(there, _)| *there)
        .map(|(_, message)| message.text(language));
    [
        stamp(drive.began),
        duration(drive.seconds),
        drive.scenery.clone(),
        drive.train.clone(),
        drive
            .vehicle
            .as_ref()
            .map(|vehicle| vehicle.series.clone())
            .unwrap_or_default(),
        drive
            .kilometres
            .map(|length| number(length, 1, language))
            .unwrap_or_default(),
        if drive.stops.is_empty() {
            String::new()
        } else {
            format!("{}/{}", drive.on_time(), drive.stops.len())
        },
        said.collect::<Vec<_>>().join(", "),
        drive
            .score()
            .map(|score| number(score, 0, language))
            .unwrap_or_default(),
    ]
}

fn csv(drives: &[Drive], language: Language) -> String {
    // names come from files of others: a cell mustn't be read as a formula
    let cell = |text: &str| {
        let formula = text.starts_with(['=', '+', '-', '@', '\t', '\r']) && text.parse::<f64>().is_err();
        format!(
            "\"{}{}\"",
            if formula { "'" } else { "" },
            text.replace('"', "\"\"")
        )
    };
    // the mark tells spreadsheets that the text is UTF-8
    let mut text = String::from("\u{feff}");
    let row = |cells: &mut dyn Iterator<Item = String>| cells.collect::<Vec<_>>().join(";") + "\r\n";
    text.push_str(&row(&mut headings()
        .iter()
        .map(|heading| cell(heading.text(language)))));
    for drive in drives {
        text.push_str(&row(&mut cells(drive, language).iter().map(|text| cell(text))));
    }
    text
}

fn escape(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => clean.push_str("&amp;"),
            '<' => clean.push_str("&lt;"),
            '>' => clean.push_str("&gt;"),
            '"' => clean.push_str("&quot;"),
            '\'' => clean.push_str("&#39;"),
            letter => clean.push(letter),
        }
    }
    clean
}

fn html(drives: &[Drive], name: Option<&str>, language: Language) -> String {
    let say = |message: Message| escape(message.text(language));
    let sums: Statistics = statistics(drives);
    let title = say(say!("export.title"));
    let mut text = format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>\
         body{{font:15px/1.5 system-ui,sans-serif;margin:2em}}table{{border-collapse:collapse;margin:1em 0}}\
         th,td{{border-bottom:1px solid #aaa;padding:.3em .7em;text-align:left}}</style>\n<h1>{title}</h1>\n",
        language.code()
    );
    if let Some(name) = name.filter(|name| !name.is_empty()) {
        text.push_str(&format!("<p>{}</p>\n", escape(name)));
    }
    let length = Value::Decimal(sums.kilometres, 1);
    let sum = say!(
        "export.sum",
        drives = sums.drives,
        kilometres = length,
        time = duration(sums.seconds)
    );
    text.push_str(&format!("<p>{}</p>\n", say(sum)));
    if sums.stops > 0 {
        let share = Value::Decimal(100.0 * f64::from(sums.on_time) / f64::from(sums.stops), 0);
        text.push_str(&format!(
            "<p>{}</p>\n",
            say(say!("export.punctuality", share = share, stops = sums.stops))
        ));
    }
    let mut table = |headings: &[Message], rows: &mut dyn Iterator<Item = Vec<String>>| {
        let heads: String = headings
            .iter()
            .map(|heading| format!("<th>{}", escape(heading.text(language))))
            .collect();
        text.push_str(&format!("<table>\n<tr>{heads}\n"));
        for row in rows {
            let cells: String = row.iter().map(|cell| format!("<td>{}", escape(cell))).collect();
            text.push_str(&format!("<tr>{cells}\n"));
        }
        text.push_str("</table>\n");
    };
    let series = sums.series.iter().map(|series| {
        vec![
            series.name.clone(),
            series.drives.to_string(),
            number(series.kilometres, 1, language),
            duration(series.seconds),
            series.qualification.message().text(language).to_owned(),
        ]
    });
    let heads = [
        say!("export.vehicle"),
        say!("export.drives"),
        say!("export.kilometres"),
        say!("export.time"),
        say!("export.level"),
    ];
    table(&heads, &mut { series });
    table(
        &headings(),
        &mut drives.iter().map(|drive| cells(drive, language).to_vec()),
    );
    text.push_str("</html>\n");
    text
}

impl super::Qualification {
    /// What it is called.
    pub fn message(self) -> Message {
        match self {
            Self::None => say!("qualification.none"),
            Self::Trainee => say!("qualification.trainee"),
            Self::Driver => say!("qualification.driver"),
            Self::Instructor => say!("qualification.instructor"),
        }
    }
}
