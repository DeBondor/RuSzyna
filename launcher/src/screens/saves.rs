// SPDX-License-Identifier: MPL-2.0
//! The saved drives on the first page: going on with one, giving it a name, and deleting it.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, FontWeight, ObjectFit, SharedString, Subscription, Window, div, img};
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::saves::SavedDrive;

use crate::assets::Icon;
use crate::desk::Desk;
use crate::logic::saves;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::input::{field, field_state, name};
use crate::ui::states::notice;
use crate::ui::{Kind, button, card, faint, icon, icon_button, text, title};

/// So many stand on the page before one asks for all.
const FEW: usize = 3;

/// The list of saved drives.
pub struct Saves {
    desk: Entity<Desk>,
    all: bool,
    /// The drive which gets another name now.
    renaming: Option<String>,
    typed: Entity<InputState>,
    _watching: Vec<Subscription>,
}

impl Saves {
    /// The drives are with the desk already.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let typed = field_state(tr(cx, "saves.name"), "", window, cx);
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&typed, |saves, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    saves.rename(cx);
                }
            }),
        ];
        Self {
            desk,
            all: false,
            renaming: None,
            typed,
            _watching: watching,
        }
    }

    fn begin_renaming(&mut self, save: &SavedDrive, window: &mut Window, cx: &mut Context<Self>) {
        let (label, now) = (tr(cx, "saves.name"), save.header.name.clone());
        self.typed.update(cx, |state, cx| {
            name(state, label);
            state.set_value(now, window, cx);
            state.focus(window, cx);
        });
        self.renaming = Some(save.id.clone());
        cx.notify();
    }

    fn rename(&mut self, cx: &mut Context<Self>) {
        let name = self.typed.read(cx).value().trim().to_owned();
        if let Some(id) = self.renaming.take() {
            let request = Request::RenameSave { id, name };
            self.desk.update(cx, |desk, cx| desk.change_saves(request, cx));
        }
        cx.notify();
    }

    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        let words = (
            tr(cx, "saves.remove"),
            tr(cx, "saves.remove.body"),
            tr(cx, "saves.remove.yes"),
        );
        let of = self.desk.clone();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let request = Request::RemoveSave { id: id.clone() };
                    of.update(cx, |desk, cx| desk.change_saves(request, cx));
                },
                cx,
            );
        });
    }

    fn picture(save: &SavedDrive, cx: &Context<Self>) -> Div {
        let p = palette(cx);
        let frame = div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(u(80.0))
            .h(u(45.0))
            .rounded(u(2.0))
            .overflow_hidden()
            .bg(ink(p.raised));
        match &save.picture {
            Some(picture) => frame.child(img(picture.clone()).size_full().object_fit(ObjectFit::Cover)),
            None => frame.child(icon(Icon::Train, 20.0).text_color(ink(p.faint))),
        }
    }

    fn row(
        &self,
        place: usize,
        save: &SavedDrive,
        can_go: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let look = look(cx);
        let p = look.palette;
        let of_kind = tr(cx, saves::kind_name(save));
        let name: SharedString = saves::name(save).map_or(of_kind, Into::into);
        let about = saves::about(
            save,
            crate::format::now(),
            look.language,
            &tr(cx, "today"),
            &tr(cx, "yesterday"),
        );
        let (id, of_name, of_remove) = (save.id.clone(), save.clone(), save.id.clone());
        let renaming = self.renaming.as_ref() == Some(&save.id);
        let middle = div().flex().flex_col().flex_1().min_w(u(190.0));
        let middle = if renaming {
            middle.child(field("rename-save", None, &self.typed, window, cx))
        } else {
            middle
                .child(
                    div()
                        .text_size(u(15.5))
                        .line_height(u(21.0))
                        .font_weight(FontWeight::BOLD)
                        .truncate()
                        .child(text(name.clone())),
                )
                .child(faint(about, cx).truncate())
        };
        let label = |key: &'static str| trf(cx, key, &[("name", &name)]);
        let (words_go, words_name, words_away) = (
            label("saves.go.of"),
            label("saves.rename.of"),
            label("saves.remove.of"),
        );
        let buttons = div().flex().flex_none().items_center().gap(u(4.0));
        let buttons = if renaming {
            buttons
                .child(
                    button(
                        ("name-it", place),
                        Kind::Plain,
                        Some(Icon::Check),
                        tr(cx, "saves.rename.yes"),
                        cx,
                    )
                    .on_click(cx.listener(|saves, _, _, cx| saves.rename(cx))),
                )
                .child(
                    icon_button(("leave-name", place), Icon::Close, tr(cx, "cancel"), cx).on_click(
                        cx.listener(|saves, _, _, cx| {
                            saves.renaming = None;
                            cx.notify();
                        }),
                    ),
                )
        } else {
            buttons
                .child(
                    button(
                        ("go-on", place),
                        Kind::Plain,
                        Some(Icon::Right),
                        tr(cx, "saves.go"),
                        cx,
                    )
                    .accessibility_label(words_go)
                    .disabled(!can_go || save.fault.is_some())
                    .on_click(cx.listener(move |saves, _, _, cx| {
                        let id = id.clone();
                        saves.desk.update(cx, |desk, cx| desk.go_on(id, cx));
                    })),
                )
                .child(
                    icon_button(("rename", place), Icon::Document, words_name, cx)
                        .disabled(save.fault.is_some())
                        .on_click(cx.listener(move |saves, _, window, cx| {
                            saves.begin_renaming(&of_name, window, cx);
                        })),
                )
                .child(
                    icon_button(("remove-save", place), Icon::Bin, words_away, cx)
                        .on_click(cx.listener(move |saves, _, _, cx| saves.remove(of_remove.clone(), cx))),
                )
        };
        div()
            .flex()
            .flex_col()
            .gap(u(6.0))
            .px(u(14.0))
            .py(u(9.0))
            .border_t_1()
            .border_color(ink(p.rule))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(u(12.0))
                    .child(Self::picture(save, cx))
                    .child(middle)
                    .child(buttons),
            )
            .children(
                save.fault
                    .as_ref()
                    .map(|fault| notice(fault.level, fault.message.text(look.language).to_owned(), cx)),
            )
    }
}

impl Render for Saves {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let desk = self.desk.read(cx);
        let saves = desk.saves.clone();
        let can_go = desk.state.ready().is_some_and(|state| state.can_play) && !desk.is_playing();
        if saves.is_empty() {
            return div();
        }
        let shown = if self.all { saves.len() } else { FEW };
        let more = saves.len() > FEW;
        let rows: Vec<_> = saves
            .iter()
            .take(shown)
            .enumerate()
            .map(|(place, save)| self.row(place, save, can_go, window, cx))
            .collect();
        let words = if self.all {
            tr(cx, "saves.fewer")
        } else {
            tr(cx, "saves.all")
        };
        card(cx)
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(u(10.0))
                    .px(u(14.0))
                    .py(u(9.0))
                    .child(title(tr(cx, "saves.title"), cx))
                    .child(faint(trn(cx, "count.saves", saves.len()), cx)),
            )
            .children(rows)
            .when(more, |this| {
                this.child(
                    div()
                        .flex()
                        .px(u(8.0))
                        .py(u(6.0))
                        .border_t_1()
                        .border_color(ink(palette(cx).rule))
                        .child(
                            button(
                                "all-saves",
                                Kind::Quiet,
                                Some(if self.all { Icon::Up } else { Icon::Down }),
                                words,
                                cx,
                            )
                            .on_click(cx.listener(|saves, _, _, cx| {
                                saves.all = !saves.all;
                                cx.notify();
                            })),
                        ),
                )
            })
    }
}
