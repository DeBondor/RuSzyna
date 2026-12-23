// SPDX-License-Identifier: MPL-2.0
//! The score of a drive. The rules are in [`RULES`], in words; the numbers are the same as those by which the launcher marks the
//! drives of its log, with the comfort added.

use serde::{Deserialize, Serialize};

use super::DriveLog;

/// A drive shorter than this has no score \[km\].
const SHORTEST: f64 = 0.1;

/// The rules in the order they are told: the keys of their texts, see [`text`](crate::text::text).
pub const RULES: [&str; 10] = [
    "rule.start",
    "rule.derailed",
    "rule.signals",
    "rule.speeding",
    "rule.emergency",
    "rule.vigilance",
    "rule.couplings",
    "rule.punctuality",
    "rule.comfort",
    "rule.none",
];

/// A rule which takes points away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rule {
    /// The train left the rails.
    Derailed,
    /// Signals passed at stop.
    Signals,
    /// Too fast.
    Speeding,
    /// Emergency brakings.
    EmergencyBraking,
    /// Brakings of the train protection.
    Vigilance,
    /// Hard couplings.
    Couplings,
    /// Late, early and missed stops.
    Punctuality,
    /// Jolts and hard brakings.
    Comfort,
}

impl Rule {
    /// The key of its text.
    pub fn key(self) -> &'static str {
        match self {
            Self::Derailed => "rule.derailed",
            Self::Signals => "rule.signals",
            Self::Speeding => "rule.speeding",
            Self::EmergencyBraking => "rule.emergency",
            Self::Vigilance => "rule.vigilance",
            Self::Couplings => "rule.couplings",
            Self::Punctuality => "rule.punctuality",
            Self::Comfort => "rule.comfort",
        }
    }
}

/// What a rule took away.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lost {
    /// The rule.
    pub rule: Rule,
    /// The points.
    pub points: f64,
}

/// The score of a drive, and where the points went.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    /// 0 to 100.
    pub points: f64,
    /// What was lost, only the rules which took something. Together it can be more than 100.
    pub lost: Vec<Lost>,
}

impl Score {
    /// Marks a drive. Nothing for one which is too short.
    pub fn of(log: &DriveLog) -> Option<Self> {
        if log.kilometres <= SHORTEST {
            return None;
        }
        if log.derailed {
            let lost = Lost {
                rule: Rule::Derailed,
                points: 100.0,
            };
            return Some(Self {
                points: 0.0,
                lost: vec![lost],
            });
        }
        let (stops, on_time) = log.punctuality();
        let late = stops - on_time;
        let lost: Vec<_> = [
            (Rule::Signals, f64::from(log.signals_passed) * 40.0),
            (Rule::Speeding, (log.speeding_seconds / 10.0).min(40.0)),
            (Rule::EmergencyBraking, f64::from(log.emergency_brakings) * 5.0),
            (Rule::Vigilance, f64::from(log.protection_brakings) * 5.0),
            (Rule::Couplings, f64::from(log.hard_couplings) * 5.0),
            (Rule::Punctuality, 20.0 * late as f64 / stops.max(1) as f64),
            (
                Rule::Comfort,
                (f64::from(log.jolts) + f64::from(log.hard_brakings)).min(10.0),
            ),
        ]
        .into_iter()
        .filter(|(_, points)| *points > 0.0)
        .map(|(rule, points)| Lost { rule, points })
        .collect();
        let sum: f64 = lost.iter().map(|lost| lost.points).sum();
        Some(Self {
            points: (100.0 - sum).max(0.0),
            lost,
        })
    }
}
