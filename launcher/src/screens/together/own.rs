// SPDX-License-Identifier: MPL-2.0
//! The player's own drive, before it is opened to others, and with its code while it is open.

use gpui_kit::px;

use super::*;
use crate::logic::board::Entry;
use crate::text::trn;
use crate::ui::choice::options;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::states::{bar, empty, notice};
use crate::ui::{heading, main_button, room, text};

/// So many trains are listed before the player asks for all.
const FEW: usize = 6;
/// With so much room beside the board the words and the trains stand side by side.
const BESIDE: f32 = 960.0;

impl Together {
    /// The line of one's own drive on the board: when, what, and whose it is.
    pub(super) fn own_line(&self, cx: &App) -> (Option<String>, SharedString, SharedString) {
        let desk = self.desk.read(cx);
        let entry = desk.duty();
        let title = match entry {
            Some(entry) => entry.title.clone().into(),
            None if desk.choice.scenery.is_some() => desk.choice.titles(look(cx).language).0.into(),
            None if desk.board.is_waiting() => tr(cx, "library.reading"),
            None => tr(cx, "ticket.empty"),
        };
        let whose = if self.open(desk).is_some() {
            "together.own.open"
        } else {
            "together.own"
        };
        (entry.and_then(Entry::time), title, tr(cx, whose))
    }

    /// Without the game there is nothing to drive, alone or with others.
    pub(super) fn no_game(&self, cx: &mut Context<Self>) -> AnyElement {
        let find = button("find-game", Kind::Plain, None, tr(cx, "nogame.find"), cx).on_click(cx.listener(
            |together, _, _, cx| {
                together.desk.update(cx, |desk, cx| desk.go(Screen::Settings, cx));
            },
        ));
        any(empty(
            tr(cx, "nogame.title"),
            tr(cx, "nogame.about"),
            Some(find),
            cx,
        ))
    }

    /// The way back to the board in a narrow window.
    pub(super) fn back(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        (!page::is_two(window, cx)).then(|| {
            let back = button("back", Kind::Plain, None, tr(cx, "drive.back"), cx).on_click(cx.listener(
                |together, _, _, cx| {
                    together.looking = false;
                    cx.notify();
                },
            ));
            div().pb(u(12.0)).child(back)
        })
    }

    /// The words and the trains, beside each other where there is room.
    pub(super) fn beside(
        &self,
        key: &str,
        words: Div,
        trains: Option<Div>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let here = appeared(SharedString::from(format!("told-{key}")), MOVE, window, cx);
        let page_of = div().id("told").opacity(here).pb(u(24.0)).flex().gap(u(24.0));
        if page::beside(window, cx) >= BESIDE && trains.is_some() {
            page_of
                .items_start()
                .gap(u(48.0))
                .child(words.flex_1().min_w_0())
                .children(trains.map(|trains| trains.flex_none().w(u(420.0))))
        } else {
            page_of.flex_col().child(words).children(trains)
        }
    }

    pub(super) fn own(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let desk = self.desk.read(cx);
        if let Some(open) = self.open(desk).cloned() {
            return self.opened(&open.code, &open.link, window, cx);
        }
        let entry = desk.duty().cloned();
        let scenery = desk.choice.scenery.clone();
        let convoy = desk.stage.convoy.clone();
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = page::shares(size, true, foot::FOOT);
        let scale = look(cx).scale;
        let train = (shares.train > 0.0 && entry.is_some()).then(|| {
            let (inset, rail) = (px(56.0 * scale), px(page::RAIL * scale));
            any(convoy.read(cx).place(shares.metre * scale, inset, rail))
        });
        let (_, title, _) = self.own_line(cx);
        let facts = entry.as_ref().map(|entry| {
            let facts = duty::facts(entry, cx);
            match entry.time() {
                Some(time) => format!("{time} · {facts}").into(),
                None => facts.into(),
            }
        });
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(self.back(window, cx))
            .child(page::name_on_picture(title, facts, window, cx));
        let change = if scenery.is_some() {
            "host.change"
        } else {
            "host.choose"
        };
        let change = button("change-drive", Kind::Plain, None, tr(cx, change), cx).on_click(cx.listener(
            |together, _, _, cx| {
                together.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx));
            },
        ));
        let reach = match self.hosting.reach {
            rsz_launcher_core::play::Reach::Internet => "host.internet.about",
            rsz_launcher_core::play::Reach::Local => "host.local.about",
            rsz_launcher_core::play::Reach::Localhost => "host.localhost.about",
        };
        let words = div().flex().flex_col().items_start().gap(u(16.0)).max_w(u(640.0));
        let desk = self.desk.read(cx);
        let words = match &desk.board {
            // nothing can be chosen yet, and it takes a while only once
            Load::Waiting if scenery.is_none() => {
                let reads = desk
                    .reading
                    .as_ref()
                    .map(|reading| bar(SharedString::default(), Some(reading), cx));
                words.children(reads.map(|bar| div().w(u(420.0)).max_w_full().child(bar)))
            }
            Load::Failed(message) if scenery.is_none() => words.child(notice(
                Level::Fault,
                message.text(look(cx).language).to_owned(),
                cx,
            )),
            _ => words
                .child(
                    div()
                        .prose()
                        .child(text(format!("{} {}", tr(cx, reach), tr(cx, "host.go.about")))),
                )
                .child(change),
        };
        let file = scenery.map(|(file, _)| file).unwrap_or_default();
        let others = self.desk.read(cx).board.ready().map(|board| board.others(&file));
        let trains = self.trains("host.trains", others.unwrap_or_default(), cx);
        let below = self.beside(&format!("own-{file}"), words, trains, window, cx);
        page::told("together", shares, hero, train, below, &self.scroll)
    }

    /// The code of the drive which is open, large enough to read it aloud, and the invitation to send.
    fn opened(&self, code: &Option<String>, link: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = foot::without_train(page::shares(size, true, foot::FOOT));
        let title = code
            .clone()
            .map_or_else(|| tr(cx, "host.no_code"), SharedString::from);
        let about = tr(
            cx,
            if code.is_some() {
                "host.code"
            } else {
                "host.no_code.about"
            },
        );
        let link = link.to_owned();
        let copy = main_button("copy-invitation", tr(cx, "host.copy"), true, window, cx).on_click(
            cx.listener(move |together, _, _, cx| together.desk.update(cx, |desk, cx| desk.copy(&link, cx))),
        );
        let only_code = code.clone().map(|code| {
            button("copy-code", Kind::Quiet, None, tr(cx, "host.copy.code"), cx).on_click(cx.listener(
                move |together, _, _, cx| together.desk.update(cx, |desk, cx| desk.copy(&code, cx)),
            ))
        });
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(self.back(window, cx))
            .child(page::name_on_picture(title, Some(about), window, cx));
        let deeds = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(u(12.0))
            .pt(u(8.0))
            .child(copy)
            .children(only_code);
        let (time, title, _) = self.own_line(cx);
        let drive = match time {
            Some(time) => format!("{time} {title}").into(),
            None => title,
        };
        let words = div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .child(deeds)
            .child(div().prose().text_color(ink(palette(cx).soft)).child(text(drive)));
        let below = self.beside("open", words, None, window, cx);
        page::told("together", shares, hero, None, below, &self.scroll)
    }

    /// Trains of a scenery, to know what there is for the others.
    pub(super) fn trains(&self, name: &'static str, all: Vec<usize>, cx: &mut Context<Self>) -> Option<Div> {
        let board = self.desk.read(cx).board.ready()?;
        let count = all.len();
        let most = if self.all_trains { count } else { FEW };
        let rows = all.into_iter().take(most).filter_map(|place| {
            let entry = board.entries.get(place)?;
            let line = duty::departure(entry, false, cx).px(u(0.0));
            Some(
                div()
                    .id(("train", place))
                    .role(gpui_kit::Role::ListItem)
                    .child(line),
            )
        });
        let rows: Vec<_> = rows.collect();
        if rows.is_empty() {
            return None;
        }
        let more = (count > FEW).then(|| {
            let key = if self.all_trains {
                "drive.others.fewer"
            } else {
                "drive.others.all"
            };
            let words = trf(cx, key, &[("count", &count.to_string())]);
            button("all-trains", Kind::Quiet, None, words, cx)
                .ml(u(-10.0))
                .mt(u(4.0))
                .on_click(cx.listener(|together, _, _, cx| {
                    together.all_trains = !together.all_trains;
                    cx.notify();
                }))
        });
        let list = div()
            .id("trains")
            .role(gpui_kit::Role::List)
            .aria_label(tr(cx, name))
            .flex()
            .flex_col()
            .w_full()
            .children(rows);
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .max_w(u(640.0))
                .child(heading(tr(cx, name)))
                .child(list)
                .children(more),
        )
    }

    /// What is chosen rarely about one's own drive, over the button for more.
    pub(super) fn more(&mut self, name_too: bool, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let part = |words: SharedString| div().flex().flex_col().gap(u(6.0)).child(faint(words, cx));
        let password = field("own-password", None, &self.fields.own_password, window, cx).bg(ink(p.hover));
        let player = name_too.then(|| {
            let player = field("player-name", None, &self.fields.player, window, cx).bg(ink(p.hover));
            part(tr(cx, "together.name")).child(player)
        });
        let of_ask = cx.entity();
        let change = move |on, _: &mut Window, cx: &mut App| {
            of_ask.update(cx, |together, cx| {
                together.hosting.ask = on;
                cx.notify();
            });
        };
        let ask = crate::ui::choice::switch("ask-first", tr(cx, "host.ask"), self.hosting.ask, change, cx);
        let of_role = cx.entity();
        let roles = Role::ALL.map(|role| (role, tr(cx, crate::logic::together::role_name(role))));
        let role = options(
            "host-role",
            tr(cx, "role.wish"),
            roles,
            self.hosting.role,
            cx,
            move |role, _, cx| {
                of_role.update(cx, |together, cx| {
                    together.hosting.role = role;
                    cx.notify();
                });
            },
        );
        div()
            .flex()
            .flex_col()
            .w(u(320.0))
            .gap(u(16.0))
            .p(u(16.0))
            .children(player)
            .child(ask)
            .child(part(tr(cx, "host.password")).child(password))
            .child(part(tr(cx, "role.wish")).child(role))
    }

    /// What is known to be played there, for the line on the board.
    pub(super) fn what_is_played(&self, invitation: &str, cx: &App) -> Option<SharedString> {
        let (comparison, _) = self.seen_of(invitation)?;
        let title = self.scene_of(invitation, cx).map(|scene| scene.title);
        let title = title.unwrap_or_else(|| comparison.scenery.clone());
        Some(if comparison.same {
            title.into()
        } else {
            let count = trn(cx, "join.differences", comparison.count as usize);
            format!("{title} · {count}").into()
        })
    }
}
