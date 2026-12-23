// SPDX-License-Identifier: MPL-2.0
//! The tables of a report, for a spreadsheet: parted by semicolons, as those of Polish programs, in UTF-8 with its mark.

use super::{Report, clock};
use crate::drive::Outcome;

/// Which table. Each is a file of its own, so that a spreadsheet has one heading over each column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Table {
    /// The score, where the points went, and what the drive came to.
    Summary,
    /// The stops.
    Stops,
    /// What happened.
    Events,
    /// The speed along the way.
    Speed,
}

impl Table {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Summary, Self::Stops, Self::Events, Self::Speed];
}

fn cell(text: &str) -> String {
    // names come from files of others: a cell mustn't be read as a formula
    let number = text.replace(',', ".").parse::<f64>().is_ok();
    let formula = text.starts_with(['=', '+', '-', '@', '\t', '\r']) && !number;
    format!(
        "\"{}{}\"",
        if formula { "'" } else { "" },
        text.replace('"', "\"\"")
    )
}

impl Report<'_> {
    /// A table as the text of a file.
    pub fn csv(&self, table: Table) -> String {
        let (headings, rows) = match table {
            Table::Summary => self.summary(),
            Table::Stops => self.stops(),
            Table::Events => self.events(),
            Table::Speed => self.speeds(),
        };
        let headings = headings.iter().map(|key| self.say(key)).collect();
        // the mark tells spreadsheets that the text is UTF-8
        let mut text = String::from("\u{feff}");
        for row in std::iter::once(headings).chain(rows) {
            let cells: Vec<_> = row.iter().map(|text| cell(text)).collect();
            text.push_str(&cells.join(";"));
            text.push_str("\r\n");
        }
        text
    }

    fn summary(&self) -> (Vec<&'static str>, Vec<Vec<String>>) {
        let headings = vec!["report.section", "report.what", "report.value", "report.unit"];
        let section = |key| self.say(key);
        let points = self.score();
        let score = points.as_ref().map_or_else(
            || self.say("report.no_score"),
            |score| self.number(score.points, 0),
        );
        let mut rows = vec![vec![
            section("report.score"),
            self.say("report.score"),
            score,
            String::new(),
        ]];
        for lost in points.iter().flat_map(|score| &score.lost) {
            let points = self.number(-lost.points, 1);
            rows.push(vec![
                section("report.lost"),
                self.say(lost.rule.key()),
                points,
                String::new(),
            ]);
        }
        for fact in self.facts() {
            rows.push(vec![
                section("report.summary"),
                self.say(fact.key),
                fact.value,
                fact.unit.to_owned(),
            ]);
        }
        (headings, rows)
    }

    /// The table of the stops, also for the page.
    pub(super) fn stops(&self) -> (Vec<&'static str>, Vec<Vec<String>>) {
        let headings = vec![
            "report.train",
            "report.station",
            "report.planned_arrival",
            "report.arrival",
            "report.planned_departure",
            "report.departure",
            "report.late",
            "report.stop_error",
            "report.remark",
        ];
        let time = |second: Option<f64>| second.map(clock).unwrap_or_default();
        let rows = self.log.stops.iter().map(|stop| {
            let late = stop
                .late()
                .map(|late| self.number(late / 60.0, 1))
                .unwrap_or_default();
            let short = stop
                .short_of_stop
                .map(|metres| self.number(f64::from(metres), 1))
                .unwrap_or_default();
            let remark = match stop.outcome {
                Outcome::Stopped => String::new(),
                Outcome::LeftEarly => self.say("report.left_early"),
                Outcome::Missed => self.say("report.missed"),
            };
            vec![
                stop.train.clone(),
                stop.station.clone(),
                time(stop.planned_arrival),
                time(stop.arrived),
                time(stop.planned_departure),
                time(stop.departed),
                late,
                short,
                remark,
            ]
        });
        (headings, rows.collect())
    }

    /// The table of what happened, also for the page.
    pub(super) fn events(&self) -> (Vec<&'static str>, Vec<Vec<String>>) {
        let headings = vec!["report.time", "report.kilometre", "report.event"];
        let rows = self.log.events.iter().map(|event| {
            let km = self.number(event.km, 1);
            vec![clock(event.second_of_day), km, event.what.text(self.language)]
        });
        (headings, rows.collect())
    }

    fn speeds(&self) -> (Vec<&'static str>, Vec<Vec<String>>) {
        let headings = vec!["report.kilometre", "report.speed", "report.limit"];
        let rows = self.log.trace.points().iter().map(|point| {
            let limit = point
                .limit_kmh
                .map(|limit| self.number(f64::from(limit), 0))
                .unwrap_or_default();
            vec![
                self.number(point.km, 3),
                self.number(f64::from(point.speed_kmh), 1),
                limit,
            ]
        });
        (headings, rows.collect())
    }
}
