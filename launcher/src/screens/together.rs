// SPDX-License-Identifier: MPL-2.0
//! Driving with others: on the board one's own drive and the codes which are kept, with a field for a new one over them, and beside it
//! what can be done with the chosen one.

mod foot;
mod guest;
mod own;
mod servers;

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, PathPromptOptions, ScrollHandle, ScrollStrategy,
    SharedString, Subscription, UniformListScrollHandle, Window, div,
};
use rsz_launcher_core::launcher::{Cancel, Event, Request, Response};
use rsz_launcher_core::play::{Role, Start};
use rsz_launcher_core::sessions::{Comparison, Server};
use rsz_launcher_core::text::{Language, Level, Message, Notice};

use crate::answer;
use crate::ask::{ask, job};
use crate::desk::{Desk, Game, News, Screen};
use crate::load::Load;
use crate::logic::together::{
    Hosting, Line, Scene, Typed, code, in_one_form, joining, kept, lines, scene, secret, typed,
};
use crate::stage::Sight;
use crate::stage::photograph::Place;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::input::{field, field_state, name};
use crate::ui::letters::Letters as _;
use crate::ui::rows::Rows;
use crate::ui::states::{notice, notices};
use crate::ui::{Kind, any, button, duty, faint, page, silent};

/// Where the picture of this page is, in a window of this size.
pub fn picture(size: (f32, f32)) -> Place {
    page::picture(size, true, foot::FOOT)
}

/// The fields one types into.
struct Fields {
    invitation: Entity<InputState>,
    /// That of somebody else's drive, and that of one's own.
    password: Entity<InputState>,
    own_password: Entity<InputState>,
    /// How the others see the player.
    player: Entity<InputState>,
    /// The name under which an invitation is kept.
    server: Entity<InputState>,
    /// Where a list is taken from.
    address: Entity<InputState>,
}

/// What was found at the door of a session.
type Seen = (Comparison, Message);

/// Driving with others.
pub struct Together {
    desk: Entity<Desk>,
    fields: Fields,
    /// The invitation which is chosen; without one it is the player's own drive.
    chosen: Option<String>,
    /// An invitation which was typed or sent and isn't kept, and whether it came from a link.
    guest: Option<(String, bool)>,
    seen: Rc<HashMap<String, Load<Seen>>>,
    /// The one which is asked at the moment, and whether its host is thinking about it.
    asking: Option<(String, Cancel, bool)>,
    hosting: Hosting,
    /// What the player wants to be at somebody else's.
    role: Role,
    servers: Load<(Rc<Vec<Server>>, Vec<Notice>)>,
    /// With little room the board gives way to what was chosen.
    looking: bool,
    /// The player's own drive was open to others when the desk was last looked at.
    was_open: bool,
    /// All trains of the scenery are listed, not only the first of them.
    all_trains: bool,
    language: Language,
    /// The list came, and the field for the name of the chosen one is to follow it.
    listed: bool,
    /// The name of the player as the field had it last from the profile.
    player: String,
    list: (FocusHandle, UniformListScrollHandle),
    scroll: ScrollHandle,
    _watching: Vec<Subscription>,
}

impl Together {
    /// Asks for the invitations which are kept.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state =
            |key, window: &mut Window, cx: &mut Context<Self>| field_state(tr(cx, key), "", window, cx);
        let fields = Fields {
            invitation: state("join.invitation", window, cx),
            password: state("join.password", window, cx),
            own_password: state("host.password", window, cx),
            player: state("together.name", window, cx),
            server: state("servers.name", window, cx),
            address: state("servers.address", window, cx),
        };
        for secret in [&fields.password, &fields.own_password] {
            secret.update(cx, |state, cx| state.set_masked(true, window, cx));
        }
        let watching = vec![
            cx.observe(&desk, |together, desk, cx| {
                // the code is what one waits for now, also where only one of the two is seen
                let open = together.open(desk.read(cx)).is_some();
                if open && !together.was_open {
                    together.chosen = None;
                    together.looking = true;
                }
                together.was_open = open;
                cx.notify();
            }),
            cx.subscribe(&desk, |together, _, news, cx| match news {
                News::BoardChanged | News::Went(Screen::Together) => together.set_the_stage(cx),
                _ => {}
            }),
            cx.subscribe_in(
                &fields.invitation,
                window,
                |together, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => together.was_typed(window, cx),
                    InputEvent::PressEnter { .. } if together.guest_typed(cx).is_some() => together.join(cx),
                    _ => {}
                },
            ),
            cx.subscribe(&fields.password, |together, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    together.join(cx);
                }
            }),
            cx.subscribe(&fields.player, |together, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    together.with_name(cx, |_, _| ());
                }
            }),
            cx.subscribe(
                &fields.server,
                |together, _, event: &InputEvent, cx| match event {
                    InputEvent::PressEnter { .. } => together.keep(cx),
                    InputEvent::Change => cx.notify(),
                    _ => {}
                },
            ),
            cx.subscribe(&fields.address, |together, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    together.import_address(cx);
                }
            }),
        ];
        let mut together = Self {
            desk,
            fields,
            chosen: None,
            guest: None,
            seen: Rc::default(),
            asking: None,
            hosting: Hosting::default(),
            role: Role::default(),
            servers: Load::Waiting,
            looking: false,
            was_open: false,
            all_trains: false,
            language: look(cx).language,
            listed: false,
            player: String::new(),
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            scroll: ScrollHandle::new(),
            _watching: watching,
        };
        together.name_fields(window, cx);
        together.send(Request::Servers {}, cx);
        together.set_the_stage(cx);
        together
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        for (state, label, words) in [
            (
                &self.fields.invitation,
                "join.invitation",
                tr(cx, "join.invitation"),
            ),
            (
                &self.fields.password,
                "join.password",
                tr(cx, "join.password.words"),
            ),
            (
                &self.fields.own_password,
                "host.password",
                tr(cx, "host.password.words"),
            ),
            // so the game calls whoever has no name
            (&self.fields.player, "together.name", tr(cx, "role.driver")),
            (&self.fields.server, "servers.name", tr(cx, "servers.name")),
            (&self.fields.address, "servers.address", "https://".into()),
        ] {
            let label = tr(cx, label);
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
    }

    /// Takes the name of the player into its field when it was changed elsewhere.
    fn follow_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.desk.read(cx).state.ready();
        let Some(known) = state.map(|state| state.player.name.clone()) else {
            return;
        };
        if known != self.player {
            self.player.clone_from(&known);
            self.fields
                .player
                .update(cx, |state, cx| state.set_value(known, window, cx));
        }
    }

    /// The name in the list of what is chosen, for the field in which it can be changed.
    fn follow_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.listed) {
            let servers = self.saved();
            let known = self
                .chosen
                .as_ref()
                .and_then(|of| servers.get(kept(&servers, of)?));
            if let Some(name) = known.map(|server| server.name.clone()) {
                self.fields
                    .server
                    .update(cx, |state, cx| state.set_value(name, window, cx));
            }
        }
    }

    /// Gives the player the name which was typed, if it is another one, and goes on.
    fn with_name(
        &mut self,
        cx: &mut Context<Self>,
        go_on: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        let typed = self.fields.player.read(cx).value().trim().to_owned();
        if typed == self.player {
            go_on(self, cx);
            return;
        }
        self.player.clone_from(&typed);
        let backend = self.desk.read(cx).backend();
        ask(
            &backend,
            Request::SetName { name: typed },
            cx,
            |together, result, cx| {
                let failure = answer!(result, Response::Profile(profile) => profile).err();
                together.desk.update(cx, |desk, cx| match &failure {
                    Some(message) => desk.tell_failure(message, cx),
                    None => desk.ask_state(cx),
                });
                if failure.is_none() {
                    go_on(together, cx);
                }
            },
        );
    }

    /// Shows an invitation somebody has opened. Nothing is done with it before the player says so.
    pub fn invited(&mut self, invitation: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.guest = Some((invitation.to_owned(), true));
        self.fields
            .invitation
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.choose(Some(invitation.to_owned()), window, cx);
        self.list.1.scroll_to_item(0, ScrollStrategy::Top);
    }

    /// The invitation in the field, when it is a whole one.
    fn guest_typed(&self, cx: &App) -> Option<String> {
        match typed(&self.fields.invitation.read(cx).value()) {
            Typed::Whole(invitation) => Some(invitation),
            _ => None,
        }
    }

    /// Something was typed over the board: a whole invitation is chosen at once.
    fn was_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(invitation) = self.guest_typed(cx) {
            self.guest = Some((invitation.clone(), false));
            self.choose(Some(invitation), window, cx);
        }
        cx.notify();
    }

    /// Puts what was copied into the field. Anything but an invitation stays where it is: it may be a secret.
    fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let copied = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        if let Typed::Whole(invitation) = typed(&copied) {
            let shown = code(&invitation).map_or_else(|| invitation.clone(), ToOwned::to_owned);
            self.fields
                .invitation
                .update(cx, |state, cx| state.set_value(shown, window, cx));
            self.was_typed(window, cx);
        } else {
            let words = tr(cx, "join.paste.nothing");
            self.desk
                .update(cx, |desk, cx| desk.tell(Level::Warning, words, cx));
        }
    }

    fn saved(&self) -> Rc<Vec<Server>> {
        self.servers
            .ready()
            .map(|(servers, _)| servers.clone())
            .unwrap_or_default()
    }

    /// The invitation which stands on the board without being kept.
    fn stranger(&self) -> Option<&str> {
        let (invitation, _) = self.guest.as_ref()?;
        kept(&self.saved(), invitation).is_none().then_some(invitation)
    }

    fn lines(&self) -> Vec<Line> {
        lines(self.stranger().is_some(), self.saved().len())
    }

    /// The invitation of a line, nothing for one's own drive.
    fn invitation_of(&self, line: Line) -> Option<String> {
        match line {
            Line::Own | Line::Kept => None,
            Line::Guest => self.guest.as_ref().map(|(invitation, _)| invitation.clone()),
            Line::Server(place) => self.saved().get(place).map(|server| server.invitation.clone()),
        }
    }

    fn choose(&mut self, invitation: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.looking = true;
        if self.chosen != invitation {
            let servers = self.saved();
            let known = invitation
                .as_ref()
                .and_then(|of| servers.get(kept(&servers, of)?));
            let called = known.map(|server| server.name.clone()).unwrap_or_default();
            self.fields
                .server
                .update(cx, |state, cx| state.set_value(called, window, cx));
            // a password belongs to one drive
            self.fields
                .password
                .update(cx, |state, cx| state.set_value("", window, cx));
            self.chosen = invitation;
            self.all_trains = false;
            self.scroll.set_offset(gpui_kit::Point::default());
        }
        self.set_the_stage(cx);
        cx.notify();
    }

    fn seen_of(&self, invitation: &str) -> Option<&Seen> {
        self.seen.get(invitation)?.ready()
    }

    /// The scenery of an invitation which was looked at, if it is here too.
    fn scene_of(&self, invitation: &str, cx: &App) -> Option<Scene> {
        let (comparison, _) = self.seen_of(invitation)?;
        let board = self.desk.read(cx).board.ready()?;
        scene(board, &comparison.scenery, look(cx).language)
    }

    /// Shows the train and the picture of one's own drive, or a picture for somebody else's.
    fn set_the_stage(&mut self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        if desk.screen != Screen::Together || desk.is_playing() {
            return;
        }
        let Some(board) = desk.board.ready().cloned() else {
            return;
        };
        let (stage, width) = (desk.stage.clone(), desk.width);
        // whoever comes here first has the next departure, as on the page for choosing
        let next = || board.next(crate::format::time_of_day(), 1).first().copied();
        let next = Some(desk.choice.scenery.is_none())
            .filter(|nothing| *nothing)
            .and_then(|_| next());
        if let Some(place) = next {
            self.desk.update(cx, |desk, cx| desk.take_duty(place, cx));
        }
        if let Some(invitation) = &self.chosen {
            let scene = self.scene_of(invitation, cx);
            let train = scene.and_then(|scene| board.entries.get(*scene.trains.first()?));
            let sight = train.map(crate::logic::board::Entry::sight);
            let any = Sight {
                seed: invitation,
                ..Sight::default()
            };
            stage.show_photo(sight.unwrap_or(any), width, cx);
            return;
        }
        self.desk.update(cx, |desk, cx| desk.show_choice(cx));
    }

    fn send(&mut self, request: Request, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            |together, result, cx| {
                match answer!(result, Response::Servers { servers, notices } => (servers, notices)) {
                    Ok((servers, notices)) => {
                        together.servers = Load::Ready((Rc::new(in_one_form(servers)), notices));
                        together.listed = true;
                    }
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

    fn stop_asking(&mut self, cx: &mut Context<Self>) {
        if let Some((invitation, cancel, _)) = self.asking.take() {
            cancel.cancel();
            Rc::make_mut(&mut self.seen).remove(&invitation);
        }
        cx.notify();
    }

    /// Goes to the door of the chosen session and compares.
    fn look_at(&mut self, cx: &mut Context<Self>) {
        let Some(invitation) = self.chosen.clone() else {
            return;
        };
        self.stop_asking(cx);
        Rc::make_mut(&mut self.seen).insert(invitation.clone(), Load::Waiting);
        let request = Request::LookAtSession {
            invitation: invitation.clone(),
            password: secret(&self.fields.password.read(cx).value()),
        };
        let (of_event, of_answer) = (invitation.clone(), invitation.clone());
        let cancel = job(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |together, event, cx| {
                if let (Event::HostAsked {}, Some((asked, _, thinks))) = (event, &mut together.asking)
                    && *asked == of_event
                {
                    *thinks = true;
                    cx.notify();
                }
            },
            move |together, result, cx| {
                // one which was stopped, or another one is asked by now
                if together
                    .asking
                    .as_ref()
                    .is_none_or(|(asked, ..)| *asked != of_answer)
                {
                    return;
                }
                together.asking = None;
                let seen =
                    answer!(result, Response::Session { comparison, message } => (comparison, message));
                Rc::make_mut(&mut together.seen).insert(of_answer, seen.into());
                together.set_the_stage(cx);
                cx.notify();
            },
        );
        self.asking = Some((invitation, cancel, false));
        cx.notify();
    }

    /// Goes into the chosen session.
    fn join(&mut self, cx: &mut Context<Self>) {
        let Some(invitation) = self.chosen.clone().filter(|_| self.is_clear(cx)) else {
            return;
        };
        self.stop_asking(cx);
        let session = joining(&invitation, &self.fields.password.read(cx).value(), self.role);
        self.with_name(cx, |together, cx| {
            together.desk.update(cx, |desk, cx| {
                let start = Start {
                    session,
                    safe_mode: desk.choice.safe_mode,
                    ..Start::default()
                };
                desk.play(start, String::new(), String::new(), cx);
            });
        });
    }

    /// Opens the player's own drive to others, and begins it.
    fn host(&mut self, cx: &mut Context<Self>) {
        if self.chosen.is_some() || !self.is_clear(cx) {
            return;
        }
        let session = self.hosting.session(&self.fields.own_password.read(cx).value());
        self.with_name(cx, |together, cx| {
            together.desk.update(cx, |desk, cx| {
                let titles = desk.choice.titles(look(cx).language);
                if let Some(start) = desk.choice.start(session) {
                    desk.play(start, titles.0, titles.1, cx);
                }
            });
        });
    }

    /// Whether the chosen one can begin.
    fn is_clear(&self, cx: &App) -> bool {
        let desk = self.desk.read(cx);
        desk.state.ready().is_some_and(|state| state.can_play)
            && !desk.is_playing()
            && (self.chosen.is_some() || desk.choice.scenery.is_some())
    }

    /// The code or the link others come in with, while the player's drive is open.
    fn open<'d>(&self, desk: &'d Desk) -> Option<&'d rsz_launcher_core::sessions::Announcement> {
        match &desk.game {
            Game::Running { invitation, .. } => invitation.as_ref(),
            _ => None,
        }
    }

    /// The field for an invitation, over the board.
    fn entry(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let language = look(cx).language;
        let typed = typed(&self.fields.invitation.read(cx).value());
        let wrong = match &typed {
            Typed::Wrong(message) => Some(message.text(language).to_owned()),
            _ => None,
        };
        let part = match typed {
            Typed::Part(count) => Some(trf(cx, "join.part", &[("count", &count.to_string())])),
            _ => None,
        };
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(u(8.0))
            .px(u(16.0))
            .pt(u(12.0))
            .pb(u(8.0))
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(
                        field("invitation", None, &self.fields.invitation, window, cx)
                            .flex_1()
                            .min_w_0()
                            .children(part.map(|part| {
                                div()
                                    .flex_none()
                                    .data()
                                    .text_color(ink(p.quiet))
                                    .child(silent(part))
                            })),
                    )
                    .child(
                        button("paste", Kind::Plain, None, tr(cx, "join.paste"), cx)
                            .on_click(cx.listener(|together, _, window, cx| together.paste(window, cx))),
                    ),
            )
            .children(wrong.map(|words| {
                div()
                    .id("wrong")
                    .role(gpui_kit::Role::Status)
                    .px(u(12.0))
                    .child(faint(words, cx))
            }))
    }

    fn board(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let lines = Rc::new(self.lines());
        let own = self.own_line(cx);
        let guest = self.stranger().map(|invitation| {
            let from_link = self.guest.as_ref().is_some_and(|(_, sent)| *sent);
            let below = match code(invitation) {
                Some(code) => code.to_owned().into(),
                None if from_link => tr(cx, "together.guest.link"),
                None => tr(cx, "together.guest.address"),
            };
            (tr(cx, "together.guest"), below)
        });
        let servers = self.saved();
        let below: Rc<HashMap<String, SharedString>> = Rc::new(
            self.seen
                .keys()
                .filter_map(|invitation| Some((invitation.clone(), self.what_is_played(invitation, cx)?)))
                .collect(),
        );
        let chosen = lines.iter().position(|line| match line {
            Line::Kept => false,
            line => self.invitation_of(*line) == self.chosen,
        });
        let (of_row, of_heading) = (lines.clone(), lines.clone());
        let row = move |place: usize, cx: &mut App| -> AnyElement {
            let p = palette(cx);
            match of_row.get(place) {
                Some(Line::Own) if own.0.is_none() => any(named(&own.1, &own.2, cx)),
                Some(Line::Own) => any(duty::line(own.0.clone(), &own.1, &own.2, false, p.ink, cx)),
                Some(Line::Guest) => match &guest {
                    Some((title, below)) => any(named(title, below, cx)),
                    None => any(div().h(u(52.0))),
                },
                Some(Line::Kept) => any(div()
                    .flex()
                    .items_end()
                    .h(u(52.0))
                    .px(u(12.0))
                    .pb(u(6.0))
                    .heading()
                    .child(silent(tr(cx, "servers.title")))),
                Some(Line::Server(place)) => match servers.get(*place) {
                    Some(server) => {
                        let what = below.get(&server.invitation).cloned();
                        let what =
                            what.or_else(|| code(&server.invitation).map(|code| code.to_owned().into()));
                        any(named(&server.name, &what.unwrap_or_default(), cx))
                    }
                    None => any(div().h(u(52.0))),
                },
                None => any(div().h(u(52.0))),
            }
        };
        let (of_pick, of_open, count) = (cx.entity(), cx.entity(), lines.len());
        let picked = lines.clone();
        let rows = Rows {
            id: "sessions",
            label: tr(cx, "together.board"),
            count,
            chosen,
            heading: Some(Rc::new(move |place| of_heading.get(place) == Some(&Line::Kept))),
        }
        .show(
            &self.list.0,
            &self.list.1,
            move |place, _, cx| row(place, cx),
            move |place, window, cx| {
                of_pick.update(cx, |together, cx| {
                    if let Some(line) = picked.get(place) {
                        together.choose(together.invitation_of(*line), window, cx);
                    }
                });
            },
            move |_, _, cx| {
                of_open.update(cx, |together, cx| {
                    if together.chosen.is_some() {
                        together.join(cx);
                    } else {
                        together.host(cx);
                    }
                });
            },
            cx,
        );
        // the few rows of a new player leave the room below them to the words which say what will be there
        let none = self
            .servers
            .ready()
            .is_some_and(|(servers, _)| servers.is_empty());
        let list = div()
            .relative()
            .flex()
            .min_h_0()
            .pl(u(8.0))
            .pr(u(4.0))
            .map(|this| {
                if none {
                    this.flex_none().h(u(52.0 * count as f32))
                } else {
                    this.flex_1()
                }
            })
            .child(rows)
            // what is scrolled away goes under the field softly
            .when(
                self.list.1.0.borrow().base_handle.offset().y < gpui_kit::px(-1.0),
                |this| {
                    this.child(div().absolute().top_0().left_0().right_0().h(u(16.0)).bg(
                        gpui_kit::linear_gradient(
                            180.0,
                            gpui_kit::linear_color_stop(ink(p.ground), 0.0),
                            gpui_kit::linear_color_stop(ink(p.ground).opacity(0.0), 1.0),
                        ),
                    ))
                },
            );
        let said = match &self.servers {
            Load::Ready((_, said)) => notices("server-notices", said, cx).map(any),
            Load::Failed(message) => {
                let words = message.text(look(cx).language).to_owned();
                Some(any(notice(Level::Fault, words, cx)))
            }
            Load::Waiting => None,
        };
        div()
            .flex()
            .flex_col()
            .h_full()
            .min_h_0()
            .child(self.entry(window, cx))
            .child(list)
            .children(said.map(|said| div().flex_none().p(u(20.0)).child(said)))
            .when(none, |this| {
                this.child(
                    div()
                        .flex_1()
                        .px(u(20.0))
                        .pt(u(16.0))
                        .child(faint(tr(cx, "servers.none"), cx).max_w(u(320.0))),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .px(u(10.0))
                    .py(u(8.0))
                    .child(self.exchange(cx)),
            )
    }

    /// What is told of the chosen one, beside the board.
    fn told(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let state = self.desk.read(cx).state.ready();
        if state.is_some_and(|state| state.game.is_none()) {
            return div().flex().flex_1().min_w_0().child(self.no_game(cx));
        }
        match self.chosen.clone() {
            Some(invitation) => self.guest(&invitation, window, cx),
            None => self.own(window, cx),
        }
    }
}

/// A line of the board without a time: a name, and what is known besides.
fn named(name: &str, below: &str, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_col()
        .justify_center()
        .h(u(52.0))
        .px(u(12.0))
        .child(div().control().truncate().child(silent(name.to_owned())))
        .when(!below.is_empty(), |this| {
            let below = div().data().truncate().child(silent(below.to_owned()));
            this.child(below.text_color(ink(p.soft)))
        })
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
        self.follow_name(window, cx);
        self.follow_list(window, cx);
        let state = self.desk.read(cx).state.ready();
        let no_game = state.is_some_and(|state| state.game.is_none());
        let (board, told) = page::seen(self.looking, window, cx);
        let board = board.then(|| self.board(window, cx));
        let told = told.then(|| self.told(window, cx));
        let playing = self.desk.read(cx).is_playing();
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(page::with_board(board, told, window, cx))
            // while something is under way the window has a bar of its own there
            .when(!playing && !no_game, |this| this.child(self.foot(window, cx)))
    }
}
