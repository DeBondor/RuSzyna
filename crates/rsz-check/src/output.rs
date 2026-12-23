// SPDX-License-Identifier: MPL-2.0
//! The report as text for people and as JSON for programs.

use std::fmt::Write;

use rsz_addon::Language;
use rsz_text::{Location, Severity};
use serde::Serialize;

use crate::fault::{Fault, Hint, Kind};
use crate::report::{Group, Report};
use crate::texts::{count, detail_of, repair, severity, target_of, title_of, word};
use crate::watch::Stage;

/// How much of a report is written as text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextOptions {
    /// The language.
    pub language: Language,
    /// The most groups of one layer.
    pub groups: usize,
    /// The most places told of in one group.
    pub places: usize,
}

impl TextOptions {
    /// A hundred groups of each layer, with three places in each.
    pub fn new(language: Language) -> Self {
        Self {
            language,
            groups: 100,
            places: 3,
        }
    }
}

impl Report {
    /// The report for people to read, the faults put together by what they share.
    pub fn to_text(&self, options: &TextOptions) -> String {
        let language = options.language;
        let mut out = String::new();
        let groups = self.groups();
        for layer in groups.chunk_by(|a, b| a.layer == b.layer) {
            let Some(first) = layer.first() else { continue };
            let is_addon = self
                .layers
                .iter()
                .any(|known| *known.id == *first.layer && known.is_addon);
            let heading = word(if is_addon { "addon" } else { "installation" }, language);
            let _ = match is_addon {
                true => writeln!(out, "== {heading} {} ==\n", first.layer),
                false => writeln!(out, "== {heading} ==\n"),
            };
            for group in layer.iter().take(options.groups) {
                write_group(&mut out, group, options);
            }
            if let Some(more @ 1..) = layer.len().checked_sub(options.groups) {
                let _ = writeln!(out, "... {}\n", count("count.more_groups", more, language));
            }
        }
        if groups.is_empty() {
            let _ = writeln!(out, "{}\n", word("clean", language));
        }
        let checked: Vec<String> = self
            .checked
            .iter()
            .map(|(stage, files)| count(counted_stage(*stage), *files, language))
            .collect();
        if !checked.is_empty() {
            let _ = writeln!(out, "{}: {}", word("checked", language), checked.join(", "));
        }
        let counts = [
            (Severity::Error, "count.errors"),
            (Severity::Warning, "count.warnings"),
            (Severity::Info, "count.infos"),
        ]
        .map(|(level, key)| count(key, self.count(level, None), language));
        let _ = writeln!(out, "{}: {}", word("total", language), counts.join(", "));
        if self.left_out > 0 {
            let _ = writeln!(out, "{} {}", word("left_out", language), self.left_out);
        }
        if !self.complete {
            let _ = writeln!(out, "{}", word("stopped", language));
        }
        out
    }

    /// The report for programs, on one line. Texts are in the language; everything else stays the same in all of them.
    pub fn to_json(&self, language: Language) -> serde_json::Result<String> {
        serde_json::to_string(&JsonReport::new(self, language))
    }
}

fn counted_stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Vehicles => "count.vehicles",
        Stage::Models => "count.models",
        Stage::Sceneries => "count.sceneries",
        Stage::Tracks => "count.tracks",
        Stage::Materials => "count.materials",
        Stage::Textures => "count.textures",
    }
}

fn write_group(out: &mut String, group: &Group<'_>, options: &TextOptions) {
    let language = options.language;
    let Some(first) = group.faults.first() else { return };
    let _ = writeln!(
        out,
        "[{}] {}  ({}, {})",
        severity(group.severity, language),
        title_of(first, language),
        count("count.places", group.faults.len(), language),
        count("count.files", group.files, language),
    );
    for fault in group.faults.iter().take(options.places) {
        let _ = write!(out, "    {}", fault.at);
        for from in &fault.included_from {
            let _ = write!(out, " < {from}");
        }
        // what differs from the title
        let is_shared = group.kind.is_missing() || fault.target == first.target;
        if !is_shared {
            let _ = write!(out, ": {}", target_of(fault, language));
        }
        if !fault.detail.is_empty() {
            let _ = write!(out, " [{}]", detail_of(fault, language));
        }
        if !fault.users.is_empty() {
            let _ = write!(out, " ({} {})", word("used_by", language), fault.users.join(", "));
        }
        out.push('\n');
    }
    if let Some(more @ 1..) = group.faults.len().checked_sub(options.places) {
        let _ = writeln!(out, "    ... {}", count("count.more_places", more, language));
    }
    let _ = writeln!(
        out,
        "    {}: {}\n",
        word("repair", language),
        repair(first, language)
    );
}

#[derive(Serialize)]
struct JsonReport<'r> {
    /// Changes when a field gets another meaning.
    format: u32,
    complete: bool,
    left_out: u64,
    layers: Vec<JsonLayer<'r>>,
    checked: Vec<JsonStage>,
    groups: Vec<JsonGroup<'r>>,
}

#[derive(Serialize)]
struct JsonLayer<'r> {
    id: &'r str,
    addon: bool,
    errors: usize,
    warnings: usize,
    notes: usize,
}

#[derive(Serialize)]
struct JsonStage {
    stage: &'static str,
    files: usize,
}

#[derive(Serialize)]
struct JsonGroup<'r> {
    layer: &'r str,
    kind: &'static str,
    severity: &'static str,
    title: String,
    repair: String,
    files: usize,
    count: u64,
    faults: Vec<JsonFault<'r>>,
}

#[derive(Serialize)]
struct JsonFault<'r> {
    file: &'r str,
    line: u32,
    severity: &'static str,
    /// Always in English, as the parsers say it.
    target: &'r str,
    /// The key of the message, if it has one: the same in every language and version.
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<&'static str>,
    /// The target in the language, where it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "str::is_empty")]
    detail: &'r str,
    /// The detail in the language, where it differs.
    #[serde(skip_serializing_if = "Option::is_none")]
    explained: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    similar: Option<&'r str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    elsewhere: Option<&'r str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    included_from: Vec<JsonPlace<'r>>,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    needed_by: &'r [String],
    count: u32,
}

#[derive(Serialize)]
struct JsonPlace<'r> {
    file: &'r str,
    line: u32,
}

/// The names of the severities never change, as those of the kinds.
fn level(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Info => "note",
    }
}

impl<'r> JsonReport<'r> {
    fn new(report: &'r Report, language: Language) -> Self {
        Self {
            format: 1,
            complete: report.complete,
            left_out: report.left_out,
            layers: report
                .layers
                .iter()
                .map(|layer| JsonLayer {
                    id: &layer.id,
                    addon: layer.is_addon,
                    errors: report.count(Severity::Error, Some(&layer.id)),
                    warnings: report.count(Severity::Warning, Some(&layer.id)),
                    notes: report.count(Severity::Info, Some(&layer.id)),
                })
                .collect(),
            checked: report
                .checked
                .iter()
                .map(|(stage, files)| JsonStage {
                    stage: Stage::key(*stage),
                    files: *files,
                })
                .collect(),
            groups: report
                .groups()
                .into_iter()
                .filter_map(|group| JsonGroup::new(group, language))
                .collect(),
        }
    }
}

impl<'r> JsonGroup<'r> {
    fn new(group: Group<'r>, language: Language) -> Option<Self> {
        let first = *group.faults.first()?;
        Some(Self {
            layer: group.layer,
            kind: Kind::key(group.kind),
            severity: level(group.severity),
            title: title_of(first, language),
            repair: repair(first, language),
            files: group.files,
            count: group.count,
            faults: {
                let faults = group.faults.into_iter();
                faults.map(|fault| JsonFault::new(fault, language)).collect()
            },
        })
    }
}

impl<'r> JsonFault<'r> {
    fn new(fault: &'r Fault, language: Language) -> Self {
        let place = |at: &'r Location| JsonPlace {
            file: &at.file,
            line: at.line,
        };
        Self {
            file: &fault.at.file,
            line: fault.at.line,
            severity: level(fault.severity),
            target: &fault.target,
            key: fault.phrase.as_ref().map(|phrase| phrase.key),
            message: Some(target_of(fault, language)).filter(|message| *message != fault.target),
            detail: &fault.detail,
            explained: Some(detail_of(fault, language)).filter(|detail| *detail != fault.detail),
            similar: match &fault.hint {
                Some(Hint::Similar(name)) => Some(name),
                _ => None,
            },
            elsewhere: match &fault.hint {
                Some(Hint::Elsewhere(path)) => Some(path),
                _ => None,
            },
            included_from: fault.included_from.iter().map(place).collect(),
            needed_by: &fault.users,
            count: fault.count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Watch, check, testing::Game};

    fn report() -> Report {
        let game = Game::new(&[("scenery/a.scn", "include gone.inc end")])
            .with_addon(&[("scenery/b.scn", "node -1 0 h model 0 0 0 0 house none endmodel")]);
        check(&game.vfs(), &Options::default(), &Watch::default()).unwrap()
    }

    #[test]
    fn text_is_in_both_languages_and_keeps_layers_apart() {
        let polish = report().to_text(&TextOptions::new(Language::Polish));
        let places = [
            "== Dodatek addon ==",
            "Brak modelu „house”",
            "scenery/b.scn:1",
            "== Instalacja MaSzyny ==",
            "„gone.inc”",
        ];
        let places = places.map(|text| polish.find(text).unwrap_or_else(|| panic!("{text} in {polish}")));
        assert!(places.is_sorted(), "{polish}");
        let english = report().to_text(&TextOptions {
            groups: 0,
            ..TextOptions::new(Language::English)
        });
        assert!(english.contains("1 more group isn't shown"), "{english}");
        let clean = Report {
            complete: true,
            ..Report::default()
        };
        assert!(
            clean
                .to_text(&TextOptions::new(Language::English))
                .starts_with("Nothing wrong")
        );
    }

    #[test]
    fn json_has_the_places_and_the_advice() {
        let json = report().to_json(Language::English).unwrap();
        let json: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(json["layers"][1]["id"], "addon");
        assert_eq!(json["layers"][1]["errors"], 1);
        let group = &json["groups"][0];
        assert_eq!(
            (&group["kind"], &group["layer"]),
            (&"missing_model".into(), &"addon".into())
        );
        assert_eq!(group["faults"][0]["line"], 1);
        assert_eq!(group["faults"][0]["needed_by"][0], "b.scn");
        assert_eq!(json["groups"][1]["kind"], "missing_include");
    }
}
