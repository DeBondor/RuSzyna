// SPDX-License-Identifier: MPL-2.0
//! The saved drives on the first page: going on with one, giving it a name, and deleting it.

use gpui_kit::base::Button;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, Entity, ObjectFit, SharedString, Subscription, Window, div, img};
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::saves::SavedDrive;

use crate::assets::Icon;
use crate::desk::Desk;
use crate::logic::saves;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::input::{field, field_state, name};
use crate::ui::letters::Letters as _;
use crate::ui::states::notice;
use crate::ui::{Kind, button, heading, icon_button, ring, silent};

/// So many stand on the page before one asks for all.
const FEW: usize = 4;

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
        let frame = div()
            .flex_none()
            .w(u(80.0))
            .h(u(45.0))
            .rounded(u(4.0))
            .overflow_hidden()
            .bg(ink(palette(cx).raised));
        match &save.picture {
            Some(picture) => frame.child(img(picture.clone()).size_full().object_fit(ObjectFit::Cover)),
            None => frame,
        }
    }

    /// The field for another name, in the place of the old one.
    fn renamed(&self, place: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(u(8.0))
            .child(field("rename-save", None, &self.typed, window, cx).flex_1())
            .child(
                button(
                    ("name-it", place),
                    Kind::Plain,
                    None,
                    tr(cx, "saves.rename.yes"),
                    cx,
                )
                .on_click(cx.listener(|saves, _, _, cx| saves.rename(cx))),
            )
            .child(
                icon_button(("leave-name", place), Icon::Close, tr(cx, "cancel"), cx).on_click(cx.listener(
                    |saves, _, _, cx| {
                        saves.renaming = None;
                        cx.notify();
                    },
                )),
            )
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
        let label = |key: &'static str| trf(cx, key, &[("name", &name)]);
        let (words_go, words_name, words_away) = (
            label("saves.go.of"),
            label("saves.rename.of"),
            label("saves.remove.of"),
        );
        let (id, of_name, of_remove) = (save.id.clone(), save.clone(), save.id.clone());
        let line = div().flex().items_center().gap(u(8.0)).min_h(u(61.0));
        let line = if self.renaming.as_ref() == Some(&save.id) {
            line.child(Self::picture(save, cx))
                .child(self.renamed(place, window, cx))
        } else {
            let can_go = can_go && save.fault.is_none();
            let go = Button::new(("go-on", place))
                .accessibility_label(words_go)
                .disabled(!can_go)
                .flex_1()
                .min_w_0()
                .justify_start()
                .gap(u(14.0))
                .p(u(8.0))
                .rounded(u(6.0))
                .when(can_go, |this| {
                    this.cursor_pointer().hover(move |style| style.bg(ink(p.hover)))
                })
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .on_click(cx.listener(move |saves, _, _, cx| {
                    let id = id.clone();
                    saves.desk.update(cx, |desk, cx| desk.go_on(id, cx));
                }))
                .child(Self::picture(save, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().control().strong().truncate().child(silent(name.clone())))
                        .child(
                            div()
                                .data()
                                .text_color(ink(p.soft))
                                .truncate()
                                .child(silent(about)),
                        ),
                );
            line.child(go)
                .child(
                    icon_button(("rename", place), Icon::Pen, words_name, cx)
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
            .child(line)
            .children(save.fault.as_ref().map(|fault| {
                let words = fault.message.text(look.language).to_owned();
                notice(fault.level, words, cx).pl(u(102.0)).pb(u(8.0))
            }))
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
        let rows: Vec<_> = saves
            .iter()
            .take(shown)
            .enumerate()
            .map(|(place, save)| self.row(place, save, can_go, window, cx))
            .collect();
        let words = if self.all {
            tr(cx, "saves.fewer")
        } else {
            trf(cx, "saves.all", &[("count", &saves.len().to_string())])
        };
        div()
            .flex()
            .flex_col()
            .child(heading(tr(cx, "saves.title")).px(u(8.0)).pb(u(6.0)))
            .children(rows)
            .when(saves.len() > FEW, |this| {
                this.child(div().flex().pt(u(4.0)).child(
                    button("all-saves", Kind::Quiet, None, words, cx).on_click(cx.listener(
                        |saves, _, _, cx| {
                            saves.all = !saves.all;
                            cx.notify();
                        },
                    )),
                ))
            })
    }
}
