// SPDX-License-Identifier: MPL-2.0
//! The report for whoever helps: everything of the computer, the game and the last run which may matter, as a text. The names of
//! the user, of the computer and of the player, addresses and codes of sessions are taken out.

use std::fmt::Write;

use super::{Diagnosis, Subject};
use crate::addons::AddonsView;
use crate::find;
use crate::run::{LastLog, Scrubber, crash_reports, failed_runs, last_classic_log, last_log};
use crate::settings::Settings;
use crate::text::{Language, Level, Result};

/// How much of the end of a log is given.
const LINES: usize = 300;
/// The most lines with errors.
const ERRORS: usize = 100;

/// Makes the report, in English but for what the player was told, which is in `language` as well. `player` is the name of their
/// profile.
pub fn report(
    subject: &Subject<'_>,
    diagnosis: &Diagnosis,
    settings: &Settings,
    player: &str,
    language: Language,
) -> Result<String> {
    let mut out = String::new();
    // writing into a text doesn't fail
    let _ = writeln!(
        out,
        "RuSzyna {} ({})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS
    );
    let _ = writeln!(
        out,
        "game program: {}",
        if subject.program.is_some() {
            "found"
        } else {
            "missing"
        }
    );
    for line in subject.hardware.lines() {
        let _ = writeln!(out, "{line}");
    }

    head(&mut out, "MaSzyna");
    if let Some(game) = subject.game {
        let check = find::check(game);
        let _ = writeln!(out, "folder: {}", game.display());
        let _ = writeln!(
            out,
            "version: {}",
            check.version.line().unwrap_or_else(|| "unknown".to_owned())
        );
        let _ = writeln!(
            out,
            "sceneries: {}, original program: {}",
            check.sceneries, check.has_program
        );
    } else {
        let _ = writeln!(out, "not chosen");
    }

    head(&mut out, "Findings");
    for finding in &diagnosis.findings {
        let level = match finding.notice.level {
            Level::Fault => "FAULT",
            Level::Warning => "warning",
            Level::Note => "note",
        };
        let message = &finding.notice.message;
        let _ = writeln!(out, "{level}: [{}] {}", message.key, message.en);
        if language != Language::English {
            let _ = writeln!(out, "    {}", message.text(language));
        }
    }

    head(&mut out, "Add-ons");
    match subject.store.map(AddonsView::new).transpose()? {
        None => {
            let _ = writeln!(out, "in use by another program");
        }
        Some(view) => {
            for addon in &view.addons {
                let (on, short) = (
                    if addon.enabled { "on" } else { "off" },
                    addon.content.get(..12).unwrap_or_default(),
                );
                let _ = writeln!(
                    out,
                    "{on} {} {} ({}), {} files, {} scripts, {short}",
                    addon.id, addon.version, addon.name, addon.files, addon.scripts
                );
            }
            let _ = writeln!(
                out,
                "hidden files: {}, harmless overlaps: {}",
                view.hidden, view.harmless
            );
        }
    }

    head(&mut out, "Settings which differ from the usual");
    let _ = writeln!(out, "{}", settings.to_toml().trim_end());

    let logs = subject.folders.logs()?;
    let failed = failed_runs(&logs);
    if !failed.is_empty() {
        head(&mut out, "Failed runs");
        for run in &failed {
            let mark = &run.mark;
            let _ = writeln!(
                out,
                "{} build {}, reached {:?}, {}, scenery {}, safe mode {}",
                crate::date::stamp(mark.started),
                mark.build,
                mark.phase,
                mark.renderer,
                mark.scenery,
                mark.safe_mode.word()
            );
        }
    }
    let crashes = crash_reports(&logs)?;
    if !crashes.is_empty() {
        head(&mut out, "Crash reports which are kept");
        for one in &crashes {
            let _ = writeln!(
                out,
                "{} {} signature {}",
                one.id,
                crate::date::stamp(one.at),
                one.signature
            );
        }
    }
    if let Some(crash) = &diagnosis.crash {
        head(&mut out, "Last crash");
        let _ = writeln!(out, "{} build {}", crate::date::stamp(crash.at), crash.build);
        let _ = writeln!(out, "{}\nat {}\n{}", crash.message, crash.place, crash.trace);
    }
    log(&mut out, "Log", last_log(&logs));
    log(
        &mut out,
        "Log of the original",
        subject.game.and_then(last_classic_log),
    );
    // at the end once more over everything, so that nothing personal gets by whatever is added above
    Ok(Scrubber::of_this_computer().also(player).clean(&out))
}

fn head(out: &mut String, title: &str) {
    let _ = writeln!(out, "\n== {title} ==");
}

fn log(out: &mut String, title: &str, log: Option<LastLog>) {
    let Some(log) = log else {
        return;
    };
    head(out, title);
    let _ = writeln!(out, "written {}", crate::date::stamp(log.at));
    if !log.errors.is_empty() {
        let _ = writeln!(out, "-- errors: {}, the first of them:", log.errors.len());
        for line in log.errors.iter().take(ERRORS) {
            let _ = writeln!(out, "{line}");
        }
    }
    let from = log.lines.len().saturating_sub(LINES);
    let _ = writeln!(out, "-- the end:");
    for line in log.lines.iter().skip(from) {
        let _ = writeln!(out, "{line}");
    }
}
