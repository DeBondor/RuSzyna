// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (LOG_CHECKS)
//! The checks of the log of the program.

use regex::{Captures, Regex};

use super::{Check, Found, Pattern};

const HIT: &str = r"bufferstop: (\S+) hit the buffer stop of (\S+) \((\w+)\) at (\d+) km/h: ([\w ]+), stop deformed ([\d.]+) m, peak (\d+) kN, slid ([\d.]+) m, absorber ([\d.]+) m, end crushed ([\d.]+) m";
const OVERLAP: &str = r"derailment: the bodies overlap by up to ([\d.]+) m(?: \((.*?)\))? over the last second, ([\d.]+) m now(, all at rest)?";

pub(super) fn judge(check: &Check, log: &str) -> Found {
    let found = match check {
        Check::LogContains { pattern } => contains(log, pattern),
        Check::LogLacks { pattern, before } => lacks(log, pattern, before.as_ref()),
        Check::NoOverlap {
            max_transient,
            max_at_rest,
        } => no_overlap(log, *max_transient, *max_at_rest),
        Check::Bufferstop { .. } => buffer_stop(log, check),
        _ => Err("not a check of the log".to_owned()),
    };
    found.unwrap_or_else(|fault| (false, fault))
}

type Judged = Result<Found, String>;

fn contains(log: &str, pattern: &Pattern) -> Judged {
    let line = log.lines().find(|line| pattern.0.is_match(line));
    let line = line.ok_or_else(|| format!("no log line matches /{}/", pattern.0))?;
    Ok((true, format!("log: {}", line.trim())))
}

fn lacks(log: &str, pattern: &Pattern, before: Option<&Pattern>) -> Judged {
    let mut lines: Vec<_> = log.lines().collect();
    let mut place = String::new();
    if let Some(before) = before {
        let end = lines.iter().position(|line| before.0.is_match(line));
        lines.truncate(end.ok_or_else(|| format!("no log line matches /{}/", before.0))?);
        place = format!(" before the line matching /{}/", before.0);
    }
    let mut found = lines.iter().filter(|line| pattern.0.is_match(line));
    Ok(match found.next() {
        Some(first) => {
            let count = found.count() + 1;
            (
                false,
                format!(
                    "{count} log line(s) match /{}/{place}, first: {}",
                    pattern.0,
                    first.trim()
                ),
            )
        }
        None => (true, format!("no log line matches /{}/{place}", pattern.0)),
    })
}

fn number(found: &Captures<'_>, group: usize) -> f64 {
    found
        .get(group)
        .and_then(|text| text.as_str().parse().ok())
        .unwrap_or(0.0)
}

fn word<'l>(found: &Captures<'l>, group: usize) -> &'l str {
    found.get(group).map_or("", |text| text.as_str())
}

fn joined(detail: String, faults: Vec<String>) -> Found {
    if faults.is_empty() {
        (true, detail)
    } else {
        (false, format!("{detail}: {}", faults.join("; ")))
    }
}

fn no_overlap(log: &str, transient: f64, at_rest: f64) -> Judged {
    let pattern = Regex::new(OVERLAP).map_err(|error| error.to_string())?;
    let lines: Vec<_> = log.lines().filter_map(|line| pattern.captures(line)).collect();
    let worst = lines
        .iter()
        .max_by(|one, other| number(one, 1).total_cmp(&number(other, 1)));
    let worst = worst.ok_or("the log has no line on the overlap of the bodies")?;
    let which = Some(word(worst, 2)).filter(|which| !which.is_empty());
    let detail = format!(
        "most {:.2} m{}",
        number(worst, 1),
        which.map(|which| format!(" ({which})")).unwrap_or_default()
    );
    let rest = lines.iter().rev().find(|line| line.get(4).is_some());
    let rest = number(
        rest.ok_or_else(|| format!("{detail}, the vehicles never all came to rest"))?,
        3,
    );
    let mut faults = Vec::new();
    if number(worst, 1) > transient {
        faults.push(format!("over {transient} m on the way"));
    }
    if rest > at_rest {
        faults.push(format!("over {at_rest} m at rest"));
    }
    Ok(joined(format!("{detail}, {rest:.2} m at rest"), faults))
}

fn buffer_stop(log: &str, check: &Check) -> Judged {
    let Check::Bufferstop {
        vehicle,
        track,
        outcome,
        min_speed,
        max_speed,
        min_deformed,
        max_deformed,
        min_slid,
        max_slid,
        min_crushed,
        max_crushed,
        max_peak,
    } = check
    else {
        return Err("not a check of a buffer stop".to_owned());
    };
    let whole = |error: regex::Error| error.to_string();
    let pattern = Regex::new(HIT).map_err(whole)?;
    let wanted = vehicle.as_deref().unwrap_or(r"\S+");
    let name = Regex::new(&format!("^(?:{wanted})$")).map_err(whole)?;
    let fits = |hit: &Captures<'_>| {
        name.is_match(word(hit, 1))
            && track
                .as_ref()
                .is_none_or(|track| word(hit, 2).to_lowercase() == track.to_lowercase())
    };
    let hit = log.lines().filter_map(|line| pattern.captures(line)).find(fits);
    let hit = hit.ok_or_else(|| {
        let track = track
            .as_ref()
            .map(|track| format!(" on {track}"))
            .unwrap_or_default();
        format!("no buffer stop hit of /{wanted}/{track} in the log")
    })?;
    let [speed, deformed, peak, slid, crushed] = [4, 6, 7, 8, 10].map(|group| number(&hit, group));
    let detail = format!(
        "{} hit the {} stop of {} at {speed} km/h: {}, stop deformed {deformed:.2} m, peak {peak} kN, slid {slid:.2} m, end crushed \
         {crushed:.2} m",
        word(&hit, 1),
        word(&hit, 3),
        word(&hit, 2),
        word(&hit, 5)
    );
    let mut faults = Vec::new();
    if let Some(outcome) = outcome
        && word(&hit, 5).replace(' ', "_") != outcome.replace(' ', "_")
    {
        faults.push(format!("wanted {outcome}"));
    }
    for (value, low, high, name) in [
        (speed, min_speed, max_speed, "speed"),
        (deformed, min_deformed, max_deformed, "deformation"),
        (slid, min_slid, max_slid, "slide"),
        (crushed, min_crushed, max_crushed, "crush"),
        (peak, &None, max_peak, "peak"),
    ] {
        faults.extend(
            low.filter(|low| value < *low)
                .map(|low| format!("{name} under {low}")),
        );
        faults.extend(
            high.filter(|high| value > *high)
                .map(|high| format!("{name} over {high}")),
        );
    }
    Ok(joined(detail, faults))
}
