// SPDX-License-Identifier: MPL-2.0
//! The substitute signal, Sz: a white light blinks beside the red one, and the train may go on slowly past a signal at stop.
//!
//! The memory cell of such a signal has 40 or 20 km/h with 0 after it, and so has that of a signal which lets a train go slowly to the
//! next one at stop. Only the lamps tell them apart, and which lamp is the white one is another matter in every model. The events which
//! light it have their name for it in common: `<signal>_sz1`, `<signal>_sz`.

use std::collections::HashMap;

use rsz_core::{EventId, InstanceId, MemCellId};

use crate::program::{Act, Program};
use crate::signalling::{IntentKind, SignalAlias, SignalTable};

/// The lamps of a model as an event sets them; nothing for those which stay.
type Lamps = [Option<f32>; 8];

/// What comes so long after the signal was given takes it back, seconds.
const TAKES_BACK: f64 = 5.0;
/// The most events one signal is made of.
const MOST: usize = 64;

/// The signals of a scenery which can show the substitute signal, by the memory cells drivers read them from, with the lamps which are lit
/// then.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Substitutes(HashMap<MemCellId, Vec<Vec<(InstanceId, Lamps)>>>);

/// Whether an event is called as those are which give the substitute signal.
fn is_named_so(name: &str) -> bool {
    let name = name.trim_end_matches(|letter: char| letter.is_ascii_digit());
    name.ends_with("_sz") || name.ends_with("-sz")
}

/// What an event does at once: the cells which let a train go after it, and the lamps.
fn done_by(program: &Program, event: EventId) -> (Vec<MemCellId>, Vec<(InstanceId, Lamps)>) {
    let (mut cells, mut lit): (Vec<MemCellId>, Vec<(InstanceId, Lamps)>) = Default::default();
    let mut left = vec![event];
    for _ in 0..MOST {
        let Some(id) = left.pop() else { break };
        let Some(event) = program.events.get(id.index()) else {
            continue;
        };
        if event.delay >= TAKES_BACK {
            continue;
        }
        match &event.act {
            // the first one is done first
            Act::Multiple { children, .. } => {
                let done = children.iter().rev().filter(|(_, otherwise)| !otherwise);
                left.extend(done.map(|(child, _)| *child));
            }
            Act::Write {
                cells: written,
                values,
                add: false,
                ..
            } if values.values[0].is_some_and(|speed| speed > 0.0) => cells.extend(written),
            Act::Lights(models, lamps) => {
                for model in models {
                    match lit.iter_mut().find(|(known, _)| known == model) {
                        Some((_, before)) => {
                            for (before, now) in before.iter_mut().zip(lamps) {
                                *before = now.or(*before);
                            }
                        }
                        None => lit.push((*model, *lamps)),
                    }
                }
            }
            _ => {}
        }
    }
    (cells, lit)
}

fn is_lit((_, lamps): &(InstanceId, Lamps)) -> bool {
    lamps.iter().flatten().any(|lamp| *lamp > 0.0)
}

fn is_substitute(asked: &SignalAlias) -> bool {
    !asked.request.dark && asked.request.intent.kind == IntentKind::Substitute
}

impl Substitutes {
    /// Looks for them among the events of a scenery.
    pub fn of(program: &Program) -> Self {
        let mut all: HashMap<MemCellId, Vec<Vec<(InstanceId, Lamps)>>> = HashMap::new();
        for (number, event) in program.events.iter().enumerate() {
            if !is_named_so(&event.name) {
                continue;
            }
            let (cells, lit) = done_by(program, EventId::from(number));
            // without a lamp nobody can tell
            if lit.iter().any(is_lit) {
                for cell in cells {
                    all.entry(cell).or_default().push(lit.clone());
                }
            }
        }
        // those written as statements light the lamps themselves
        for signal in program
            .written_signals()
            .into_iter()
            .flat_map(SignalTable::signals)
        {
            let Some(cell) = signal.cell else { continue };
            let given = signal
                .events
                .into_iter()
                .filter(|event| is_substitute(&event.asked));
            let lit = given.map(|event| event.outcome.lights.into_iter().collect::<Vec<_>>());
            let lit: Vec<_> = lit.filter(|lit| lit.iter().any(is_lit)).collect();
            if !lit.is_empty() {
                all.entry(cell).or_default().extend(lit);
            }
        }
        Self(all)
    }

    /// Whether the signal with this cell shows it now, by the lamps of the models as they are: nothing for those which are as the scenery
    /// has them.
    pub fn is_shown(&self, cell: MemCellId, lamps: impl Fn(InstanceId) -> Option<Lamps>) -> bool {
        let is_lit = |(model, wanted): &(InstanceId, Lamps)| {
            let Some(now) = lamps(*model) else {
                return false;
            };
            let mut pairs = wanted.iter().zip(now);
            pairs.all(|(wanted, now)| wanted.is_none() || *wanted == now)
        };
        let known = self.0.get(&cell);
        known.is_some_and(|all| all.iter().any(|one| one.iter().all(is_lit)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Options;
    use crate::testing::link;

    /// A signal as the templates of the sceneries write it.
    fn template(name: &str, more: &str) -> String {
        format!(
            "node -1 0 {name} model 1 0 2 0 semafor.t3d none lights 0 0 1 0 0 endmodel
            node -1 0 {name}_sem_mem memcell 1 0 2 SetVelocity 0 0 none endmemcell
            event {name}_sem_info getvalues 0 {name}_sem_mem endevent
            event {name}_s1 multiple 0 none {name}_ligh1 {name}_info_stop endevent
            event {name}_ligh1 lights 0 {name} 0 0 1 0 0 endevent
            event {name}_info_stop updatevalues 0 {name}_sem_mem SetVelocity 0 0 endevent
            event {name}_s13 multiple 0 none {name}_ligh13 {name}_info_40 endevent
            event {name}_ligh13 lights 0 {name} 0 1 0 1 0 endevent
            event {name}_info_40 updatevalues 0 {name}_sem_mem SetVelocity 40 0 endevent
            {more} "
        )
    }

    fn cell(program: &Program, name: &str) -> MemCellId {
        program.cell(name).expect("the cell")
    }

    #[test]
    fn the_lamps_tell_it_from_a_signal_with_the_same_speeds() {
        let more = "event a_Sz1 multiple 0 none a_lighz a_info_40 a_wyg_sz b_os1 endevent
            event a_lighz lights 0 a 0 0 1 0 2 endevent
            event a_wyg_sz multiple 90 a_sem_mem a_s1 condition memcompare SetVelocity 40 0 endevent
            event b_os1 updatevalues 1 b_sem_mem SetVelocity * 0 endevent";
        let program = link(&(template("b", "") + &template("a", more)), Options::default());
        let known = Substitutes::of(&program);
        let (own, other) = (cell(&program, "a_sem_mem"), cell(&program, "b_sem_mem"));
        let all = |lamps: [f32; 5]| {
            let mut now = [None; 8];
            now[..5].copy_from_slice(&lamps.map(Some));
            move |_: InstanceId| Some(now)
        };
        assert!(known.is_shown(own, all([0.0, 0.0, 1.0, 0.0, 2.0])));
        // at stop, and slowly to the next one at stop
        assert!(!known.is_shown(own, all([0.0, 0.0, 1.0, 0.0, 0.0])));
        assert!(!known.is_shown(own, all([0.0, 1.0, 0.0, 1.0, 0.0])));
        // nobody has touched it yet
        assert!(!known.is_shown(own, |_| None));
        // the signal before it is only told of it
        assert!(!known.is_shown(other, all([0.0, 0.0, 1.0, 0.0, 2.0])));
    }

    #[test]
    fn a_lamp_of_a_model_of_its_own_is_found_too() {
        let more = "node -1 0 a_white model 1 0 2 0 lampa.t3d none lights 0 endmodel
            event a_sz multiple 1 none a_info_40 a_on a_off endevent
            event a_on lights 0 a_white 2 endevent
            event a_off lights 90 a_white 0 endevent
            event a_msz lights 0 a 0 0 0 0 1 endevent";
        let program = link(&template("a", more), Options::default());
        let known = Substitutes::of(&program);
        assert_eq!(known.0.len(), 1);
        let own = cell(&program, "a_sem_mem");
        let white = |lit: f32| {
            let mut now = [None; 8];
            now[0] = Some(lit);
            move |_: InstanceId| Some(now)
        };
        assert!(known.is_shown(own, white(2.0)) && !known.is_shown(own, white(0.0)));
    }
}
