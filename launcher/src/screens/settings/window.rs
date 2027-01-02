// SPDX-License-Identifier: MPL-2.0
//! What the core has no settings for: how the launcher looks and moves, the game it uses, and the files of the player.

use super::*;
use crate::theme::ThemeChoice;
use crate::ui::choice::{segments, switch};
use crate::ui::page::row;
use crate::ui::states::notice;
use crate::ui::wrap;

impl SettingsScreen {
    /// The part about the program itself and the game it uses.
    pub(super) fn program_page(
        &mut self,
        view: &SettingsView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let groups = [
            ("program.title", &[Own::Version, Own::Update, Own::Remove][..]),
            ("settings.game", &[Own::Game, Own::Reload, Own::Import]),
            ("settings.files", &[Own::Files, Own::Reset]),
        ];
        let mut all = view.sections.iter().flat_map(|section| &section.settings);
        let choice = all.find(|setting| setting.id == "general.updates").cloned();
        parted().children(groups.map(|(heading, rows)| {
            let mut shown = Vec::new();
            for own in rows {
                shown.extend(self.own_row(*own, window, cx));
                // what the launcher does about newer versions by itself stands with them
                let choice = (*own == Own::Update).then(|| choice.clone()).flatten();
                shown.extend(choice.map(|choice| any(self.row(&choice, window, cx))));
            }
            let rows = shown;
            group(Some(tr(cx, heading)), rows)
        }))
    }

    /// The row of one of the launcher's own things, if there is anything to say of it now.
    pub(super) fn own_row(&mut self, own: Own, _: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let name = tr(cx, own.name());
        match own {
            Own::Theme => Some(self.theme_row(name, cx)),
            Own::Motion => Some(self.motion_row(name, cx)),
            Own::Game => Some(self.game_row(name, cx)),
            Own::Reload | Own::Import => Some(self.content_row(own, name, cx)),
            Own::Files => self.files_row(name, cx),
            Own::Reset => {
                let deed = button(
                    "reset-all",
                    Kind::Grave,
                    None,
                    tr(cx, "settings.reset_all.yes"),
                    cx,
                )
                .on_click(cx.listener(|settings, _, _, cx| settings.reset_all(cx)));
                Some(any(row("reset", name, None, deed, cx)))
            }
            Own::Version => Some(self.version_row(cx)),
            Own::Update => self.update_row(name, cx),
            Own::Remove => self.removal_row(name, cx),
        }
    }

    fn theme_row(&self, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let desk = self.desk.clone();
        let themes = [
            (ThemeChoice::System, tr(cx, "theme.system")),
            (ThemeChoice::Dark, tr(cx, "theme.dark")),
            (ThemeChoice::Light, tr(cx, "theme.light")),
        ];
        let now = self.desk.read(cx).memory.theme;
        let take = move |theme, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| desk.remember(|memory| memory.theme = theme, cx));
        };
        let control = segments("theme", name.clone(), themes, Some(now), take, cx);
        any(row("row-theme", name, None, control, cx))
    }

    fn motion_row(&self, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let desk = self.desk.clone();
        let on = self.desk.read(cx).memory.reduced_motion;
        let take = move |on, _: &mut Window, cx: &mut App| {
            desk.update(cx, |desk, cx| {
                desk.remember(|memory| memory.reduced_motion = on, cx)
            });
        };
        let control = switch("motion", "".into(), on, take, cx).accessibility_label(name.clone());
        any(row(
            "row-motion",
            name,
            Some(tr(cx, "settings.reduced_motion.about")),
            control,
            cx,
        ))
    }

    /// Where the game is, what is wrong with it, and how to take another one.
    fn game_row(&self, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let state = self.desk.read(cx).state.ready();
        let game = state.and_then(|state| state.game.clone());
        let (about, findings) = match &game {
            Some(game) => {
                let place = game.found.root.display().to_string();
                let version = game.version.clone();
                let about = version.map_or_else(|| place.clone(), |version| format!("{place}\n{version}"));
                let findings = notices("game-findings", &game.found.check.findings, cx).map(any);
                (about.into(), findings)
            }
            None => (tr(cx, "settings.game.none"), None),
        };
        let deeds = wrap(8.0)
            .child(
                button("find-games", Kind::Quiet, None, tr(cx, "settings.find_game"), cx)
                    .on_click(cx.listener(|settings, _, _, cx| find_game(&settings.desk, cx))),
            )
            .child(
                button(
                    "choose-game",
                    Kind::Plain,
                    None,
                    tr(cx, "settings.choose_game"),
                    cx,
                )
                .on_click(cx.listener(|settings, _, _, cx| choose_game(&settings.desk, cx))),
            );
        any(div()
            .flex()
            .flex_col()
            .child(row("row-game", name, Some(about), deeds, cx))
            .when(game.is_none(), |this| {
                this.child(notice(Level::Warning, tr(cx, "nogame.about"), cx).pb(u(12.0)))
            })
            .children(findings.map(|findings| div().pb(u(12.0)).child(findings))))
    }

    /// Reading the content of the game again, and taking over what was set in it.
    fn content_row(&self, own: Own, name: SharedString, cx: &mut Context<Self>) -> AnyElement {
        let game = self.desk.read(cx).state.ready();
        let no_game = game.is_none_or(|state| state.game.is_none());
        let (id, about, deed) = if own == Own::Reload {
            let deed = button("reload", Kind::Plain, None, tr(cx, "settings.reload"), cx)
                .disabled(no_game)
                .on_click(cx.listener(|settings, _, _, cx| {
                    settings.desk.update(cx, |desk, cx| desk.read_library(true, cx));
                }));
            ("row-reload", "settings.reload.about", deed)
        } else {
            let deed = button("import", Kind::Plain, None, tr(cx, "settings.import"), cx)
                .disabled(no_game)
                .on_click(cx.listener(|settings, _, _, cx| settings.import(cx)));
            ("row-import", "settings.import.about", deed)
        };
        any(row(id, name, Some(tr(cx, about)), deed, cx))
    }

    fn files_row(&self, name: SharedString, cx: &mut Context<Self>) -> Option<AnyElement> {
        let home = self.desk.read(cx).state.ready()?.home.clone();
        let place = home.display().to_string().into();
        let deed = button("open-home", Kind::Plain, None, tr(cx, "settings.open_folder"), cx)
            .on_click(move |_, _, cx| cx.reveal_path(&home));
        Some(any(row("row-files", name, Some(place), deed, cx)))
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::ImportSettings {},
            cx,
            |settings, result, cx| {
                settings.desk.update(cx, |desk, cx| {
                    match answer!(result, Response::Imported(imported) => imported) {
                        Ok(imported) => {
                            let count = crate::text::trn(cx, "settings.imported", imported.settings.len());
                            desk.tell(Level::Note, count, cx);
                            for notice in &imported.notices {
                                desk.tell_notice(notice, cx);
                            }
                        }
                        Err(message) => desk.tell_failure(&message, cx),
                    }
                    desk.ask_settings(cx);
                    desk.ask_state(cx);
                });
                settings.keys.update(cx, |keys, cx| keys.load(cx));
            },
        );
    }

    fn reset_all(&mut self, cx: &mut Context<Self>) {
        let words = (
            tr(cx, "settings.reset_all"),
            tr(cx, "settings.reset_all.body"),
            tr(cx, "settings.reset_all.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let _gone = this.update(cx, |this, cx| this.send(Request::ResetSetting { id: None }, cx));
                },
                cx,
            );
        });
    }
}

/// Looks for the game and takes the first which can be used.
fn find_game(desk: &Entity<Desk>, cx: &mut Context<SettingsScreen>) {
    desk.update(cx, |desk, cx| {
        ask(
            &desk.backend(),
            Request::FindGames {},
            cx,
            |desk, result, cx| match answer!(result, Response::Games(games) => games) {
                Ok(games) => match games.into_iter().find(|game| game.check.is_usable()) {
                    Some(game) => take_game(desk, game.root, cx),
                    None => desk.tell(Level::Warning, tr(cx, "first.game.none"), cx),
                },
                Err(message) => desk.tell_failure(&message, cx),
            },
        );
    });
}
