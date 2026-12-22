// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/bufferstop.cpp
//! The automatic rule: a model of a stop at a free track end.

use super::StopKind;
use super::attribute::{read_number, trimmed};
use crate::num::clamp;
use rsz_core::math;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A model counts for a free end within this distance of it, across and along, m.
pub const MODEL_REACH: f64 = 3.0;
/// The setback a model gives is kept within this, m.
pub const MODEL_SETBACK_LIMIT: f64 = 1.0;

/// What a model is a stop by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StopModel {
    pub kind: StopKind,
    /// Where the face of the stop lies from the origin of the model towards the track, m.
    pub face: f64,
}

/// A pattern of the file name of a model (without the folders and the extension, lower case; `*` matches anything), and what
/// kind of stop it is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModelRule {
    pub pattern: String,
    /// `None` for an excluded pattern: never a stop, whatever comes after it.
    pub stop: Option<StopModel>,
}

/// What's wrong with a line of the rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum RuleFaultKind {
    #[error("no kind of a buffer stop: expected rigid, buffered, hydraulic or friction")]
    UnknownKind,
    #[error("the face of the stop has to be a number of metres")]
    NotANumber,
}

/// A line of the rules left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("line {line}: {kind}")]
pub struct RuleFault {
    /// From 1.
    pub line: usize,
    pub kind: RuleFaultKind,
}

/// The models of the stops of the bundled data.
pub fn default_rules() -> Vec<ModelRule> {
    let stop = |pattern: &str, kind| ModelRule {
        pattern: pattern.to_owned(),
        stop: Some(StopModel { kind, face: 0.0 }),
    };
    vec![
        // wiatrak_kozlak: a windmill
        ModelRule {
            pattern: "*kozlak*".to_owned(),
            stop: None,
        },
        // the buffers of a vehicle on its beam
        stop("koziol_lublin", StopKind::Buffered),
        stop("koziol_chylonia", StopKind::Buffered),
        stop("koziol*", StopKind::Rigid),
        stop("*oporow*", StopKind::Rigid),
        stop("prellbock*", StopKind::Rigid),
        stop("bufferstop*", StopKind::Rigid),
    ]
}

/// The rules of a text, one to a line: `<pattern> <kind> <face>`, or `!<pattern>` for one excluded; `//` starts a comment.
/// Without the kind the stop is a rigid one, without the face it's at the origin of the model. A faulty line is left out and
/// told of.
pub fn read_rules(text: &str) -> (Vec<ModelRule>, Vec<RuleFault>) {
    let mut rules = Vec::new();
    let mut faults = Vec::new();
    for (index, line) in text.split('\n').enumerate() {
        let line = line.split("//").next().unwrap_or("");
        let mut words = line.split(' ').map(trimmed).filter(|word| !word.is_empty());
        let Some(pattern) = words.next() else {
            continue;
        };
        if let Some(excluded) = pattern.strip_prefix('!') {
            rules.push(ModelRule {
                pattern: excluded.to_ascii_lowercase(),
                stop: None,
            });
            continue;
        }
        let mut fault = |kind| {
            faults.push(RuleFault {
                line: index + 1,
                kind,
            })
        };
        let kind = words.next().map_or(Some(StopKind::Rigid), |word| {
            StopKind::from_name(&word.to_ascii_lowercase()).filter(|kind| *kind != StopKind::None)
        });
        let Some(kind) = kind else {
            fault(RuleFaultKind::UnknownKind);
            continue;
        };
        let Some(face) = words.next().map_or(Some(0.0), read_number) else {
            fault(RuleFaultKind::NotANumber);
            continue;
        };
        rules.push(ModelRule {
            pattern: pattern.to_ascii_lowercase(),
            stop: Some(StopModel { kind, face }),
        });
    }
    (rules, faults)
}

/// Whether the text matches the pattern, whose `*` stands for anything.
pub fn wildcard(pattern: &str, text: &str) -> bool {
    // the usual greedy match with backtracking to the last star
    let (pattern, text) = (pattern.as_bytes(), text.as_bytes());
    let mut at_pattern = 0;
    let mut at_text = 0;
    // past the last star, and the text it's to go on from
    let mut star: Option<(usize, usize)> = None;
    while let Some(byte) = text.get(at_text) {
        match pattern.get(at_pattern) {
            Some(b'*') => {
                at_pattern += 1;
                star = Some((at_pattern, at_text));
            }
            Some(expected) if expected == byte => {
                at_pattern += 1;
                at_text += 1;
            }
            _ => {
                let Some((past, resume)) = star else {
                    return false;
                };
                at_pattern = past;
                at_text = resume + 1;
                star = Some((past, at_text));
            }
        }
    }
    pattern
        .get(at_pattern..)
        .is_none_or(|rest| rest.iter().all(|byte| *byte == b'*'))
}

/// What the model file is a stop by, `None` for a model that isn't one.
pub fn match_model(model_file: &str, rules: &[ModelRule]) -> Option<StopModel> {
    // the name of the file alone, without its folders and its extension
    let name = model_file.rsplit(['/', '\\']).next().unwrap_or(model_file);
    let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
    let file = name.to_ascii_lowercase();
    if file.is_empty() {
        return None;
    }
    let matches = |rule: &&ModelRule| wildcard(&rule.pattern, &file);
    if rules
        .iter()
        .filter(|rule| rule.stop.is_none())
        .any(|rule| matches(&rule))
    {
        return None;
    }
    rules
        .iter()
        .filter(|rule| rule.stop.is_some())
        .find(matches)?
        .stop
}

/// Where a model stands at a free track end, on the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Placement {
    /// From the end, m.
    pub distance: f64,
    /// Past the end along the track, negative inside it, m.
    pub along: f64,
}

impl Placement {
    /// Of the model at the point, at the end of the track there, the unit vector pointing out of the track past it; all on
    /// the ground (x, z), m.
    pub fn new(end: [f64; 2], outward: [f64; 2], model: [f64; 2]) -> Self {
        let dx = model[0] - end[0];
        let dz = model[1] - end[1];
        Self {
            distance: math::hypot(dx, dz),
            along: dx * outward[0] + dz * outward[1],
        }
    }

    /// Whether a model there stands at the end.
    pub fn at_end(&self) -> bool {
        self.distance <= MODEL_REACH && self.along.abs() <= MODEL_REACH
    }

    /// The setback of the stop a model gives there, m.
    pub fn setback(&self, model: &StopModel) -> f64 {
        // the face lies the offset of the rule from the origin towards the track
        clamp(model.face - self.along, -MODEL_SETBACK_LIMIT, MODEL_SETBACK_LIMIT)
    }
}
