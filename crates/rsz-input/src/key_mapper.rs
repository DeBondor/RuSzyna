// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/keymapper.cpp
//! The window for changing keys, without the window: what it lists, and what happens when a key is pressed in it.
//!
//! Unlike the one of MaSzyna it asks before two actions get the same key, and no key is set aside for taking keys away.

use crate::action::{Action, Context};
use crate::bindings::{BindError, OnConflict};
use crate::capture::{Captured, KeyCapture};
use crate::command::Group;
use crate::config::InputConfig;
use crate::key::{Chord, Key};
use crate::layout::KeyLayout;
use crate::text::Language;

/// One line of the list.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct KeyRow {
    /// The action.
    pub action: Action,
    /// The heading it belongs under, for the player.
    pub group: &'static str,
    /// The name for the player.
    pub name: &'static str,
    /// What it does.
    pub description: &'static str,
    /// The keys it has.
    pub chords: Vec<Chord>,
    /// The keys as the player reads them. Empty when there are none.
    pub keys: String,
    /// The other actions which get in the way, or in whose way this one gets.
    pub clashes: Vec<Action>,
    /// Whether the keys are those of the layout.
    pub is_usual: bool,
}

/// What the key pressed next is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyChange {
    /// It takes the place of all keys the action has.
    Replace,
    /// The action keeps those it has.
    Add,
}

/// How waiting for a key ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mapped {
    /// The action has the key.
    Done(Chord),
    /// Others have the key already. Nothing has changed; ask the player and call [`KeyMapper::answer`].
    Taken {
        /// The key.
        chord: Chord,
        /// Who has it.
        holders: Vec<Action>,
    },
    /// The player pressed Escape.
    Cancelled,
}

/// What the player wants done with a key which is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Take it from the others.
    Take,
    /// Let all have it. Only one of them will work; the list shows it as a clash.
    Share,
    /// Leave everything as it is.
    Leave,
}

#[derive(Clone, Debug)]
struct Waiting {
    context: Context,
    action: Action,
    change: KeyChange,
    capture: KeyCapture,
    /// The key, when it is taken and the player was asked.
    asked: Option<Chord>,
}

/// Changes the keys in a set of settings.
#[derive(Clone, Debug)]
pub struct KeyMapper {
    config: InputConfig,
    waiting: Option<Waiting>,
}

impl KeyMapper {
    /// Starts with these settings.
    pub fn new(config: InputConfig) -> Self {
        Self {
            config,
            waiting: None,
        }
    }

    /// The settings as they are now. [`InputConfig::update_toml`] writes them into the player's file.
    pub fn config(&self) -> &InputConfig {
        &self.config
    }

    /// Every action which can have a key in the context, by group and then by name.
    pub fn rows(&self, context: Context, language: Language) -> Vec<KeyRow> {
        let map = self.config.keys(context);
        let usual = self.config.layout().keys(context);
        let conflicts = map.conflicts();
        let mut rows: Vec<(Group, KeyRow)> = Action::all()
            .filter(|action| map.check(*action).is_ok() && !action.is_for_debugging())
            .map(|action| {
                let text = action.text(language);
                let mut clashes = Vec::new();
                for conflict in conflicts.iter().filter(|c| c.actions.contains(&action)) {
                    clashes.extend(conflict.actions.iter().copied().filter(|a| *a != action));
                }
                clashes.sort_unstable();
                clashes.dedup();
                let row = KeyRow {
                    action,
                    group: action.group().text(language),
                    name: text.name,
                    description: text.description,
                    chords: map.chords(action).to_vec(),
                    keys: map.hint(action, language).unwrap_or_default(),
                    clashes,
                    is_usual: map.chords(action) == usual.chords(action),
                };
                (action.group(), row)
            })
            .collect();
        rows.sort_by_key(|(group, row)| (*group, row.name));
        rows.into_iter().map(|(_, row)| row).collect()
    }

    /// Waits for a key for the action. What was waited for before is forgotten.
    pub fn start(
        &mut self,
        context: Context,
        action: impl Into<Action>,
        change: KeyChange,
    ) -> Result<(), BindError> {
        let action = action.into();
        self.config.keys(context).check(action)?;
        self.waiting = Some(Waiting {
            context,
            action,
            change,
            capture: KeyCapture::new(),
            asked: None,
        });
        Ok(())
    }

    /// What a key is waited for, if one is.
    pub fn waiting(&self) -> Option<(Context, Action)> {
        self.waiting.as_ref().map(|w| (w.context, w.action))
    }

    /// Gives up waiting.
    pub fn cancel(&mut self) {
        self.waiting = None;
    }

    /// Takes in a key going down or up. Returns what came of it once the player has chosen.
    pub fn key(&mut self, key: Key, pressed: bool) -> Option<Mapped> {
        let waiting = self.waiting.as_mut().filter(|w| w.asked.is_none())?;
        let chord = match waiting.capture.key(key, pressed)? {
            Captured::Cancelled => {
                self.waiting = None;
                return Some(Mapped::Cancelled);
            }
            Captured::Chord(chord) => chord,
        };
        let mut holders = self.config.keys(waiting.context).holders(chord);
        holders.retain(|holder| *holder != waiting.action);
        if holders.is_empty() {
            self.bind(chord, Answer::Share);
            Some(Mapped::Done(chord))
        } else {
            waiting.asked = Some(chord);
            Some(Mapped::Taken { chord, holders })
        }
    }

    /// Does what the player wants with a key which is taken. Returns the key if the action got it.
    pub fn answer(&mut self, answer: Answer) -> Option<Chord> {
        let chord = self.waiting.as_ref()?.asked?;
        self.bind(chord, answer)
    }

    fn bind(&mut self, chord: Chord, answer: Answer) -> Option<Chord> {
        let Waiting {
            context,
            action,
            change,
            ..
        } = self.waiting.take()?;
        let map = self.config.keys_mut(context);
        if answer == Answer::Leave {
            return None;
        }
        if answer == Answer::Take {
            for holder in map.holders(chord) {
                map.remove(holder, chord);
            }
        }
        let mut chords = match change {
            KeyChange::Replace => Vec::new(),
            KeyChange::Add => map.chords(action).to_vec(),
        };
        chords.push(chord);
        map.set(action, &chords).ok().map(|()| chord)
    }

    /// Takes one key away from an action.
    pub fn remove(&mut self, context: Context, action: impl Into<Action>, chord: Chord) {
        self.config.keys_mut(context).remove(action, chord);
    }

    /// Takes all keys away from an action.
    pub fn clear(&mut self, context: Context, action: impl Into<Action>) -> Result<(), BindError> {
        self.config.keys_mut(context).set(action, &[])
    }

    /// Gives an action the keys of the layout again. Returns the actions which lose a key by that.
    pub fn reset(&mut self, context: Context, action: impl Into<Action>) -> Result<Vec<Action>, BindError> {
        let action = action.into();
        let usual = self.config.layout().keys(context);
        let map = self.config.keys_mut(context);
        map.set(action, &[])?;
        let mut losers = Vec::new();
        for chord in usual.chords(action) {
            losers.extend(map.add(action, *chord, OnConflict::Take)?);
        }
        losers.sort_unstable();
        losers.dedup();
        Ok(losers)
    }

    /// Gives every action the keys of a layout, also when it is the one in use.
    pub fn set_layout(&mut self, layout: KeyLayout) {
        self.waiting = None;
        self.config.set_layout(layout);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::PlayerAction as P;
    use crate::command::Command as C;

    const AT: Context = Context::Driving;

    fn mapper() -> KeyMapper {
        KeyMapper::new(InputConfig::default())
    }

    fn row(mapper: &KeyMapper, action: impl Into<Action>) -> KeyRow {
        let action = action.into();
        let rows = mapper.rows(AT, Language::English);
        rows.into_iter().find(|row| row.action == action).unwrap()
    }

    #[test]
    fn a_free_key_is_bound_at_once() {
        let mut mapper = mapper();
        assert_eq!(mapper.key(Key::F6, true), None);
        mapper.start(AT, C::BatteryToggle, KeyChange::Replace).unwrap();
        assert_eq!(mapper.waiting(), Some((AT, C::BatteryToggle.into())));
        assert_eq!(mapper.key(Key::LeftCtrl, true), None);
        let chord = Chord::ctrl(Key::F6);
        assert_eq!(mapper.key(Key::F6, true), Some(Mapped::Done(chord)));
        assert_eq!(mapper.waiting(), None);
        let battery = row(&mapper, C::BatteryToggle);
        assert_eq!(
            (battery.chords, battery.keys.as_str()),
            (vec![chord], "Ctrl + F6")
        );
        assert!(!battery.is_usual && battery.clashes.is_empty());
        mapper.start(AT, C::BatteryToggle, KeyChange::Add).unwrap();
        mapper.key(Key::F7, true);
        assert_eq!(
            row(&mapper, C::BatteryToggle).chords,
            [chord, Chord::plain(Key::F7)]
        );
        mapper.remove(AT, C::BatteryToggle, chord);
        assert_eq!(row(&mapper, C::BatteryToggle).chords, [Chord::plain(Key::F7)]);
    }

    #[test]
    fn a_taken_key_is_asked_about() {
        let chord = Chord::plain(Key::D);
        let ask = || {
            let mut mapper = mapper();
            mapper.start(AT, C::BatteryToggle, KeyChange::Replace).unwrap();
            let holders = vec![C::ReverserIncrease.into()];
            assert_eq!(mapper.key(Key::D, true), Some(Mapped::Taken { chord, holders }));
            assert_eq!(mapper.config(), &InputConfig::default());
            // keys mean nothing while the player is asked
            assert_eq!(mapper.key(Key::F6, true), None);
            mapper
        };
        let mut mapper = ask();
        assert_eq!(mapper.answer(Answer::Leave), None);
        assert_eq!(mapper.config(), &InputConfig::default());
        assert_eq!(mapper.answer(Answer::Take), None);

        let mut mapper = ask();
        assert_eq!(mapper.answer(Answer::Take), Some(chord));
        assert_eq!(row(&mapper, C::ReverserIncrease).keys, "");
        assert_eq!(row(&mapper, C::BatteryToggle).clashes, []);

        let mut mapper = ask();
        assert_eq!(mapper.answer(Answer::Share), Some(chord));
        assert_eq!(
            row(&mapper, C::ReverserIncrease).clashes,
            [C::BatteryToggle.into()]
        );
        assert_eq!(
            row(&mapper, C::BatteryToggle).clashes,
            [C::ReverserIncrease.into()]
        );

        // back to the usual key, which others lose
        assert_eq!(
            mapper.reset(AT, C::ReverserIncrease),
            Ok(vec![C::BatteryToggle.into()])
        );
        assert!(row(&mapper, C::ReverserIncrease).is_usual);
        assert_eq!(row(&mapper, C::BatteryToggle).keys, "");
    }

    #[test]
    fn its_own_key_again_is_no_clash() {
        let mut mapper = mapper();
        mapper.start(AT, C::BatteryToggle, KeyChange::Add).unwrap();
        assert_eq!(mapper.key(Key::J, true), Some(Mapped::Done(Chord::plain(Key::J))));
        assert_eq!(mapper.config(), &InputConfig::default());
    }

    #[test]
    fn escape_gives_up_and_a_key_can_be_taken_away() {
        let mut mapper = mapper();
        mapper.start(AT, C::BatteryToggle, KeyChange::Replace).unwrap();
        assert_eq!(mapper.key(Key::Escape, true), Some(Mapped::Cancelled));
        assert_eq!(mapper.waiting(), None);
        mapper.clear(AT, C::BatteryToggle).unwrap();
        assert_eq!(row(&mapper, C::BatteryToggle).keys, "");
        assert!(mapper.start(AT, P::Jump, KeyChange::Add).is_err());
        mapper.set_layout(KeyLayout::Laptop);
        assert!(row(&mapper, C::TrainBrakeRelease).is_usual);
        assert_eq!(row(&mapper, C::TrainBrakeRelease).keys, "2");
    }

    #[test]
    fn the_list_has_every_action_once_in_groups() {
        for context in Context::ALL {
            let rows = mapper().rows(context, Language::Polish);
            let offered = |a: &Action| a.takes_keys() && a.works_in(context) && !a.is_for_debugging();
            let expected = Action::all().filter(offered);
            assert_eq!(rows.len(), expected.count());
            let mut groups: Vec<_> = rows.iter().map(|row| row.group).collect();
            groups.dedup();
            let count = groups.len();
            groups.sort_unstable();
            groups.dedup();
            assert_eq!(groups.len(), count, "a group comes twice");
        }
    }
}
