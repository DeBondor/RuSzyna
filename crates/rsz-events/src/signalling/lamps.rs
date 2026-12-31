// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tools/signalling/signal_templates.py (lamps_of, head_of)
//! What a signal is and which lamp of it has which colour, by the aspects its events light.
//!
//! The original takes the colours from the names of the models. Not every scenery has models called so, while the lamps an aspect lights
//! are the same everywhere: the one lit by S1 is red, those of S13 are orange.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::InstanceId;

use super::found::Outcome;
use super::indication::{Head, SignalKind};
use crate::program::Program;

/// The states of the lamps of models as events set them.
pub type Lights = BTreeMap<InstanceId, [Option<f32>; 8]>;

/// A lamp: its model and its number there.
type Slot = (InstanceId, usize);

/// What the lamps do for an aspect.
#[derive(Clone, Debug, Default)]
struct Lit {
    steady: BTreeSet<Slot>,
    blinking: BTreeSet<Slot>,
}

impl Lit {
    fn of(outcome: &Outcome) -> Self {
        let mut lit = Self::default();
        for (model, lamps) in &outcome.lights {
            for (number, state) in lamps.iter().enumerate() {
                match state.map(f32::trunc) {
                    Some(2.0) => lit.blinking.insert((*model, number)),
                    Some(state) if state > 0.0 => lit.steady.insert((*model, number)),
                    _ => false,
                };
            }
        }
        lit
    }

    fn all(&self) -> impl Iterator<Item = &Slot> {
        self.steady.union(&self.blinking)
    }
}

/// The colours found so far.
struct Colours<'a> {
    lit: BTreeMap<&'a str, Lit>,
    known: BTreeMap<Slot, char>,
    /// Lamps lit whatever the signal shows.
    background: BTreeSet<Slot>,
}

impl Colours<'_> {
    /// The lamps of an aspect which nobody knows yet.
    fn unknown(&self, alias: &str, pick: fn(&Lit) -> &BTreeSet<Slot>) -> Vec<Slot> {
        let lit = self.lit.get(alias).map(pick).into_iter().flatten();
        let is_new = |slot: &&Slot| !self.known.contains_key(slot) && !self.background.contains(slot);
        lit.filter(is_new).copied().collect()
    }

    /// The lamps the aspects light are of a colour, if there are no more of them than it has.
    fn learn(&mut self, aliases: &[&str], pick: fn(&Lit) -> &BTreeSet<Slot>, colour: char, most: usize) {
        for alias in aliases {
            for slot in self.unknown(alias, pick).into_iter().take(most) {
                self.known.insert(slot, colour);
            }
        }
    }

    fn has(&self, colour: char) -> usize {
        self.known.values().filter(|own| **own == colour).count()
    }
}

fn steady(lit: &Lit) -> &BTreeSet<Slot> {
    &lit.steady
}

fn blinking(lit: &Lit) -> &BTreeSet<Slot> {
    &lit.blinking
}

/// The kind of a signal by what its events are called and what its stop writes.
fn kind_of(aliases: &BTreeSet<&str>, outcomes: &[(&str, &Outcome)]) -> Option<SignalKind> {
    let has = |names: &[&str]| names.iter().any(|name| aliases.contains(name));
    let outcome = |alias: &str| {
        outcomes
            .iter()
            .find(|(own, _)| *own == alias)
            .map(|(_, outcome)| *outcome)
    };
    let runs = [
        "s1", "s2", "s3", "s4", "s5", "s10", "s13", "sr1", "sr2", "sz", "sz1",
    ];
    if has(&["osp1", "osp2"]) {
        return Some(SignalKind::Crossing);
    }
    if has(&runs) {
        // after the stop of the automatic block a train goes on by itself
        let goes_on =
            |stop: &Outcome| stop.values[0] == Some(0.0) && stop.values[1].is_some_and(|then| then != 0.0);
        let is_block = outcome("s1").is_some_and(goes_on);
        return Some(if is_block {
            SignalKind::Block
        } else {
            SignalKind::Main
        });
    }
    if has(&["sp1", "sp2", "sp3", "sp4"]) {
        return Some(SignalKind::Repeater);
    }
    if has(&["os1", "os2", "os3", "os4", "od1", "od2", "ot1", "ot2", "ot3"]) {
        // a repeater has a white lamp beside each aspect, and nothing for a driver to read
        let is_repeater = |stop: &Outcome| stop.text.is_none() && Lit::of(stop).all().count() > 1;
        let stop = outcome("os1").filter(|stop| is_repeater(stop));
        return Some(stop.map_or(SignalKind::Distant, |_| SignalKind::Repeater));
    }
    if has(&["ms1", "ms2", "m1", "m2", "m40"]) {
        return Some(SignalKind::Shunting);
    }
    has(&["z1", "z2"]).then_some(SignalKind::Blocking)
}

/// What the events of a signal make of it: its head, and the names its events are to be read by where the scenery has names of its own.
/// Nothing for events of no signal.
pub(super) fn head_of<'a>(
    name: &str,
    program: &Program,
    outcomes: &[(&str, &Outcome)],
    aliases: impl Iterator<Item = &'a str>,
) -> Option<(Head, BTreeMap<String, String>)> {
    let aliases: BTreeSet<&str> = aliases.collect();
    let kind = kind_of(&aliases, outcomes)?;
    let has = |names: &[&str]| names.iter().any(|name| aliases.contains(name));
    let lit: BTreeMap<&str, Lit> = (outcomes.iter())
        .map(|(alias, outcome)| (*alias, Lit::of(outcome)))
        .collect();
    let shining: Vec<&Lit> = lit.values().filter(|lit| lit.all().next().is_some()).collect();
    let slots: BTreeSet<Slot> = shining.iter().flat_map(|lit| lit.all().copied()).collect();
    let is_background = |slot: &&Slot| {
        kind != SignalKind::Repeater && slots.len() > 1 && shining.len() > 1 && {
            shining.iter().all(|lit| lit.steady.contains(slot))
        }
    };
    let mut colours = Colours {
        background: slots.iter().filter(is_background).copied().collect(),
        known: BTreeMap::new(),
        lit,
    };
    let c = &mut colours;
    // those which light one lamp say what colour it is, and the others follow
    c.learn(&["s1"], steady, 'c', 2);
    c.learn(&["s1a"], blinking, 'c', 1);
    c.learn(&["ms1"], steady, 'n', 1);
    c.learn(&["s2", "os2", "od2"], steady, 'z', 1);
    c.learn(&["s3", "os3", "od3"], blinking, 'z', 1);
    c.learn(&["s5", "s5a"], steady, 'p', 1);
    c.learn(&["s4", "os4", "od4"], blinking, 'p', 1);
    c.learn(&["ms2", "m40", "ms15", "ms40"], steady, 'b', 1);
    c.learn(&["sz", "sz1"], blinking, 'b', 1);
    match kind {
        SignalKind::Crossing => {
            c.learn(&["osp1"], steady, 'p', 2);
            c.learn(&["osp2"], steady, 'b', 2);
        }
        SignalKind::Repeater => {
            c.learn(&["sp4"], blinking, 'p', 1);
            c.learn(&["sp3"], blinking, 'z', 1);
            // the white one is lit with every aspect
            let common = |slot: &&Slot| shining_with(&c.lit, slot);
            let white: Vec<Slot> = slots.iter().filter(common).copied().collect();
            c.known.extend(white.into_iter().map(|slot| (slot, 'b')));
            c.learn(&["sp1", "os1"], steady, 'p', 1);
            c.learn(&["sp2"], steady, 'z', 1);
        }
        SignalKind::Distant => c.learn(&["os1", "od1"], steady, 'p', 1),
        _ => {}
    }
    c.learn(&["s11", "s7", "s11a"], blinking, 'z', 1);
    c.learn(&["s12", "s8", "s12a"], blinking, 'p', 1);
    c.learn(&["sv40"], steady, 'z', 2);
    let speeds = ["s10", "s11", "s12", "s13"];
    c.learn(&speeds[..3], steady, if c.has('z') > 0 { 'p' } else { 'z' }, 1);
    c.learn(&speeds, steady, 'p', 2);
    let mut stripes = String::new();
    for (names, colour) in [
        (["s10a", "s11a", "s12a", "s13a"], 'p'),
        (["s6", "s7", "s8", "s9"], 'z'),
    ] {
        let mut stripe: BTreeSet<Slot> = names.iter().flat_map(|name| c.unknown(name, steady)).collect();
        if c.has('p') == 0
            && let Some(lower) = stripe.pop_first()
        {
            // without S10 nobody knows the lower orange lamp yet; the stripe is below it
            c.known.insert(lower, 'p');
        }
        if !stripe.is_empty() {
            stripes.push(colour);
            c.background.extend(stripe);
        }
    }

    // the lamps of the model with the name of the signal come first, then those of the others in the order of the scenery
    let is_own = |model: InstanceId| {
        let known = program
            .models
            .get(model.index())
            .and_then(|model| model.0.as_ref());
        known.is_some_and(|known| **known == *name)
    };
    let mut order: Vec<Slot> = slots
        .into_iter()
        .filter(|slot| !c.background.contains(slot))
        .collect();
    order.sort_by_key(|(model, number)| (!is_own(*model), *model, *number));
    let letters: String = order
        .iter()
        .map(|slot| c.known.get(slot).copied().unwrap_or('x'))
        .collect();

    let mut head = Head {
        kind,
        stripes,
        lamps: letters,
        shunting: kind == SignalKind::Main && has(&["ms2", "m40", "ms15", "ms40"]),
        four_aspect_block: kind == SignalKind::Block && has(&["s3"]),
        last_automatic: kind == SignalKind::Block && has(&["os1"]),
        left_track_indicator: program.event(&format!("{name}_w24")).is_some(),
        ..Head::default()
    };
    let is_dark = head.lamps.chars().all(|lamp| lamp == 'x');
    head.arms = match kind {
        SignalKind::Main if has(&["sr3"]) => 2,
        SignalKind::Main if has(&["sr1", "sr2"]) => 1,
        SignalKind::Distant if is_dark && has(&["ot1", "ot2", "ot3"]) => 2,
        SignalKind::Distant if is_dark => 1,
        SignalKind::Shunting if is_dark && has(&["ms2", "m2", "m40"]) => 1,
        SignalKind::Blocking if has(&["z2"]) => 1,
        _ => 0,
    };
    if head.arms > 0 {
        // the lamps of a shaped signal belong to its model, but for the white one of the substitute signal
        let has_white = kind == SignalKind::Main && has(&["sz", "sz1"]);
        head.lamps = if has_white { "b".to_owned() } else { String::new() };
        head.stripes.clear();
    }
    let meant = aliases.iter().map(|alias| {
        let known = match *alias {
            // a disc with lights called by the shaped one
            "od1" | "od2" | "od3" | "od4" if head.arms == 0 => alias.replacen("od", "os", 1),
            "ms40" => "m40".to_owned(),
            other => other.to_owned(),
        };
        ((*alias).to_owned(), known)
    });
    let meant = meant.collect();
    Some((head, meant))
}

/// Whether a lamp is lit steadily with every aspect which lights any.
fn shining_with(lit: &BTreeMap<&str, Lit>, slot: &Slot) -> bool {
    let mut shining = lit.values().filter(|lit| lit.all().next().is_some());
    lit.len() > 1 && shining.all(|lit| lit.steady.contains(slot))
}
