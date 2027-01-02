// SPDX-License-Identifier: MPL-2.0
//! The search over all parts of the settings: those of the core, those of the launcher itself, the keys and the devices. What was found
//! stands under the name of its part and is changed right there.

use rsz_launcher_core::text::plain;

use super::*;
use crate::text::raw;
use crate::ui::key::caps;
use crate::ui::page::row;
use crate::ui::states::{empty, notice};

/// So many keys are shown among the settings at most: there are hundreds of them, and they have a list of their own.
const MOST: usize = 8;

/// Things of the launcher itself, of which the core knows nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    /// Dark or light.
    Theme,
    /// Less movement.
    Motion,
    /// The version of the program and how it is here, with a way to install it.
    Version,
    /// Updating it, and going back.
    Update,
    /// Removing it.
    Remove,
    /// The folder of the game.
    Game,
    /// Reading the content of the game again.
    Reload,
    /// Taking over what was set in the original.
    Import,
    /// The folder with the files of the player.
    Files,
    /// Putting all settings back.
    Reset,
}

impl Own {
    /// All of them, in the order they are shown.
    pub const ALL: [Self; 10] = [
        Self::Theme,
        Self::Motion,
        Self::Version,
        Self::Update,
        Self::Remove,
        Self::Game,
        Self::Reload,
        Self::Import,
        Self::Files,
        Self::Reset,
    ];

    /// The key of its name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Theme => "theme.title",
            Self::Motion => "settings.reduced_motion",
            Self::Version => "program.title",
            Self::Update => "program.updates",
            Self::Remove => "program.removal",
            Self::Game => "settings.game.folder",
            Self::Reload => "settings.content",
            Self::Import => "settings.original",
            Self::Files => "settings.files.folder",
            Self::Reset => "settings.reset_all",
        }
    }

    /// The keys of other words it is looked for with.
    fn words(self) -> &'static [&'static str] {
        match self {
            Self::Theme => &["theme.dark", "theme.light", "settings.look"],
            Self::Motion => &["settings.reduced_motion.about"],
            Self::Version => &["program.install", "program.desktop"],
            Self::Update => &["program.update", "updates.look", "updates.known.nothing"],
            Self::Remove => &["program.remove", "program.remove.files"],
            Self::Game => &["settings.game", "settings.choose_game", "settings.find_game"],
            Self::Reload => &["settings.reload", "settings.reload.about"],
            Self::Import => &["settings.import", "settings.import.about"],
            Self::Files => &["settings.files", "settings.open_folder"],
            Self::Reset => &["settings.reset_all.body"],
        }
    }

    /// The part it stands in.
    fn part(self) -> Part {
        match self {
            Self::Theme | Self::Motion => Part::of("interface").unwrap_or(Part::Program),
            _ => Part::Program,
        }
    }

    /// Whether all words of a search are in its name or in what else it is called, in either language and without the marks of letters.
    pub fn fits(self, typed: &str) -> bool {
        fits(typed, [self.name()].iter().chain(self.words()))
    }
}

/// Whether all words of a search are in the texts of these keys.
fn fits<'k>(typed: &str, keys: impl IntoIterator<Item = &'k &'static str>) -> bool {
    let mut all = String::new();
    for key in keys {
        for language in [Language::Polish, Language::English] {
            all.push_str(&plain(raw(language, key)));
            all.push(' ');
        }
    }
    let typed = plain(typed);
    let mut words = typed.split_whitespace().peekable();
    words.peek().is_some() && words.all(|word| all.contains(word))
}

impl SettingsScreen {
    /// What the search has found, part by part.
    pub(super) fn found_part(
        &mut self,
        view: &SettingsView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let found = match self.found.clone() {
            Some(Load::Ready(found)) => found,
            Some(Load::Failed(message)) => {
                let words = message.text(look(cx).language).to_owned();
                return div().child(notice(Level::Fault, words, cx));
            }
            _ => return div(),
        };
        let typed = self.typed(cx);
        let mut groups = Vec::new();
        for part in Part::all() {
            let mut rows: Vec<AnyElement> = Vec::new();
            if let Some(section) = part.section() {
                let of = |setting: &&Setting| setting.id.split('.').next() == Some(section);
                let has_width = found.iter().any(|setting| setting.id == "graphics.width");
                for setting in found.iter().filter(of) {
                    match setting.id.as_str() {
                        // they are chosen together
                        "graphics.height" if has_width => {}
                        "graphics.height" => rows.push(any(self.size_row(cx))),
                        _ => rows.push(any(self.row(setting, window, cx))),
                    }
                }
            }
            let own = Own::ALL
                .into_iter()
                .filter(|own| own.part() == part && own.fits(&typed));
            for own in own {
                rows.extend(self.own_row(own, window, cx));
            }
            if part == Part::Keys {
                rows.extend(self.found_keys(&typed, cx));
            }
            if !rows.is_empty() {
                groups.push(group(Some(part.name(view, cx)), rows));
            }
        }
        if groups.is_empty() {
            let (name, about) = (tr(cx, "settings.none"), tr(cx, "settings.none.about"));
            return div().ml(u(-24.0)).child(empty(name, about, None, cx));
        }
        parted().children(groups)
    }

    /// The first of the keys which fit, each with a way to its row, where it is changed.
    fn found_keys(&self, typed: &str, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let language = look(cx).language;
        let found = self.keys.read(cx).found(typed);
        let rows = found
            .into_iter()
            .take(MOST)
            .enumerate()
            .map(|(at, (place, key))| {
                let labels = key.keys.iter().take(2);
                let labels = labels.map(|key| caps(key.label.text(language), cx));
                let labels: Vec<_> = labels
                    .enumerate()
                    .map(|(at, caps)| div().id(("caps", at)).child(caps))
                    .collect();
                let action = key.action.clone();
                let to = button(("to-key", at), Kind::Quiet, None, tr(cx, "settings.change"), cx).on_click(
                    cx.listener(move |settings, _, window, cx| {
                        settings.go(Part::Keys, window, cx);
                        let action = action.clone();
                        settings
                            .keys
                            .update(cx, |keys, cx| keys.show(place, action, window, cx));
                    }),
                );
                let control = div()
                    .flex()
                    .items_center()
                    .gap(u(12.0))
                    .children(labels)
                    .child(to);
                let name = key.name.text(language).to_owned();
                let group = key.group.text(language).to_owned();
                any(row(
                    ("found-key", at),
                    name.into(),
                    Some(group.into()),
                    control,
                    cx,
                ))
            });
        rows.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_own_things_are_found_in_both_languages() {
        let found =
            |typed: &str| -> Vec<Own> { Own::ALL.into_iter().filter(|own| own.fits(typed)).collect() };
        assert!(found("motyw").contains(&Own::Theme));
        assert!(found("THEME").contains(&Own::Theme));
        assert!(found("aktualiz").contains(&Own::Update));
        assert!(
            found("usun").contains(&Own::Remove),
            "without the marks of letters"
        );
        assert!(found("folder").contains(&Own::Game));
        assert_eq!(found("no such thing at all"), []);
        assert_eq!(found("  "), []);
    }
}
