// SPDX-License-Identifier: MPL-2.0
//! The list of servers, and giving it to others.

use super::*;

impl Together {
    pub(super) fn add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Typed::Whole(invitation) = self.typed(cx) else {
            return;
        };
        let typed = self.server_name.read(cx).value().trim().to_owned();
        self.server_name
            .update(cx, |state, cx| state.set_value("", window, cx));
        let name = if typed.is_empty() {
            tr(cx, "servers.unnamed").to_string()
        } else {
            typed
        };
        self.send(Request::AddServer(Server { name, invitation }), cx);
    }

    pub(super) fn import_file(&mut self, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(cx, "servers.import")),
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
        let typed = self.address.read(cx).value().trim().to_owned();
        if crate::link::page(&typed).is_none() || !typed.starts_with("https://") {
            self.desk.update(cx, |desk, cx| {
                desk.tell(Level::Warning, tr(cx, "servers.address.wrong"), cx)
            });
            return;
        }
        self.from_address = false;
        self.send(Request::ImportServers { from: typed }, cx);
        cx.notify();
    }

    pub(super) fn export(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn server(&self, place: usize, server: &Server, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let (invitation, gone) = (server.invitation.clone(), server.invitation.clone());
        div()
            .flex()
            .items_center()
            .border_b_1()
            .border_color(ink(p.rule))
            .child(
                Button::new(("server", place))
                    .accessibility_label(trf(cx, "servers.take", &[("name", &server.name)]))
                    .flex_1()
                    .min_w_0()
                    .justify_start()
                    .gap(u(10.0))
                    .px(u(4.0))
                    .py(u(9.0))
                    .rounded(u(2.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(ink(p.raised)))
                    .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
                    .on_click(cx.listener(move |together, _, window, cx| {
                        together.invited(&invitation, window, cx);
                        together.sent = false;
                    }))
                    .child(icon(Icon::Globe, 17.0).text_color(ink(p.faint)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .child(silent(server.name.clone())),
                    ),
            )
            .child(
                icon_button(
                    ("server-away", place),
                    Icon::Bin,
                    trf(cx, "servers.remove", &[("name", &server.name)]),
                    cx,
                )
                .on_click(cx.listener(move |together, _, _, cx| {
                    let invitation = gone.clone();
                    together.send(Request::RemoveServer { invitation }, cx);
                })),
            )
    }

    pub(super) fn servers(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let whole = matches!(self.typed(cx), Typed::Whole(_)) && self.side == Side::Join;
        let list = match &self.servers {
            Load::Waiting => any(waiting(tr(cx, "servers.reading"), None, cx)),
            Load::Failed(message) => any(failed(message, None, cx)),
            Load::Ready((servers, said)) => {
                let (servers, said) = (servers.clone(), said.clone());
                let rows: Vec<_> = servers
                    .iter()
                    .enumerate()
                    .map(|(place, server)| self.server(place, server, cx))
                    .collect();
                let none = rows.is_empty();
                let content = div()
                    .flex()
                    .flex_col()
                    .children(notices("server-notices", &said, cx))
                    .children(rows);
                if none && said.is_empty() {
                    any(empty(
                        Icon::Globe,
                        tr(cx, "servers.none"),
                        tr(cx, "servers.none.about"),
                        None,
                        cx,
                    ))
                } else {
                    any(scroll("servers", &self.server_scroll, content))
                }
            }
        };
        let has = self
            .servers
            .ready()
            .is_some_and(|(servers, _)| !servers.is_empty());
        card(cx)
            .p(u(14.0))
            .gap(u(10.0))
            .child(title(tr(cx, "servers.title"), cx))
            // the names stand under the title, the ground of a row reaches a little further
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(u(150.0))
                    .mx(u(-9.0))
                    .child(list),
            )
            .when(whole, |this| {
                this.child(
                    div()
                        .flex()
                        .gap(u(8.0))
                        .child(div().flex_1().min_w_0().child(field(
                            "server-name",
                            None,
                            &self.server_name,
                            window,
                            cx,
                        )))
                        .child(
                            button(
                                "add-server",
                                Kind::Plain,
                                Some(Icon::Plus),
                                tr(cx, "servers.add"),
                                cx,
                            )
                            .on_click(cx.listener(|together, _, window, cx| together.add_server(window, cx))),
                        ),
                )
            })
            .when(self.from_address, |this| {
                this.child(
                    div()
                        .flex()
                        .gap(u(8.0))
                        .child(div().flex_1().min_w_0().child(field(
                            "address",
                            None,
                            &self.address,
                            window,
                            cx,
                        )))
                        .child(
                            button("import-now", Kind::Plain, None, tr(cx, "servers.fetch"), cx)
                                .on_click(cx.listener(|together, _, _, cx| together.import_address(cx))),
                        ),
                )
            })
            .child(
                wrap(6.0)
                    .child(
                        button(
                            "import-file",
                            Kind::Quiet,
                            Some(Icon::Folder),
                            tr(cx, "servers.from_file"),
                            cx,
                        )
                        .on_click(cx.listener(|together, _, _, cx| together.import_file(cx))),
                    )
                    .child(
                        button(
                            "import-address",
                            Kind::Quiet,
                            Some(Icon::Globe),
                            tr(cx, "servers.from_address"),
                            cx,
                        )
                        .on_click(cx.listener(|together, _, _, cx| {
                            together.from_address = !together.from_address;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "export",
                            Kind::Quiet,
                            Some(Icon::Outside),
                            tr(cx, "servers.export"),
                            cx,
                        )
                        .disabled(!has)
                        .on_click(cx.listener(|together, _, _, cx| together.export(cx))),
                    ),
            )
    }
}
