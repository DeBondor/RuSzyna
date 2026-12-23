// SPDX-License-Identifier: MPL-2.0
//! Driving with others: going to somebody by a code or a link, and letting others in.

use std::path::PathBuf;

use gpui_kit::base::Button;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, PathPromptOptions, ScrollHandle, Subscription, Window, div,
};
use rsz_launcher_core::launcher::{Cancel, Event, Request, Response};
use rsz_launcher_core::play::{Reach, Start};
use rsz_launcher_core::sessions::{Comparison, Server};
use rsz_launcher_core::text::{Language, Level, Message, Notice};

use crate::answer;
use crate::ask::{ask, job};
use crate::assets::{Icon, MONO};
use crate::desk::{Desk, Game, Screen};
use crate::load::Load;
use crate::logic::together::{Hosting, PLAYERS, ROLES, Typed, joining, secret, typed};
use crate::screens::home::large;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{segments, switch};
use crate::ui::input::{field, field_state, name};
use crate::ui::states::{bar, empty, failed, notice, notices, waiting};
use crate::ui::{
    Kind, any, button, card, faint, head, icon, icon_button, ring, room, scroll, silent, text, title, wrap,
};

/// Going somewhere or letting others come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Join,
    Host,
}

/// Driving with others.
pub struct Together {
    desk: Entity<Desk>,
    side: Side,
    invitation: Entity<InputState>,
    password: Entity<InputState>,
    own_password: Entity<InputState>,
    server_name: Entity<InputState>,
    address: Entity<InputState>,
    /// The invitation came from a link and not from the player's hand.
    sent: bool,
    seen: Option<Load<(Comparison, Message)>>,
    /// The host is being asked at the moment.
    host_asked: bool,
    looking: Option<Cancel>,
    hosting: Hosting,
    servers: Load<(Vec<Server>, Vec<Notice>)>,
    /// The field for the address of a list is shown.
    from_address: bool,
    language: Language,
    scroll: ScrollHandle,
    server_scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Together {
    /// Asks for the servers.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state =
            |key, window: &mut Window, cx: &mut Context<Self>| field_state(tr(cx, key), "", window, cx);
        let invitation = state("join.invitation", window, cx);
        let password = state("join.password", window, cx);
        let own_password = state("host.password", window, cx);
        let server_name = state("servers.name", window, cx);
        let address = state("servers.address", window, cx);
        for secret in [&password, &own_password] {
            secret.update(cx, |state, cx| state.set_masked(true, window, cx));
        }
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&invitation, |together, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    // what was seen belongs to another invitation
                    together.forget_seen();
                    together.sent = false;
                    cx.notify();
                }
            }),
        ];
        let mut together = Self {
            desk,
            side: Side::Join,
            invitation,
            password,
            own_password,
            server_name,
            address,
            sent: false,
            seen: None,
            host_asked: false,
            looking: None,
            hosting: Hosting::default(),
            servers: Load::Waiting,
            from_address: false,
            language: look(cx).language,
            scroll: ScrollHandle::new(),
            server_scroll: ScrollHandle::new(),
            _watching: watching,
        };
        together.name_fields(window, cx);
        together.send(Request::Servers {}, cx);
        together
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        for (state, label, words) in [
            (&self.invitation, "join.invitation", "join.invitation.words"),
            (&self.password, "join.password", "join.password.words"),
            (&self.own_password, "host.password", "join.password.words"),
            (&self.server_name, "servers.name", "servers.name.words"),
        ] {
            let (label, words) = (tr(cx, label), tr(cx, words));
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
        let label = tr(cx, "servers.address");
        self.address.update(cx, |state, cx| {
            name(state, label);
            state.set_placeholder("https://", window, cx);
        });
    }

    /// Shows an invitation somebody has opened. Nothing is done with it before the player says so.
    pub fn invited(&mut self, invitation: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.side = Side::Join;
        self.invitation
            .update(cx, |state, cx| state.set_value(invitation.to_owned(), window, cx));
        self.forget_seen();
        self.sent = true;
        cx.notify();
    }

    fn forget_seen(&mut self) {
        if let Some(looking) = self.looking.take() {
            looking.cancel();
        }
        self.host_asked = false;
        self.seen = None;
    }

    fn typed(&self, cx: &Context<Self>) -> Typed {
        typed(&self.invitation.read(cx).value())
    }

    fn send(&mut self, request: Request, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |together, result, cx| {
                match answer!(result, Response::Servers { servers, notices } => (servers, notices)) {
                    Ok(servers) => together.servers = Load::Ready(servers),
                    Err(message) if together.servers.ready().is_some() => {
                        together
                            .desk
                            .update(cx, |desk, cx| desk.tell_failure(&message, cx));
                    }
                    Err(message) => together.servers = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    /// Goes to the door of the session and compares.
    fn look_at(&mut self, cx: &mut Context<Self>) {
        let Typed::Whole(invitation) = self.typed(cx) else {
            return;
        };
        self.forget_seen();
        self.seen = Some(Load::Waiting);
        let request = Request::LookAtSession {
            invitation,
            password: secret(&self.password.read(cx).value()),
        };
        let asked_for = self.invitation.read(cx).value();
        let cancel = job(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |together, event, cx| {
                if matches!(event, Event::HostAsked {}) && together.looking.is_some() {
                    together.host_asked = true;
                    cx.notify();
                }
            },
            move |together, result, cx| {
                if together.looking.is_none() || together.invitation.read(cx).value() != asked_for {
                    return;
                }
                together.looking = None;
                together.host_asked = false;
                let seen =
                    answer!(result, Response::Session { comparison, message } => (comparison, message));
                together.seen = Some(seen.into());
                cx.notify();
            },
        );
        self.looking = Some(cancel);
        cx.notify();
    }

    fn join(&mut self, cx: &mut Context<Self>) {
        let Typed::Whole(invitation) = self.typed(cx) else {
            return;
        };
        let session = joining(&invitation, &self.password.read(cx).value());
        self.desk.update(cx, |desk, cx| {
            let start = Start {
                session,
                safe_mode: desk.choice.safe_mode,
                ..Start::default()
            };
            desk.play(start, String::new(), String::new(), cx);
        });
    }

    fn host(&mut self, cx: &mut Context<Self>) {
        let session = self.hosting.session(&self.own_password.read(cx).value());
        self.desk.update(cx, |desk, cx| {
            let titles = desk.choice.titles(look(cx).language);
            if let Some(start) = desk.choice.start(session) {
                desk.play(start, titles.0, titles.1, cx);
            }
        });
    }

    fn add_server(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    fn import_file(&mut self, cx: &mut Context<Self>) {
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

    fn import_address(&mut self, cx: &mut Context<Self>) {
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

    fn joining(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let typed = self.typed(cx);
        let whole = matches!(typed, Typed::Whole(_));
        let busy = self.desk.read(cx).is_playing();
        let under: Option<AnyElement> = match &typed {
            Typed::Nothing => Some(any(faint(tr(cx, "join.hint"), cx))),
            Typed::Part(count) => Some(any(faint(trn(cx, "join.part", *count), cx))),
            Typed::Wrong(message) => Some(any(notice(Level::Warning, message.text(language).to_owned(), cx))),
            Typed::Whole(_) if self.sent => Some(any(notice(Level::Note, tr(cx, "join.sent"), cx))),
            Typed::Whole(_) => None,
        };
        let seen = match &self.seen {
            None => None,
            Some(Load::Waiting) => {
                let words = if self.host_asked {
                    tr(cx, "join.host_asked")
                } else {
                    tr(cx, "join.looking")
                };
                Some(any(bar(words, None, cx)))
            }
            Some(Load::Failed(message)) => {
                Some(any(notice(Level::Fault, message.text(language).to_owned(), cx)))
            }
            Some(Load::Ready((comparison, message))) => {
                Some(any(self.compared(&comparison.clone(), &message.clone(), cx)))
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(u(14.0))
            .max_w(u(640.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(5.0))
                    .child(faint(tr(cx, "join.invitation"), cx))
                    .child(
                        field("invitation", Some(Icon::Key), &self.invitation, window, cx)
                            .h(u(46.0))
                            .text_size(u(20.0))
                            .line_height(u(26.0))
                            .font_family(MONO),
                    )
                    .children(under),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(5.0))
                    .max_w(u(300.0))
                    .child(faint(tr(cx, "join.password"), cx))
                    .child(field("password", Some(Icon::Lock), &self.password, window, cx)),
            )
            .children(seen)
            .child(
                wrap(10.0)
                    .child(
                        large("join", tr(cx, "join.go"), cx)
                            .disabled(!whole || busy)
                            .on_click(cx.listener(|together, _, _, cx| together.join(cx))),
                    )
                    .child(
                        button(
                            "look-at",
                            Kind::Plain,
                            Some(Icon::Search),
                            tr(cx, "join.look"),
                            cx,
                        )
                        .disabled(!whole || self.looking.is_some())
                        .on_click(cx.listener(|together, _, _, cx| together.look_at(cx))),
                    ),
            )
            .child(faint(tr(cx, "join.look.about"), cx))
    }

    /// What the session needs and isn't here.
    fn compared(&self, comparison: &Comparison, message: &Message, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let more = (comparison.count as usize).saturating_sub(comparison.differences.len());
        let rows: Vec<_> = comparison
            .differences
            .iter()
            .enumerate()
            .map(|(place, line)| {
                div()
                    .id(("difference", place))
                    .text_size(u(14.0))
                    .line_height(u(19.0))
                    .child(text(line.text(language).to_owned()))
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .p(u(12.0))
            .rounded(u(3.0))
            .border_1()
            .border_color(ink(p.edge))
            .child(if comparison.same {
                div()
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .child(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
                    .child(text(message.text(language).to_owned()))
            } else {
                notice(Level::Warning, message.text(language).to_owned(), cx)
            })
            .child(faint(
                trf(
                    cx,
                    "join.session",
                    &[("scenery", &comparison.scenery), ("version", &comparison.build)],
                ),
                cx,
            ))
            .children(rows)
            .when(more > 0, |this| {
                this.child(faint(trn(cx, "count.more", more), cx))
            })
            .when(!comparison.missing.is_empty(), |this| {
                this.child(faint(
                    trf(cx, "join.missing", &[("names", &comparison.missing.join(", "))]),
                    cx,
                ))
                .child(
                    div().flex().child(
                        button(
                            "to-addons",
                            Kind::Plain,
                            Some(Icon::Addons),
                            tr(cx, "join.to_addons"),
                            cx,
                        )
                        .on_click(cx.listener(|together, _, _, cx| {
                            together.desk.update(cx, |desk, cx| desk.go(Screen::Addons, cx));
                        })),
                    ),
                )
            })
    }

    fn hosting(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let desk = self.desk.read(cx);
        let (scenery, train) = desk.choice.titles(look(cx).language);
        let chosen = desk.choice.scenery.is_some();
        let can = desk.state.ready().is_some_and(|state| state.can_play) && !desk.is_playing();
        let reaches = [
            (Reach::Internet, tr(cx, "host.internet")),
            (Reach::Local, tr(cx, "host.local")),
            (Reach::Localhost, tr(cx, "host.localhost")),
        ];
        let about = match self.hosting.reach {
            Reach::Internet => "host.internet.about",
            Reach::Local => "host.local.about",
            Reach::Localhost => "host.localhost.about",
        };
        let (of_players, of_reach, of_ask) = (cx.entity(), cx.entity(), cx.entity());
        let change = button(
            "change-drive",
            Kind::Plain,
            Some(Icon::Drive),
            tr(cx, if chosen { "host.change" } else { "host.choose" }),
            cx,
        )
        .on_click(cx.listener(|together, _, _, cx| {
            together.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx));
        }));
        let invitation = self.invitation_card(cx);
        let label = |key| faint(tr(cx, key), cx);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(14.0))
            .max_w(u(640.0))
            .children(invitation)
            .child(
                div()
                    .flex()
                    .w_full()
                    .items_center()
                    .gap(u(14.0))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .child(label("host.drive"))
                            .child(
                                div()
                                    .text_size(u(18.0))
                                    .line_height(u(24.0))
                                    .font_weight(FontWeight::BOLD)
                                    .child(text(if chosen {
                                        scenery.into()
                                    } else {
                                        tr(cx, "ticket.empty")
                                    })),
                            )
                            .when(!train.is_empty(), |this| {
                                this.child(div().text_size(u(14.5)).line_height(u(20.0)).child(text(train)))
                            }),
                    )
                    .child(change),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(5.0))
                    .child(label("host.players"))
                    .child(segments(
                        "players",
                        tr(cx, "host.players"),
                        PLAYERS.map(|count| (count, count.to_string().into())),
                        Some(self.hosting.players),
                        move |players, _, cx| {
                            of_players.update(cx, |together, cx| {
                                together.hosting.players = players;
                                cx.notify();
                            });
                        },
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(u(5.0))
                    .child(label("host.reach"))
                    .child(segments(
                        "reach",
                        tr(cx, "host.reach"),
                        reaches,
                        Some(self.hosting.reach),
                        move |reach, _, cx| {
                            of_reach.update(cx, |together, cx| {
                                together.hosting.reach = reach;
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .child(faint(tr(cx, about), cx)),
            )
            .child(switch(
                "ask-first",
                tr(cx, "host.ask"),
                self.hosting.ask,
                move |on, _, cx| {
                    of_ask.update(cx, |together, cx| {
                        together.hosting.ask = on;
                        cx.notify();
                    });
                },
                cx,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(5.0))
                    .w(u(300.0))
                    .child(label("host.password"))
                    .child(field(
                        "own-password",
                        Some(Icon::Lock),
                        &self.own_password,
                        window,
                        cx,
                    )),
            )
            .child(
                large("host", tr(cx, "host.go"), cx)
                    .disabled(!chosen || !can)
                    .on_click(cx.listener(|together, _, _, cx| together.host(cx))),
            )
            .child(faint(tr(cx, "host.go.about"), cx))
    }

    /// The code of the session which runs, large enough to read it aloud.
    fn invitation_card(&self, cx: &mut Context<Self>) -> Option<Div> {
        let Game::Running {
            invitation: Some(announced),
            ..
        } = &self.desk.read(cx).game
        else {
            return None;
        };
        let p = palette(cx);
        let link = announced.link.clone();
        Some(
            div()
                .flex()
                .flex_wrap()
                .w_full()
                .items_center()
                .gap(u(16.0))
                .p(u(14.0))
                .rounded(u(4.0))
                .bg(ink(p.sign))
                .text_color(ink(p.on_sign))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(u(240.0))
                        .child(
                            div()
                                .text_size(u(14.0))
                                .line_height(u(19.0))
                                .child(text(tr(cx, "host.code"))),
                        )
                        .child(
                            div()
                                .font_family(MONO)
                                .text_size(u(26.0))
                                .line_height(u(34.0))
                                .child(text(
                                    announced
                                        .code
                                        .clone()
                                        .unwrap_or_else(|| tr(cx, "host.no_code").into()),
                                )),
                        ),
                )
                .child(
                    button(
                        "copy-link",
                        Kind::Plain,
                        Some(Icon::Copy),
                        tr(cx, "game.copy"),
                        cx,
                    )
                    .on_click(cx.listener(move |together, _, _, cx| {
                        together.desk.update(cx, |desk, cx| desk.copy(&link, cx))
                    })),
                ),
        )
    }

    fn server(&self, place: usize, server: &Server, cx: &mut Context<Self>) -> Div {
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
                    .px(u(8.0))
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

    fn servers(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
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
            .child(div().flex().flex_col().flex_1().min_h(u(150.0)).child(list))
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

    fn roles(&self, cx: &mut Context<Self>) -> Div {
        let rows = ROLES.iter().enumerate().map(|(place, (name, about))| {
            div()
                .id(("role", place))
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(u(14.5))
                        .line_height(u(20.0))
                        .font_weight(FontWeight::BOLD)
                        .child(text(tr(cx, name))),
                )
                .child(faint(tr(cx, about), cx))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "role.title"), cx))
            .child(faint(tr(cx, "role.about"), cx))
            .children(rows)
    }
}

/// Where the system's window for a new file begins: with the documents of the player.
pub fn home() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    let documents = home.join("Documents");
    if documents.is_dir() { documents } else { home }
}

/// Tells where a file was written, or why it wasn't.
pub fn tell_written<V>(desk: &Entity<Desk>, result: Result<PathBuf, Message>, cx: &mut Context<V>) {
    desk.update(cx, |desk, cx| match result {
        Ok(file) => {
            let words = trf(cx, "written", &[("file", &file.display().to_string())]);
            desk.tell(Level::Note, words, cx);
        }
        Err(message) => desk.tell_failure(&message, cx),
    });
}

impl Render for Together {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let wide = room(window, cx) >= 1000.0;
        let desk = self.desk.read(cx);
        let own = desk
            .state
            .ready()
            .map(|state| state.player.name.clone())
            .unwrap_or_default();
        let this = cx.entity();
        let sides = segments(
            "side",
            tr(cx, "nav.together"),
            [
                (Side::Join, tr(cx, "together.join")),
                (Side::Host, tr(cx, "together.host")),
            ],
            Some(self.side),
            move |side, _, cx| {
                this.update(cx, |together, cx| {
                    together.side = side;
                    together.scroll.set_offset(gpui_kit::Point::default());
                    cx.notify();
                });
            },
            cx,
        );
        let who = if own.is_empty() {
            tr(cx, "together.no_name")
        } else {
            trf(cx, "together.name", &[("name", &own)])
        };
        let to_name = button("to-name", Kind::Quiet, Some(Icon::Player), who, cx).on_click(
            cx.listener(|together, _, _, cx| together.desk.update(cx, |desk, cx| desk.go(Screen::Log, cx))),
        );
        let form = match self.side {
            Side::Join => self.joining(window, cx),
            Side::Host => self.hosting(window, cx),
        };
        let roles = self.roles(cx);
        let servers = self.servers(window, cx);
        let (beside, below) = if wide {
            (Some(servers), None)
        } else {
            (None, Some(servers))
        };
        let main = div()
            .flex()
            .flex_col()
            .gap(u(24.0))
            .p(u(12.0))
            .child(form)
            .children(below)
            .child(roles);
        div()
            .flex()
            .flex_col()
            .size_full()
            .gap(u(14.0))
            .p(u(18.0))
            .child(head(tr(cx, "nav.together"), tr(cx, "together.about"), cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .gap(u(14.0))
                    .child(
                        card(cx)
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(
                                div()
                                    .flex()
                                    .flex_none()
                                    .flex_wrap()
                                    .items_center()
                                    .justify_between()
                                    .gap(u(10.0))
                                    .p(u(10.0))
                                    .border_b_1()
                                    .border_color(ink(palette(cx).rule))
                                    .child(sides)
                                    .child(to_name),
                            )
                            .child(scroll("together", &self.scroll, main)),
                    )
                    .children(beside.map(|servers| servers.flex_none().w(u(350.0)).h_full())),
            )
    }
}
