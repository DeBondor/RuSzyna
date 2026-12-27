// SPDX-License-Identifier: MPL-2.0
//! The invitations which are kept: adding, removing, and taking the whole list from others or giving it to them.

use super::*;
use crate::ui::ring;

impl Together {
    /// Keeps the chosen invitation under the name which was typed, or gives one which is kept that name.
    pub(super) fn keep(&mut self, cx: &mut Context<Self>) {
        let name = self.fields.server.read(cx).value().trim().to_owned();
        if let Some(invitation) = self.chosen.clone().filter(|_| !name.is_empty()) {
            self.send(Request::AddServer(Server { name, invitation }), cx);
        }
    }

    /// Asks whether an invitation may go: nobody can say it again but the host.
    pub(super) fn ask_to_remove(&mut self, server: &Server, cx: &mut Context<Self>) {
        let words = (
            trf(cx, "servers.remove.question", &[("name", &server.name)]),
            tr(cx, "servers.remove.about"),
            tr(cx, "servers.remove"),
        );
        let (this, invitation) = (cx.entity().downgrade(), server.invitation.clone());
        let deed = move |_: &mut Window, cx: &mut App| {
            let invitation = invitation.clone();
            let _gone = this.update(cx, |together, cx| {
                if together.chosen.as_ref() == Some(&invitation) {
                    together.chosen = None;
                    together.set_the_stage(cx);
                }
                // the same one may still stand in the field over the board
                together.guest = None;
                together.send(Request::RemoveServer { invitation }, cx);
            });
        };
        self.desk
            .update(cx, |desk, cx| desk.question(words, true, deed, cx));
    }

    fn import_file(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(cx, "servers.from_file")),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let from = path.to_string_lossy().into_owned();
                let _gone = this.update(cx, |this, cx| this.send(Request::ImportServers { from }, cx));
            }
        })
        .detach();
    }

    pub(super) fn import_address(&mut self, cx: &mut Context<Self>) {
        let typed = self.fields.address.read(cx).value().trim().to_owned();
        if crate::link::page(&typed).is_none() {
            let words = tr(cx, "servers.address.wrong");
            self.desk
                .update(cx, |desk, cx| desk.tell(Level::Warning, words, cx));
            return;
        }
        self.send(Request::ImportServers { from: typed }, cx);
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_new_path(&home(), Some("ruszyna.servers"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| {
                ask(
                    &this.desk.read(cx).backend(),
                    Request::ExportServers { to },
                    cx,
                    |this, result, cx| {
                        tell_written(&this.desk, answer!(result, Response::File(file) => file), cx);
                    },
                );
            });
        })
        .detach();
    }

    /// Taking a list in and giving it away, over a quiet button at the foot of the board.
    pub(super) fn exchange(&self, cx: &mut Context<Self>) -> gpui_kit::base::Popover {
        let p = palette(cx);
        let words = tr(cx, "servers.list");
        let trigger = gpui_kit::base::Button::new("exchange")
            .accessibility_label(words.clone())
            .h(u(36.0))
            .px(u(10.0))
            .rounded(u(6.0))
            .control()
            .text_color(ink(p.soft))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)).text_color(ink(p.ink)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .child(silent(words));
        let of = cx.entity();
        gpui_kit::base::Popover::new("list-of-servers")
            .anchor(gpui_kit::Anchor::BottomLeft)
            .offset(gpui_kit::px(8.0))
            .trigger(trigger)
            .content(move |_, window, cx| {
                let popover = cx.entity();
                let content = of.update(cx, |together, cx| together.exchanging(&popover, window, cx));
                crate::ui::floating(cx).child(content)
            })
    }

    fn exchanging(
        &self,
        popover: &Entity<gpui_kit::base::PopoverState>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = palette(cx);
        let close = |popover: &Entity<gpui_kit::base::PopoverState>| {
            let popover = popover.clone();
            move |window: &mut Window, cx: &mut App| popover.update(cx, |state, cx| state.dismiss(window, cx))
        };
        let (of_file, of_address, of_export) = (close(popover), close(popover), close(popover));
        let address = field("address", None, &self.fields.address, window, cx).bg(ink(p.hover));
        div()
            .flex()
            .flex_col()
            .w(u(340.0))
            .gap(u(16.0))
            .p(u(16.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(6.0))
                    .child(faint(tr(cx, "servers.address"), cx))
                    .child(div().flex().gap(u(8.0)).child(address.flex_1().min_w_0()).child(
                        button("import-now", Kind::Plain, None, tr(cx, "servers.fetch"), cx).on_click(
                            cx.listener(move |together, _, window, cx| {
                                together.import_address(cx);
                                of_address(window, cx);
                            }),
                        ),
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    // the words of the buttons stand under those of the rest
                    .ml(u(-10.0))
                    .child(
                        button("import-file", Kind::Quiet, None, tr(cx, "servers.from_file"), cx).on_click(
                            cx.listener(move |together, _, window, cx| {
                                of_file(window, cx);
                                together.import_file(cx);
                            }),
                        ),
                    )
                    .child(
                        button("export", Kind::Quiet, None, tr(cx, "servers.export"), cx)
                            .disabled(self.saved().is_empty())
                            .on_click(cx.listener(move |together, _, window, cx| {
                                of_export(window, cx);
                                together.export(cx);
                            })),
                    ),
            )
    }
}
