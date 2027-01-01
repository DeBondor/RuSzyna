// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/signalnetwork.h, signalling/signalnetwork.cpp
//! The signals of a scenery which follow one another.

use std::collections::BTreeMap;

use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use super::aliases::{SignalAlias, SignalRequest};
use super::cell::{AspectOverride, CellContext, SignalCell, cell_of};
use super::indication::{Aspect, Head, Indication, IntentKind};
use super::system::SignallingSystem;

/// How long the substitute signal is lit, seconds, as the events `_wyg_sz` of the templates put it out.
const SUBSTITUTE_TIME: f64 = 90.0;

/// What a signal is, which doesn't change.
#[derive(Clone, Debug, PartialEq)]
pub struct SignalDefinition {
    /// Its name.
    pub name: Name,
    /// What it can show.
    pub head: Head,
    /// The signal its template names: of a main signal or one of the block the next one, of a warning disc or a repeater the one it
    /// tells of. Empty: none, and the signal shows just what it is asked for.
    pub refers_to: Name,
    /// From a warning disc to what it warns of, metres.
    pub distance: f64,
    /// What its template does otherwise, by the name of the aspect, and by an empty name for the dark signal.
    pub overrides: BTreeMap<Name, AspectOverride>,
}

impl SignalDefinition {
    /// A signal with the head and nothing of its own.
    pub fn new(name: &str, head: Head) -> Self {
        Self {
            name: name.into(),
            head,
            refers_to: Name::default(),
            distance: CellContext::default().distance,
            overrides: BTreeMap::new(),
        }
    }
}

/// What of a signal changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SignalState {
    /// What is asked of it.
    pub asked: SignalRequest,
    /// The event of a template which asked for it (`s10`). Nothing: somebody asked without one, or nobody did.
    pub event: Option<Name>,
    /// When the substitute signal goes out by itself, seconds of the simulation.
    pub substitute_until: Option<f64>,
    /// What it shows. An aspect without a name: it is dark.
    pub shown: Aspect,
}

#[derive(Clone, Debug)]
struct Signal {
    definition: SignalDefinition,
    state: SignalState,
    changed: bool,
}

/// The signals of a scenery. A change of one goes on to those which refer to it: the ones before it, its warning disc and its repeaters.
#[derive(Clone)]
pub struct SignalNetwork<'a> {
    system: &'a dyn SignallingSystem,
    signals: BTreeMap<Name, Signal>,
    /// Those which refer to a signal, by its name, in the order they were added.
    rear: BTreeMap<Name, Vec<Name>>,
    changed: Vec<Name>,
}

impl std::fmt::Debug for SignalNetwork<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut shown = f.debug_struct("SignalNetwork");
        shown.field("system", &self.system.id());
        shown.field("signals", &self.signals).finish_non_exhaustive()
    }
}

impl<'a> SignalNetwork<'a> {
    /// Without signals, of an edition of a signalling system.
    pub fn new(system: &'a dyn SignallingSystem) -> Self {
        Self {
            system,
            signals: BTreeMap::new(),
            rear: BTreeMap::new(),
            changed: Vec::new(),
        }
    }

    /// Adds a signal, at stop. False if there is one of the name already.
    pub fn add(&mut self, definition: SignalDefinition) -> bool {
        let name = definition.name.clone();
        if self.signals.contains_key(&name) {
            return false;
        }
        if !definition.refers_to.is_empty() {
            let rear = self.rear.entry(definition.refers_to.clone()).or_default();
            rear.push(name.clone());
        }
        let signal = Signal {
            definition,
            state: SignalState::default(),
            changed: true,
        };
        self.signals.insert(name.clone(), signal);
        self.changed.push(name.clone());
        self.refresh(&name);
        // those before it may have been added earlier
        for rear in self.rear.get(&name).cloned().unwrap_or_default() {
            self.refresh(&rear);
        }
        true
    }

    /// Asks a signal, at a time in seconds. False if there is no such signal or its head can't show it: it then stays at
    /// what it showed.
    pub fn ask(&mut self, name: &str, request: SignalRequest, now: f64) -> bool {
        let Some(signal) = self.signals.get(name) else {
            return false;
        };
        if self.aspect_for(signal, &request).is_none() {
            return false;
        }
        let substitute = request.intent.kind == IntentKind::Substitute && !request.dark;
        if let Some(signal) = self.signals.get_mut(name) {
            signal.state.asked = request;
            signal.state.event = None;
            signal.state.substitute_until = substitute.then_some(now + SUBSTITUTE_TIME);
        }
        // the cell may change with the same aspect: the speed of the shunting
        self.mark(name);
        self.refresh(name);
        true
    }

    /// Asks a signal by the event of a template (`s10`, `sz1`). True as well where the condition of the event doesn't hold
    /// and nothing changes.
    pub fn ask_by_alias(&mut self, name: &str, event: &str, now: f64) -> bool {
        let Some(signal) = self.signals.get(name) else {
            return false;
        };
        let Some(alias) = SignalAlias::read(event, self.system, &signal.definition.head) else {
            return false;
        };
        if !alias.condition.holds(self.cell(name).as_ref()) {
            return true;
        }
        // the indicator of the track of the other direction stays lit until its own event or the stop puts it out
        let before = signal.state.clone();
        let mut request = match alias.left_track {
            Some(_) => before.asked,
            None => alias.request,
        };
        let stops = request.dark || request.intent.kind == IntentKind::Stop;
        let was_lit = signal.state.asked.intent.left_track;
        request.light_left_track(alias.left_track.unwrap_or(was_lit && !stops));
        if !self.ask(name, request, now) {
            return false;
        }
        if let Some(signal) = self.signals.get_mut(name) {
            // the indicator doesn't light the substitute signal anew
            (signal.state.event, signal.state.substitute_until) = match alias.left_track {
                Some(_) => (before.event, before.substitute_until),
                None => (Some(event.into()), signal.state.substitute_until),
            };
        }
        true
    }

    /// Has a signal begin with what an event asks for, whatever it needs to work later on.
    pub(super) fn begin_with(&mut self, name: &str, event: &str) {
        let head = self.signals.get(name).map(|signal| &signal.definition.head);
        let alias = head.and_then(|head| SignalAlias::read(event, self.system, head));
        if let Some(alias) = alias
            && self.ask(name, alias.request, 0.0)
            && let Some(signal) = self.signals.get_mut(name)
        {
            signal.state.event = Some(event.into());
        }
    }

    /// What was asked of a signal before, put back out of a saved state: it isn't checked, and the substitute signal goes out when it was
    /// to.
    pub fn restore(&mut self, name: &str, request: SignalRequest, substitute_until: Option<f64>) {
        let Some(signal) = self.signals.get_mut(name) else {
            return;
        };
        signal.state.asked = request;
        signal.state.substitute_until = substitute_until;
        self.mark(name);
        self.refresh(name);
    }

    /// Puts a whole state back as it was, with what the signal showed. Nobody is told, and no other signal looks at it anew: their states
    /// are put back too.
    pub(super) fn put_back(&mut self, name: &str, state: SignalState) {
        if let Some(signal) = self.signals.get_mut(name) {
            signal.state = state;
        }
    }

    /// Puts out the substitute signals whose time is over.
    pub fn update(&mut self, now: f64) {
        let over = |signal: &Signal| signal.state.substitute_until.is_some_and(|until| now >= until);
        let signals = self.signals.iter().filter(|(_, signal)| over(signal));
        let names: Vec<Name> = signals.map(|(name, _)| name.clone()).collect();
        for name in names {
            self.ask(&name, SignalRequest::default(), now);
        }
    }

    /// When the next substitute signal goes out by itself. Nothing: none is lit.
    pub(super) fn next_out(&self) -> Option<f64> {
        let times = self
            .signals
            .values()
            .filter_map(|signal| signal.state.substitute_until);
        times.reduce(f64::min)
    }

    /// The system of its signals.
    pub(super) fn system(&self) -> &'a dyn SignallingSystem {
        self.system
    }

    /// What a signal is.
    pub(super) fn definition(&self, name: &str) -> Option<&SignalDefinition> {
        self.signals.get(name).map(|signal| &signal.definition)
    }

    /// The state of a signal.
    pub fn find(&self, name: &str) -> Option<&SignalState> {
        self.signals.get(name).map(|signal| &signal.state)
    }

    /// What a signal tells.
    pub fn indication_of(&self, name: &str) -> Option<Indication> {
        let signal = self.signals.get(name)?;
        Some(
            self.system
                .interpret(&signal.state.shown, &signal.definition.head),
        )
    }

    /// What its memory cell holds.
    pub fn cell(&self, name: &str) -> Option<SignalCell> {
        let Signal {
            definition, state, ..
        } = self.signals.get(name)?;
        let own = definition.overrides.get(&state.shown.name);
        if let Some(cell) = own.and_then(|own| own.cell.clone()) {
            return Some(cell);
        }
        let usual = CellContext::default();
        let context = CellContext {
            shunting_speed: state.asked.shunting_speed.unwrap_or(usual.shunting_speed),
            distance: definition.distance,
        };
        cell_of(&self.indication_of(name)?, definition.head.kind, context)
    }

    /// The values of its lamps and then its stripes, as the lights event writes them: 0 off, 1 on, 2 blinking.
    pub fn lights(&self, name: &str) -> Vec<i32> {
        let Some(Signal {
            definition, state, ..
        }) = self.signals.get(name)
        else {
            return Vec::new();
        };
        let asked = state.asked.aspect.as_ref().map(|aspect| &aspect.name);
        if !state.asked.lights.is_empty() && asked == Some(&state.shown.name) {
            return state.asked.lights.clone();
        }
        match definition.overrides.get(&state.shown.name) {
            Some(own) if !own.lights.is_empty() => own.lights.clone(),
            _ => {
                let lit = self.system.lamps_of(&state.shown, &definition.head);
                let states = lit.lamps.into_iter().chain(lit.stripes);
                states.map(|state| state as i32).collect()
            }
        }
    }

    /// The names of the signals which changed since the last call: their models and cells are to be set anew.
    pub fn take_changed(&mut self) -> Vec<Name> {
        let changed = std::mem::take(&mut self.changed);
        for name in &changed {
            if let Some(signal) = self.signals.get_mut(name) {
                signal.changed = false;
            }
        }
        changed
    }

    fn mark(&mut self, name: &str) {
        if let Some(signal) = self.signals.get_mut(name)
            && !std::mem::replace(&mut signal.changed, true)
        {
            self.changed.push(name.into());
        }
    }

    /// What the signal shows for the request. Nothing if its head can't show it.
    fn aspect_for(&self, signal: &Signal, request: &SignalRequest) -> Option<Aspect> {
        if request.dark {
            return Some(Aspect::default());
        }
        let head = &signal.definition.head;
        // a head which doesn't tell what the next signal shows isn't told of it: without the lamps of S5 it would fall to the stop
        let next = (head.dependent_on_next)
            .then(|| self.indication_of(&signal.definition.refers_to))
            .flatten();
        match &request.aspect {
            Some(aspect) if next.is_none() => {
                Some(aspect.clone()).filter(|aspect| self.system.can_show(&aspect.name, head))
            }
            _ => self.system.compose(&request.intent, next.as_ref(), head),
        }
    }

    /// Works out the aspect of the signal and, if it changed, of those before it. It ends on a line closed into a loop too:
    /// an aspect tells of the next signal or at most of the one after it, so that a change goes no further back.
    fn refresh(&mut self, name: &str) {
        let mut waiting: Vec<Name> = vec![name.into()];
        while let Some(name) = waiting.pop() {
            let Some(signal) = self.signals.get(&name) else {
                continue;
            };
            let aspect = match self.aspect_for(signal, &signal.state.asked) {
                Some(aspect) if aspect != signal.state.shown => aspect,
                _ => continue,
            };
            if let Some(signal) = self.signals.get_mut(&name) {
                signal.state.shown = aspect;
            }
            self.mark(&name);
            waiting.extend(self.rear.get(&name).into_iter().flatten().cloned());
        }
    }
}

#[cfg(test)]
mod tests;
