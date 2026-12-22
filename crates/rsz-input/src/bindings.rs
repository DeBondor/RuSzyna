// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/keyboardinput.cpp (bind, binding_hint)
//! Which keys give which actions, and where they get in each other's way.

use crate::action::{Action, Context};
use crate::key::{Chord, Key, Modifiers};
use crate::text::Language;
use std::collections::BTreeMap;

/// The keys of one context.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyMap {
    context: Context,
    /// Only actions which have a key, so that equal maps compare equal.
    chords: BTreeMap<Action, Vec<Chord>>,
}

/// An action given to a context in which it can't work, or to a key though it needs a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BindError {
    #[error("\"{}\" does nothing in the context \"{}\"", action.name(), context.name())]
    /// The action doesn't work in the context.
    WrongContext { action: Action, context: Context },
    #[error("\"{}\" can't be given by a key", .0.name())]
    /// The action needs a number or contents of its own.
    NotForKeys(Action),
}

/// How keys collide within one context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// The same combination gives several actions. Only the last of them works.
    Same,
    /// A key which works with any modifier, such as one for walking, is also a part of another combination: that one takes
    /// over while its modifiers are held.
    Covers,
}

/// Actions of one context which want the same keys.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Conflict {
    /// How they collide.
    pub kind: ConflictKind,
    /// The combination wanted by several.
    pub chord: Chord,
    /// All actions involved. The last one is the one which works.
    pub actions: Vec<Action>,
}

/// A combination with a different meaning in each context. Not a fault: the context settles which one is meant. It is worth
/// showing to the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Overlap {
    /// The combination.
    pub chord: Chord,
    /// What it does at the controls.
    pub driving: Action,
    /// What it does on foot.
    pub walking: Action,
}

/// What to do when the new key of an action has one already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnConflict {
    /// Change nothing and report the actions which have the key.
    Refuse,
    /// Take the key away from them.
    Take,
}

impl KeyMap {
    /// A map without any key.
    pub fn empty(context: Context) -> Self {
        Self {
            context,
            chords: BTreeMap::new(),
        }
    }

    /// The context the keys are for.
    pub fn context(&self) -> Context {
        self.context
    }

    /// The combinations which give the action.
    pub fn chords(&self, action: impl Into<Action>) -> &[Chord] {
        self.chords.get(&action.into()).map_or(&[], Vec::as_slice)
    }

    /// Every action which has a key.
    pub fn iter(&self) -> impl Iterator<Item = (Action, &[Chord])> {
        self.chords
            .iter()
            .map(|(action, chords)| (*action, chords.as_slice()))
    }

    /// Whether the action can have a key here.
    pub fn check(&self, action: Action) -> Result<(), BindError> {
        if !action.takes_keys() {
            return Err(BindError::NotForKeys(action));
        }
        if !action.works_in(self.context) {
            let context = self.context;
            return Err(BindError::WrongContext { action, context });
        }
        Ok(())
    }

    /// Gives the action exactly these keys, whoever else has them.
    pub fn set(&mut self, action: impl Into<Action>, chords: &[Chord]) -> Result<(), BindError> {
        let action = action.into();
        self.check(action)?;
        let mut own: Vec<Chord> = Vec::with_capacity(chords.len());
        for chord in chords {
            if !own.contains(chord) {
                own.push(*chord);
            }
        }
        if own.is_empty() {
            self.chords.remove(&action);
        } else {
            self.chords.insert(action, own);
        }
        Ok(())
    }

    /// The actions which have exactly this combination.
    pub fn holders(&self, chord: Chord) -> Vec<Action> {
        let holds = |(_, chords): &(&Action, &Vec<Chord>)| chords.contains(&chord);
        self.chords
            .iter()
            .filter(holds)
            .map(|(action, _)| *action)
            .collect()
    }

    /// Adds a key to an action. Returns the other actions which had it: with [`OnConflict::Refuse`] they keep it and nothing
    /// changes, with [`OnConflict::Take`] they lose it.
    pub fn add(
        &mut self,
        action: impl Into<Action>,
        chord: Chord,
        on: OnConflict,
    ) -> Result<Vec<Action>, BindError> {
        let action = action.into();
        self.check(action)?;
        let mut others = self.holders(chord);
        others.retain(|a| *a != action);
        if on == OnConflict::Refuse && !others.is_empty() {
            return Ok(others);
        }
        for other in &others {
            self.remove(*other, chord);
        }
        let own = self.chords.entry(action).or_default();
        if !own.contains(&chord) {
            own.push(chord);
        }
        Ok(others)
    }

    /// Takes one combination away from an action.
    pub fn remove(&mut self, action: impl Into<Action>, chord: Chord) {
        let action = action.into();
        if let Some(chords) = self.chords.get_mut(&action) {
            chords.retain(|c| *c != chord);
            if chords.is_empty() {
                self.chords.remove(&action);
            }
        }
    }

    /// The action a key gives with the modifiers held.
    ///
    /// The exact combination comes first; where several actions have it, the last one in the order of the actions, as in the
    /// C++. Then the combination without Alt, which means nothing to MaSzyna. At last the key alone, if its action works
    /// with any modifier: so running with Shift goes on when another key is pressed.
    pub fn resolve(&self, key: Key, modifiers: Modifiers) -> Option<Action> {
        let exact = Chord::new(key, modifiers);
        let last = |chord: Chord| self.holders(chord).last().copied();
        last(exact)
            .or_else(|| {
                let without_alt = Modifiers {
                    alt: false,
                    ..modifiers
                };
                modifiers
                    .alt
                    .then(|| last(Chord::new(key, without_alt)))
                    .flatten()
            })
            .or_else(|| {
                let mut plain = self.holders(Chord::plain(key));
                plain.retain(|a| self.is_loose(*a));
                plain.last().copied()
            })
    }

    /// On foot all keys work with any modifier, since Shift is held to run.
    fn is_loose(&self, action: Action) -> bool {
        self.context == Context::Walking || action.ignores_modifiers()
    }

    /// Everything in this context which gets in the way of something else.
    pub fn conflicts(&self) -> Vec<Conflict> {
        let mut by_chord: BTreeMap<Chord, Vec<Action>> = BTreeMap::new();
        for (action, chords) in &self.chords {
            for chord in chords {
                by_chord.entry(*chord).or_default().push(*action);
            }
        }
        let mut conflicts = Vec::new();
        for (chord, actions) in &by_chord {
            if actions.len() > 1 {
                conflicts.push(Conflict {
                    kind: ConflictKind::Same,
                    chord: *chord,
                    actions: actions.clone(),
                });
            }
            if chord.modifiers == Modifiers::NONE {
                continue;
            }
            let covered = by_chord.get(&Chord::plain(chord.key)).into_iter().flatten();
            let mut involved: Vec<_> = covered.copied().filter(|a| a.ignores_modifiers()).collect();
            involved.retain(|a| !actions.contains(a));
            if !involved.is_empty() {
                involved.extend(actions);
                conflicts.push(Conflict {
                    kind: ConflictKind::Covers,
                    chord: *chord,
                    actions: involved,
                });
            }
        }
        conflicts
    }

    /// The keys of an action as the player reads them, or nothing when it has none.
    pub fn hint(&self, action: impl Into<Action>, language: Language) -> Option<String> {
        let labels: Vec<_> = self.chords(action).iter().map(|c| c.label(language)).collect();
        (!labels.is_empty()).then(|| labels.join(" / "))
    }
}

/// The combinations which mean something else at the controls than on foot.
pub fn overlaps(driving: &KeyMap, walking: &KeyMap) -> Vec<Overlap> {
    let mut chords: Vec<Chord> = driving.chords.values().flatten().copied().collect();
    chords.sort_unstable();
    chords.dedup();
    let both = chords.into_iter().filter_map(|chord| {
        Some(Overlap {
            chord,
            driving: driving.resolve(chord.key, chord.modifiers)?,
            walking: walking.holders(chord).last().copied()?,
        })
    });
    both.filter(|o| o.driving != o.walking).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::PlayerAction as P;
    use crate::command::Command as C;

    fn driving(bindings: &[(C, Chord)]) -> KeyMap {
        let mut map = KeyMap::empty(Context::Driving);
        for (command, chord) in bindings {
            map.set(*command, &[*chord]).unwrap();
        }
        map
    }

    const SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::NONE
    };
    const ALT: Modifiers = Modifiers {
        alt: true,
        ..Modifiers::NONE
    };

    #[test]
    fn modifiers_choose_the_action() {
        let map = driving(&[
            (C::SandboxActivate, Chord::shift(Key::S)),
            (C::HornHighActivate, Chord::plain(Key::S)),
            (C::MoveLeft, Chord::plain(Key::Left)),
        ]);
        assert_eq!(
            map.resolve(Key::S, Modifiers::NONE),
            Some(C::HornHighActivate.into())
        );
        assert_eq!(map.resolve(Key::S, SHIFT), Some(C::SandboxActivate.into()));
        assert_eq!(map.resolve(Key::S, ALT), Some(C::HornHighActivate.into()));
        let ctrl = Chord::ctrl(Key::S).modifiers;
        assert_eq!(map.resolve(Key::S, ctrl), None);
        assert_eq!(
            map.resolve(Key::Left, ctrl.union(SHIFT)),
            Some(C::MoveLeft.into())
        );
    }

    #[test]
    fn the_later_command_wins_a_shared_key() {
        let key = Chord::ctrl(Key::Num3);
        let map = driving(&[
            (C::TrainBrakeBasePressureIncrease, key),
            (C::DynamicBrakeControllerIncrease, key),
        ]);
        let winner = map.resolve(Key::Num3, key.modifiers);
        assert_eq!(winner, Some(C::TrainBrakeBasePressureIncrease.into()));
        let conflicts = map.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0].kind, conflicts[0].chord), (ConflictKind::Same, key));
        assert_eq!(conflicts[0].actions.last().copied(), winner);
    }

    #[test]
    fn a_combination_over_a_movement_key_is_reported() {
        let map = driving(&[
            (C::MoveLeft, Chord::plain(Key::Left)),
            (C::DoorCloseLeft, Chord::ctrl(Key::Left)),
        ]);
        let conflicts = map.conflicts();
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].kind, ConflictKind::Covers);
        assert_eq!(
            conflicts[0].actions,
            [C::MoveLeft.into(), C::DoorCloseLeft.into()]
        );
        // an ordinary key with and without a modifier is no conflict
        let map = driving(&[
            (C::HornHighActivate, Chord::plain(Key::S)),
            (C::SandboxActivate, Chord::shift(Key::S)),
        ]);
        assert_eq!(map.conflicts(), []);
    }

    #[test]
    fn a_taken_key_is_refused_or_taken_over() {
        let key = Chord::plain(Key::M);
        let mut map = driving(&[(C::LineBreakerToggle, key)]);
        let had = map.add(C::BatteryToggle, key, OnConflict::Refuse).unwrap();
        assert_eq!(had, [C::LineBreakerToggle.into()]);
        assert_eq!(map.chords(C::BatteryToggle), []);
        let lost = map.add(C::BatteryToggle, key, OnConflict::Take).unwrap();
        assert_eq!(lost, [C::LineBreakerToggle.into()]);
        assert_eq!(map.holders(key), [C::BatteryToggle.into()]);
        assert_eq!(map.chords(C::LineBreakerToggle), []);
        // its own key again changes nothing
        assert_eq!(map.add(C::BatteryToggle, key, OnConflict::Refuse), Ok(vec![]));
        assert_eq!(map.chords(C::BatteryToggle), [key]);
    }

    #[test]
    fn what_cannot_work_is_refused() {
        let mut map = KeyMap::empty(Context::Walking);
        let key = [Chord::plain(Key::D)];
        let wrong = map.set(C::ReverserIncrease, &key);
        assert!(matches!(wrong, Err(BindError::WrongContext { .. })), "{wrong:?}");
        assert_eq!(map.set(P::Walk, &key), Err(BindError::NotForKeys(P::Walk.into())));
        assert_eq!(map.iter().count(), 0);
    }

    #[test]
    fn overlaps_name_both_meanings() {
        let driving = driving(&[
            (C::ReverserIncrease, Chord::plain(Key::D)),
            (C::PauseToggle, Chord::plain(Key::Escape)),
        ]);
        let mut walking = KeyMap::empty(Context::Walking);
        walking.set(P::WalkRight, &[Chord::plain(Key::D)]).unwrap();
        walking.set(C::PauseToggle, &[Chord::plain(Key::Escape)]).unwrap();
        let expected = Overlap {
            chord: Chord::plain(Key::D),
            driving: C::ReverserIncrease.into(),
            walking: P::WalkRight.into(),
        };
        assert_eq!(overlaps(&driving, &walking), [expected]);
    }

    #[test]
    fn hints_list_all_keys() {
        let mut map = KeyMap::empty(Context::Walking);
        let keys = [Chord::plain(Key::W), Chord::plain(Key::Up), Chord::plain(Key::W)];
        map.set(P::WalkForward, &keys).unwrap();
        let hint = map.hint(P::WalkForward, Language::English);
        assert_eq!(hint.as_deref(), Some("W / Up arrow"));
        assert_eq!(map.hint(P::Jump, Language::English), None);
    }
}
