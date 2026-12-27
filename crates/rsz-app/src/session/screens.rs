// SPDX-License-Identifier: MPL-2.0
//! The windows of a session and of saved drives, and what of the session lies over the picture.

use std::path::PathBuf;

use rsz_core::PlayerId;
use rsz_core::glam::Vec2;
use rsz_launcher_core::saves::{SaveKind, SavedDrive};
use rsz_launcher_core::text::Message;
use rsz_net::message::{ChatScope, Presence};
use rsz_net::roles::{Permission, Role};
use rsz_net::talk::TalkState;

use super::lead::{role_name, way_name};
use super::{ChatLine, LineState, PlayerLine, SessionAct, SessionScene};
use crate::screens::aid::number;
use crate::screens::page::{Entry, group, inset, page, question, scrolled, ways, ways_height, words_width};
use crate::screens::{Ask, Menu};
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, Role as Letters, Ui, palette};

/// A line of the chat stays over the picture so long \[s\].
const LINE_STAYS: f64 = 9.0;
/// So many are shown there, and so many in the window for writing.
const LINES: usize = 5;
const LINES_OPEN: usize = 14;
/// The longest line somebody may write.
const LONGEST: usize = 200;
/// To whom one can write.
const SCOPES: [ChatScope; 4] = [
    ChatScope::Everybody,
    ChatScope::Near,
    ChatScope::Crew,
    ChatScope::Radio,
];
/// What a host may make of a player, and a player ask to be.
const ROLES: [Role; 6] = [
    Role::Passenger,
    Role::Driver,
    Role::Shunter,
    Role::Conductor,
    Role::Dispatcher,
    Role::Moderator,
];

/// What the windows remember.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The player whose row is open.
    chosen: Option<PlayerId>,
    password: String,
    line: String,
    scope: usize,
    /// The last line of the chat which was seen, and when the ones after it came \[s of the interface\].
    seen: Vec<(u64, f64)>,
    /// The name for a drive to be saved.
    name: String,
    /// The drive somebody wants to delete, asked once more.
    deletes: Option<String>,
    /// The drives, as they were listed last.
    pub drives: Vec<SavedDrive>,
    /// Friends who ask in Discord to come: their numbers there and their names.
    pub friends: Vec<(String, String)>,
}

fn role_key(role: Role) -> Message {
    role_name(role)
}

/// A small heading over a part of a window.
fn heading(ui: &mut Ui, room: &mut Rect, key: &str) {
    let words = ui.tr(key);
    inset(ui, room, |ui, room| group(ui, room, &words));
}

/// The window of the session: the ways in, who is there, and what one may do with them.
pub fn session(ui: &mut Ui, state: &mut State, scene: &SessionScene) -> Option<Ask> {
    let title = ui.tr("session.title");
    let id = Id::of("session");
    let high = scrolled(ui, id) + ui.px(ROW + 14.0);
    let (mut room, back) = page(ui, 480.0, high, &title);
    let mut asked = back.then_some(Ask::Back);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(14.0));
    let words = ui.tr(if scene.leads {
        "session.end"
    } else {
        "session.leave"
    });
    let leave = [(Id::of("session.leave"), words.as_str(), Look::Plain)];
    if ui.buttons(&mut foot, &leave).is_some() {
        asked = Some(Ask::Open(Menu::Quit));
    }
    // the rows are wider than their words, which begin where those over them do
    room.min.x -= ui.px(12.0);
    ui.scroll(id, room, |ui, room| {
        if let Some(answer) = friends(ui, room, &state.friends) {
            asked = Some(answer);
        }
        if let Some(act) = requests(ui, room, scene)
            .or(own(ui, room, scene))
            .or(door(ui, room, state, scene))
            .or(players(ui, room, state, scene))
            .or(bans(ui, room, scene))
        {
            asked = Some(Ask::Session(act));
        }
    });
    asked
}

/// A question with two answers in the list of the session. True for the first of them.
fn waits(ui: &mut Ui, room: &mut Rect, words: &Message, id: &str, keys: [&str; 2]) -> Option<bool> {
    let (yes, no) = (ui.tr(keys[0]), ui.tr(keys[1]));
    let words = ui.say(words).to_owned();
    let entry = Entry {
        name: &words,
        note: "",
        code: palette::SOFT,
        quiet: false,
        shy: None,
        all: &[
            (Id::of((id, "yes")), &yes, Look::Main),
            (Id::of((id, "no")), &no, Look::Plain),
        ],
    };
    inset(ui, room, |ui, room| entry.show(ui, room)).map(|pressed| pressed == 0)
}

/// Friends who ask in Discord to come. Their game comes by itself once they are let in.
fn friends(ui: &mut Ui, room: &mut Rect, friends: &[(String, String)]) -> Option<Ask> {
    let mut asked = None;
    for (id, name) in friends {
        let words = say_with("discord.asks_in", &[("name", name)]);
        let keys = ["session.let_in", "session.keep_out"];
        if let Some(admits) = waits(ui, room, &words, &format!("friend {id}"), keys) {
            asked = Some(Ask::Friend {
                id: id.clone(),
                admits,
            });
        }
    }
    asked
}

/// What waits for an answer.
fn requests(ui: &mut Ui, room: &mut Rect, scene: &SessionScene) -> Option<SessionAct> {
    let mut asked = None;
    let question = |ui: &mut Ui, room: &mut Rect, words: Message, id: &str, keys: [&str; 2]| {
        waits(ui, room, &words, id, keys)
    };
    for (number, name) in &scene.requests {
        let words = say_with("session.asks_in", &[("name", name)]);
        let id = format!("request {number}");
        let keys = ["session.let_in", "session.keep_out"];
        if let Some(admit) = question(ui, room, words, &id, keys) {
            asked = Some(SessionAct::Answer {
                request: *number,
                admit,
            });
        }
    }
    let keys = ["session.yes", "session.no"];
    for (player, role) in &scene.role_wishes {
        let name = scene.name(*player);
        let role_words = role_key(*role);
        let role_words = ui.say(&role_words).to_owned();
        let words = say_with("session.wants_role", &[("name", name), ("role", &role_words)]);
        if let Some(granted) = question(ui, room, words, &format!("role {}", player.0), keys) {
            let known = scene.player(*player).map_or(Role::Driver, |player| player.role);
            // as they were, which takes the wish away
            asked = Some(SessionAct::Role(*player, if granted { *role } else { known }));
        }
    }
    if let Some((vehicle, name, by)) = &scene.offered {
        let words = say_with(
            "session.offers",
            &[("name", scene.name(*by)), ("train", &name.to_uppercase())],
        );
        if question(ui, room, words, "offer", keys) == Some(true) {
            asked = Some(SessionAct::TakeOffered(*vehicle));
        }
    }
    if let Some(by) = scene.coupling_asked {
        let words = say_with("session.wants_to_couple", &[("name", scene.name(by))]);
        if let Some(granted) = question(ui, room, words, "coupling", keys) {
            asked = Some(SessionAct::AllowCoupling(granted.then_some(by)));
        }
    }
    asked
}

/// What the player does with their own train, their radio and the time.
fn own(ui: &mut Ui, room: &mut Rect, scene: &SessionScene) -> Option<SessionAct> {
    let mut asked = None;
    heading(ui, room, "session.you");
    if let Some(train) = scene.own_train() {
        let row = room.cut_top(ui.px(ROW));
        let name = say_with("session.open_cab", &[("train", &train.name.to_uppercase())]);
        let name = ui.say(&name).to_owned();
        let mut open = train.open;
        if ui.switch(Id::of("session.open_cab"), row, &name, &mut open) {
            asked = Some(SessionAct::OpenTrain(open));
        }
    }
    if scene.may(Permission::Time) {
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr("session.pause");
        let mut paused = scene.paused;
        if ui.switch(Id::of("session.pause"), row, &name, &mut paused) {
            asked = Some(SessionAct::Pause(paused));
        }
    } else if scene.paused {
        let words = ui.tr("session.paused");
        inset(ui, room, |ui, room| {
            ui.words(room, Letters::CONTROL, palette::CAUTION, &words);
        });
    }
    // on foot there is a radio in the pocket
    if scene.radio.kind == rsz_net::radio::RadioKind::Handheld || !scene.radio.on {
        let mut set = scene.radio;
        set.kind = rsz_net::radio::RadioKind::Handheld;
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr("session.handheld");
        let mut on = set.on;
        if ui.switch(Id::of("session.handheld"), row, &name, &mut on) {
            set.on = on;
            asked = Some(SessionAct::Radio(set));
        }
        if set.on {
            let row = room.cut_top(ui.px(ROW));
            let name = ui.tr("session.channel");
            let all: Vec<String> = rsz_net::radio::CHANNELS
                .map(|channel| channel.to_string())
                .collect();
            let all: Vec<&str> = all.iter().map(String::as_str).collect();
            let mut chosen = usize::from(set.channel.saturating_sub(*rsz_net::radio::CHANNELS.start()));
            if ui.choice(Id::of("session.channel"), row, &name, &mut chosen, &all) {
                set.channel = rsz_net::radio::CHANNELS.start() + chosen as u8;
                asked = Some(SessionAct::Radio(set));
            }
        }
    }
    if !scene.leads {
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr("session.your_role");
        let words: Vec<String> = ROLES[..5]
            .iter()
            .map(|role| ui.say(&role_key(*role)).to_owned())
            .collect();
        let words: Vec<&str> = words.iter().map(String::as_str).collect();
        let role = scene.player(scene.me).map(|player| player.role);
        let mut chosen = ROLES[..5]
            .iter()
            .position(|known| Some(*known) == role)
            .unwrap_or(1);
        if ui.choice(Id::of("session.your_role"), row, &name, &mut chosen, &words) {
            asked = Some(SessionAct::AskRole(ROLES[chosen.min(4)]));
        }
    }
    let way = way_name(scene.voice_way);
    let way = ui.say(&way).to_owned();
    inset(ui, room, |ui, room| {
        room.cut_top(ui.px(4.0));
        ui.words(room, Letters::NOTE, palette::SOFT, &way);
    });
    asked
}

/// The ways into a session which is led here.
fn door(ui: &mut Ui, room: &mut Rect, state: &mut State, scene: &SessionScene) -> Option<SessionAct> {
    let door = scene.door.as_ref()?;
    let mut asked = None;
    heading(ui, room, "session.door");
    inset(ui, room, |ui, room| {
        match &door.code {
            Some(code) => {
                let name = ui.tr("session.code");
                let mut row = room.cut_top(ui.px(ROW));
                ui.copy_button(Id::of("session.code"), &mut row, code);
                let place = row.cut_left(ui.width(Letters::CONTROL, &name) + ui.px(16.0));
                ui.write(place, Letters::CONTROL, palette::SOFT, Align::Left, &name);
                ui.write(row, Letters::HEADING, palette::INK, Align::Left, code);
            }
            None if door.code_failed => {
                let words = ui.tr("session.code_failed");
                ui.words(room, Letters::TEXT, palette::CAUTION, &words);
            }
            None => {}
        }
        room.cut_top(ui.px(4.0));
        let mut row = room.cut_top(ui.px(ROW));
        ui.copy_button(Id::of("session.link"), &mut row, &door.link);
        let name = ui.tr("session.link");
        let place = row.cut_left(ui.width(Letters::CONTROL, &name) + ui.px(16.0));
        ui.write(place, Letters::CONTROL, palette::SOFT, Align::Left, &name);
        let link = ui.canvas.fonts.fit(
            &door.link,
            ui.px(Letters::NOTE.size),
            Letters::NOTE.face,
            row.width(),
        );
        ui.write(row, Letters::NOTE, palette::SOFT, Align::Left, &link);
        room.cut_top(ui.px(8.0));
    });
    let switches = [
        ("session.ask_first", door.asks),
        ("session.findable", door.findable),
        ("session.lost_to_program", scene.lost_to_program),
    ];
    for (key, now) in switches {
        let row = room.cut_top(ui.px(ROW));
        let name = ui.tr(key);
        let mut on = now;
        if ui.switch(Id::of(key), row, &name, &mut on) {
            asked = Some(match key {
                "session.ask_first" => SessionAct::AskFirst(on),
                "session.findable" => SessionAct::Findable(on),
                _ => SessionAct::LostToProgram(on),
            });
        }
    }
    room.cut_top(ui.px(8.0));
    let words = ui.tr(if state.password.trim().is_empty() && door.has_password {
        "session.password_off"
    } else {
        "session.set"
    });
    let mut row = room.cut_top(ui.px(ROW));
    row.cut_left(ui.px(12.0));
    let set = row.cut_right(ui.button_width(&words));
    row.cut_right(ui.px(8.0));
    let hint = ui.tr(if door.has_password {
        "session.password_set"
    } else {
        "session.password"
    });
    ui.text_field(Id::of("session.password"), row, &hint, &mut state.password, 60);
    if ui.button(Id::of("session.password.set"), set, &words, Look::Plain) {
        let password = std::mem::take(&mut state.password);
        asked = Some(SessionAct::Password(
            Some(password).filter(|password| !password.trim().is_empty()),
        ));
    }
    asked
}

/// How the line to a player is, and its lamp.
fn presence(player: &PlayerLine) -> (Message, Option<u32>) {
    match player.presence {
        Presence::Loading => (say("session.loads"), None),
        Presence::Faltering => (say("session.falters"), Some(palette::CAUTION)),
        Presence::Away => (say("session.away"), Some(palette::STOP)),
        Presence::Playing => (
            say_with("session.delay", &[("ms", &player.ping.to_string())]),
            Some(palette::CLEAR),
        ),
    }
}

fn players(ui: &mut Ui, room: &mut Rect, state: &mut State, scene: &SessionScene) -> Option<SessionAct> {
    let mut asked = None;
    heading(ui, room, "session.players");
    for player in &scene.players {
        let is_me = player.id == scene.me;
        let open = state.chosen == Some(player.id);
        let row = room.cut_top(ui.px(52.0));
        if !is_me {
            let touch = ui.touch(Id::of(("player", player.id.0)), row, false);
            let round = ui.px(6.0);
            if open {
                ui.canvas.rect(row, round, colour(palette::CHOSEN, 1.0));
            } else if touch.hot {
                ui.canvas.rect(row, round, colour(palette::HOVER, 1.0));
            }
            if touch.focused {
                ui.focus_ring(row.shrunk(ui.px(4.0)), round);
            }
            if touch.clicked {
                state.chosen = (!open).then_some(player.id);
            }
        }
        let mut words = row;
        words.cut_left(ui.px(12.0));
        words.cut_right(ui.px(12.0));
        let (line, lamp) = presence(player);
        let line = ui.say(&line).to_owned();
        let place = words.cut_right(ui.width(Letters::DATA, &line) + 1.0);
        ui.write(place, Letters::DATA, palette::SOFT, Align::Right, &line);
        words.cut_right(ui.px(24.0));
        if let Some(code) = lamp {
            let at = Vec2::new(place.min.x - ui.px(12.0), place.centre().y);
            ui.lamp(at, ui.px(4.5), code, 1.0);
        }
        let mut facts = vec![ui.say(&role_key(player.role)).to_owned()];
        if player.speaks {
            facts.push(ui.tr("session.speaks"));
        }
        if player.muted {
            facts.push(ui.tr("session.muted"));
        }
        let train = scene.trains.iter().find(|train| train.crew.contains(&player.id));
        facts.extend(train.map(|train| train.name.to_uppercase()));
        words.cut_top(ui.px(6.0));
        ui.row(&mut words, Letters::CONTROL.strong(), palette::INK, &player.name);
        ui.row(&mut words, Letters::NOTE, palette::SOFT, &facts.join(", "));
        if open && !is_me {
            asked = asked.or(with_player(ui, room, scene, player));
        }
    }
    asked
}

/// What can be done with a player.
fn with_player(
    ui: &mut Ui,
    room: &mut Rect,
    scene: &SessionScene,
    player: &PlayerLine,
) -> Option<SessionAct> {
    let mut asked = None;
    let mut acts: Vec<(&str, SessionAct)> = Vec::new();
    if scene.own_train().is_some() {
        acts.push(("session.give_train", SessionAct::OfferTrain(Some(player.id))));
        acts.push(("session.let_couple", SessionAct::AllowCoupling(Some(player.id))));
    }
    let is_host = player.id == rsz_net::HOST;
    let drives = scene.trains.iter().any(|train| train.crew.contains(&player.id));
    if scene.may(Permission::Mute) && !is_host {
        let key = if player.muted {
            "session.unmute"
        } else {
            "session.mute"
        };
        acts.push((key, SessionAct::Mute(player.id, !player.muted)));
    }
    if scene.may(Permission::Kick) && !is_host {
        if drives {
            acts.push(("session.unseat", SessionAct::Unseat(player.id)));
        }
        acts.push(("session.kick", SessionAct::Kick(player.id, String::new())));
    }
    if scene.may(Permission::Ban) && !is_host {
        acts.push(("session.ban", SessionAct::Ban(player.id, String::new())));
    }
    if !acts.is_empty() {
        let names: Vec<String> = acts.iter().map(|(key, _)| ui.tr(key)).collect();
        let buttons: Vec<(Id, &str, Look)> = acts
            .iter()
            .zip(&names)
            .map(|((key, _), name)| (Id::of(("with", key)), name.as_str(), Look::Plain))
            .collect();
        room.cut_top(ui.px(8.0));
        let pressed = inset(ui, room, |ui, room| ui.buttons(room, &buttons));
        asked = pressed
            .and_then(|number| acts.get(number))
            .map(|(_, act)| act.clone());
        room.cut_top(ui.px(8.0));
    }
    if scene.may(Permission::Roles) && !is_host {
        let row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(8.0));
        let name = ui.tr("session.role");
        let words = ROLES.map(|role| ui.say(&role_key(role)).to_owned());
        let mut chosen = ROLES.iter().position(|role| *role == player.role).unwrap_or(1);
        if ui.choice(
            Id::of(("session.role", player.id.0)),
            row,
            &name,
            &mut chosen,
            &words.each_ref().map(String::as_str),
        ) {
            asked = ROLES.get(chosen).map(|role| SessionAct::Role(player.id, *role));
        }
    }
    asked
}

fn bans(ui: &mut Ui, room: &mut Rect, scene: &SessionScene) -> Option<SessionAct> {
    if scene.bans.is_empty() {
        return None;
    }
    let mut asked = None;
    heading(ui, room, "session.bans");
    for (identity, name) in &scene.bans {
        let words = ui.tr("session.unban");
        let entry = Entry {
            name,
            note: "",
            code: palette::SOFT,
            quiet: false,
            shy: None,
            all: &[(Id::of(("unban", identity)), &words, Look::Plain)],
        };
        if inset(ui, room, |ui, room| entry.show(ui, room)).is_some() {
            asked = Some(SessionAct::Unban(*identity));
        }
    }
    asked
}

fn scope_key(scope: ChatScope) -> &'static str {
    match scope {
        ChatScope::Everybody => "session.chat.all",
        ChatScope::Near => "session.chat.near",
        ChatScope::Crew => "session.chat.crew",
        ChatScope::Radio => "session.chat.radio",
    }
}

/// How a line of the chat reads.
fn line_of(ui: &Ui, line: &ChatLine) -> (String, u32) {
    let words = ui.say(&line.text);
    match &line.from {
        None => (words.to_owned(), palette::SOFT),
        Some((_, name)) if line.scope == ChatScope::Everybody => (format!("{name}: {words}"), palette::INK),
        Some((_, name)) => (
            format!("{name} ({}): {words}", ui.tr(scope_key(line.scope))),
            palette::INK,
        ),
    }
}

/// Lines of the chat, the last one at the foot of the room.
fn lines(ui: &mut Ui, room: Rect, shown: &[(&ChatLine, f32)]) {
    let role = Letters::CONTROL;
    let mut foot = room.max.y;
    let mut rows: Vec<(f32, Vec<String>, u32, f32)> = Vec::new();
    for (line, opacity) in shown.iter().rev() {
        let (words, code) = line_of(ui, line);
        let own = ui
            .canvas
            .fonts
            .wrap(&words, ui.px(role.size), role.face, room.width());
        let top = foot - ui.px(role.line) * own.len() as f32;
        if top < room.min.y {
            break;
        }
        rows.push((top, own, code, *opacity));
        foot = top - ui.px(4.0);
    }
    ui.over_picture();
    for (top, own, code, opacity) in rows {
        for (number, row) in own.iter().enumerate() {
            let high = ui.px(role.line);
            let place = Rect::new(room.min.x, top + high * number as f32, room.width(), high);
            ui.write_in(place, role, colour(code, opacity), Align::Left, row);
        }
    }
    ui.on_ground();
}

/// In the lower left corner, across from what a driver goes by.
fn chat_room(ui: &Ui) -> Rect {
    let whole = ui.canvas.whole();
    let margin = ui.px(crate::screens::aid::MARGIN);
    let width = ui.px(380.0).min(whole.width() - margin * 2.0);
    let height = ui.px(380.0).min(whole.height() * 0.6);
    Rect::new(whole.min.x + margin, whole.max.y - margin - height, width, height)
}

/// The line for writing to the others, with what was said before.
pub fn chat(ui: &mut Ui, state: &mut State, scene: &SessionScene) -> Option<Ask> {
    let mut room = chat_room(ui);
    let ground = room.cut_bottom(ui.px(ROW * 2.0 + 6.0 + 24.0));
    room.cut_bottom(ui.px(14.0));
    ui.floating(ground);
    let mut inner = ground.shrunk(ui.px(12.0));
    let to = inner.cut_top(ui.px(ROW));
    inner.cut_top(ui.px(6.0));
    let mut row = inner;
    let last: Vec<(&ChatLine, f32)> = scene
        .chat
        .iter()
        .rev()
        .take(LINES_OPEN)
        .map(|line| (line, 1.0))
        .collect();
    let last: Vec<_> = last.into_iter().rev().collect();
    lines(ui, room, &last);
    let names = SCOPES.map(|scope| ui.tr(scope_key(scope)));
    let name = ui.tr("session.chat.to");
    ui.choice(
        Id::of("session.chat.to"),
        to,
        &name,
        &mut state.scope,
        &names.each_ref().map(String::as_str),
    );
    if !scene.may(Permission::Chat) {
        let words = ui.tr("session.chat.not_allowed");
        row.cut_left(ui.px(12.0));
        ui.write(row, Letters::CONTROL, palette::SOFT, Align::Left, &words);
        return ui.take_key(NavKey::Escape).then_some(Ask::Back);
    }
    let words = ui.tr("session.chat.send");
    let send = row.cut_right(ui.button_width(&words));
    row.cut_right(ui.px(8.0));
    let field = Id::of("session.chat.line");
    if !ui.has_focus() {
        ui.focus(field);
    }
    // before the field, which keeps every key to itself
    let done = ui.take_enter(field) || ui.take_key(NavKey::Enter);
    let leaves = ui.take_key(NavKey::Escape);
    let hint = ui.tr("session.chat.hint");
    ui.text_field(field, row, &hint, &mut state.line, LONGEST);
    let sends = ui.button(Id::of("session.chat.send"), send, &words, Look::Main) || done;
    if leaves {
        return Some(Ask::Back);
    }
    if !sends {
        return None;
    }
    let line = std::mem::take(&mut state.line);
    if line.trim().is_empty() {
        return Some(Ask::Back);
    }
    Some(Ask::Say(
        SCOPES[state.scope.min(SCOPES.len() - 1)],
        line.trim().to_owned(),
    ))
}

/// Somebody whose name is to be written over their head.
pub struct Label {
    /// Where on the picture, pixels.
    pub at: Vec2,
    /// Their name.
    pub name: String,
    /// They speak now.
    pub speaks: bool,
    /// How clearly it is seen, 0 to 1.
    pub opacity: f32,
}

/// What of the session lies over the picture while one plays.
pub fn over(ui: &mut Ui, state: &mut State, scene: &SessionScene, labels: &[Label], writes: bool) {
    ui.over_picture();
    for label in labels {
        let role = Letters::NOTE.strong();
        let lamp = if label.speaks { ui.px(14.0) } else { 0.0 };
        let width = ui.width(role, &label.name) + 1.0 + lamp;
        let high = ui.px(role.line);
        let mut place = Rect::new(label.at.x - width * 0.5, label.at.y - high, width, high);
        if label.speaks {
            let at = Vec2::new(place.min.x + ui.px(4.0), place.centre().y);
            ui.lamp(at, ui.px(3.5), palette::CLEAR, label.opacity);
            place.cut_left(lamp);
        }
        let ink = colour(palette::INK, label.opacity);
        ui.write_in(place, role, ink, Align::Left, &label.name);
    }
    ui.on_ground();
    let now = ui.time();
    let last = scene.chat.last().map_or(0, |line| line.number);
    if state.seen.last().map_or(0, |seen| seen.0) < last {
        state.seen.push((last, now));
    }
    state.seen.retain(|(_, since)| now - since < LINE_STAYS);
    if !writes {
        let fresh: Vec<(&ChatLine, f32)> = scene
            .chat
            .iter()
            .filter_map(|line| {
                // the first note after the line says when it came
                let (_, since) = state.seen.iter().find(|(number, _)| *number >= line.number)?;
                let left = LINE_STAYS - (now - since);
                Some((line, left.clamp(0.0, 1.0) as f32))
            })
            .collect();
        let first = fresh.len().saturating_sub(LINES);
        let room = chat_room(ui);
        lines(ui, room, &fresh[first..]);
    }
}

/// How the session is now, as far as somebody has to know: the line, who waits for an answer, whether one is heard. Right-aligned under
/// each other from `at` on, in rows `width` wide.
pub fn notes(
    ui: &mut Ui,
    state: &State,
    scene: &SessionScene,
    talk: TalkState,
    writes: bool,
    (at, width): (Vec2, f32),
) {
    ui.over_picture();
    let mut y = at.y;
    // one below the other, each with the lamp of its state
    let mut note = |ui: &mut Ui, words: &str, lamp: Option<u32>| {
        let role = Letters::CONTROL.strong();
        let part = ui.motion.appeared(Id::of(("note", words)), MOVE);
        let line = ui.px(role.line);
        let rows = ui
            .canvas
            .fonts
            .wrap(words, ui.px(role.size), role.face, width - ui.px(18.0));
        for (number, row) in rows.iter().enumerate() {
            let place = Rect::new(at.x - width, y, width, line);
            ui.write_in(place, role, colour(palette::INK, part), Align::Right, row);
            if let Some(code) = lamp.filter(|_| number == 0) {
                let left = at.x - ui.width(role, row) - ui.px(11.0);
                ui.lamp(Vec2::new(left, place.centre().y), ui.px(4.5), code, part);
            }
            y += line;
        }
        y += ui.px(4.0);
    };
    let line = match scene.line {
        LineState::Good => None,
        LineState::Silent(seconds) => Some(say_with("session.silent", &[("seconds", &seconds.to_string())])),
        LineState::Lost => Some(say("session.line_lost")),
        LineState::Returning => Some(say("session.returning")),
    };
    if let Some(line) = line {
        let words = ui.say(&line).to_owned();
        note(ui, &words, Some(palette::CAUTION));
    }
    if scene.paused {
        let words = ui.tr("session.paused");
        note(ui, &words, None);
    }
    let waiting = state.friends.len()
        + scene.requests.len()
        + scene.role_wishes.len()
        + usize::from(scene.offered.is_some())
        + usize::from(scene.coupling_asked.is_some());
    if waiting > 0 && !writes {
        let words = say_with("session.waiting", &[("count", &waiting.to_string())]);
        let words = ui.say(&words).to_owned();
        note(ui, &words, None);
    }
    let talk = match talk {
        TalkState::Idle => None,
        TalkState::Sending => Some((way_name(scene.voice_way), Some(palette::CLEAR))),
        TalkState::OpeningMicrophone => Some((say("session.talk.opens"), None)),
        TalkState::NoWay => Some((say("session.talk.no_way"), Some(palette::CAUTION))),
        TalkState::NotAllowed => Some((say("session.talk.not_allowed"), Some(palette::CAUTION))),
        TalkState::NoMicrophone => Some((say("session.talk.no_microphone"), Some(palette::CAUTION))),
        TalkState::TooLong => Some((say("session.talk.too_long"), Some(palette::CAUTION))),
    };
    if let Some((words, code)) = talk {
        let words = ui.say(&words).to_owned();
        note(ui, &words, code);
    }
    ui.on_ground();
}

/// The session is over, or the way into it: why, and back again.
pub fn ended(ui: &mut Ui, state: &mut State, reason: &Message, covers: bool) -> Option<Ask> {
    if covers {
        let whole = ui.canvas.whole();
        ui.canvas.rect(whole, 0.0, colour(palette::GROUND, 1.0));
    }
    let (title, words) = (ui.tr("session.over"), ui.say(reason).to_owned());
    let needs_password = matches!(
        reason.key.as_str(),
        "net.refused.password" | "net.refused.password_needed"
    );
    let field = if needs_password { ui.px(ROW + 14.0) } else { 0.0 };
    let below = field + ways_height(ui, 2);
    let mut room = question(ui, &title, &words, below);
    let mut again = false;
    if needs_password {
        let row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(14.0));
        let field = Id::of("session.their_password");
        if !ui.has_focus() {
            ui.focus(field);
        }
        again |= ui.take_enter(field) || ui.take_key(NavKey::Enter);
        let hint = ui.tr("session.their_password");
        ui.text_field(field, row, &hint, &mut state.password, 60);
    }
    let (join, close) = (ui.tr("session.join_again"), ui.tr("session.close"));
    let all = [
        (Id::of("session.join_again"), join.as_str()),
        (Id::of("session.close"), close.as_str()),
    ];
    let pressed = ways(ui, &mut room, &all);
    again |= pressed == Some(0);
    let leaves = pressed == Some(1);
    if again {
        let password = std::mem::take(&mut state.password);
        return Some(Ask::JoinAgain(
            Some(password).filter(|password| !password.trim().is_empty()),
        ));
    }
    (leaves || ui.take_key(NavKey::Escape)).then_some(Ask::Quit)
}

/// Whether the others may hear the player.
pub fn microphone(ui: &mut Ui) -> Option<Ask> {
    let (title, words) = (ui.tr("session.microphone"), ui.tr("session.microphone.text"));
    let below = ways_height(ui, 2);
    let mut room = question(ui, &title, &words, below);
    let refuse = Id::of("session.microphone.no");
    // whoever only presses a key on doesn't open their microphone by it
    if !ui.has_focus() {
        ui.focus(refuse);
    }
    let (yes, no) = (ui.tr("session.microphone.yes"), ui.tr("session.microphone.no"));
    let all = [
        (Id::of("session.microphone.yes"), yes.as_str()),
        (refuse, no.as_str()),
    ];
    match ways(ui, &mut room, &all) {
        Some(0) => Some(Ask::Microphone),
        Some(_) => Some(Ask::Back),
        None => ui.take_key(NavKey::Escape).then_some(Ask::Back),
    }
}

/// Whether the player means to go to the session they chose in Discord, and leave this one.
pub fn invited(ui: &mut Ui, how: Leaving) -> Option<Ask> {
    let title = ui.tr("invited.title");
    let words = ui.tr(match how {
        Leaving::Drive { saves: true } => "invited.unsaved",
        Leaving::Drive { saves: false } => "invited.text",
        Leaving::Lead => "invited.lead",
        Leaving::Visit => "invited.visit",
    });
    let mut entries = vec![("invited.go", Ask::Visit { saves: false })];
    if matches!(how, Leaving::Drive { saves: true } | Leaving::Lead) {
        entries.insert(0, ("invited.save", Ask::Visit { saves: true }));
    }
    entries.push(("quit.stay", Ask::Stay));
    choose(ui, &title, &words, entries, Ask::Stay)
}

/// A question with an answer in each row. Escape is the last of them.
fn choose(ui: &mut Ui, title: &str, words: &str, entries: Vec<(&str, Ask)>, escape: Ask) -> Option<Ask> {
    let below = ways_height(ui, entries.len());
    let mut room = question(ui, title, words, below);
    let names: Vec<String> = entries.iter().map(|(key, _)| ui.tr(key)).collect();
    let all: Vec<(Id, &str)> = entries
        .iter()
        .zip(&names)
        .map(|((key, _), name)| (Id::of(key), name.as_str()))
        .collect();
    let gone = ways(ui, &mut room, &all);
    let asked = gone.and_then(|number| entries.into_iter().nth(number));
    let leaves = ui.take_key(NavKey::Escape).then_some(escape);
    asked.map(|(_, ask)| ask).or(leaves)
}

/// How a game is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leaving {
    /// The drive of the player.
    Drive {
        /// It can be saved.
        saves: bool,
    },
    /// A session others are in, too.
    Lead,
    /// The session of somebody else.
    Visit,
}

/// Whether the player means it, and whether the drive is to be saved before.
pub fn quit(ui: &mut Ui, how: Leaving) -> Option<Ask> {
    let title = ui.tr("quit.title");
    let words = ui.tr(match how {
        Leaving::Drive { saves: true } => "quit.unsaved",
        Leaving::Drive { saves: false } => "quit.text",
        Leaving::Lead => "quit.lead",
        Leaving::Visit => "quit.visit",
    });
    let mut entries = vec![("quit.stay", Ask::Back)];
    if matches!(how, Leaving::Drive { saves: true } | Leaving::Lead) {
        entries.push(("quit.save", Ask::SaveAndQuit));
    }
    entries.push(("quit.leave", Ask::Quit));
    choose(ui, &title, &words, entries, Ask::Back)
}

/// The saved drives, and saving this one. `can_save`: it is the player's own.
pub fn drives(ui: &mut Ui, state: &mut State, can_save: bool) -> Option<Ask> {
    let title = ui.tr("saves.title");
    let id = Id::of("saves");
    let words = ui.tr("saves.none");
    let mut high = if can_save { ui.px(ROW + 18.0) } else { 0.0 };
    high += if state.drives.is_empty() {
        ui.words_height(Letters::TEXT, &words, words_width(ui, 420.0))
    } else {
        scrolled(ui, id)
    };
    let (mut room, back) = page(ui, 420.0, high, &title);
    let mut asked = back.then_some(Ask::Back);
    if can_save {
        let mut row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(18.0));
        let words = ui.tr("saves.save");
        let place = row.cut_right(ui.button_width(&words));
        row.cut_right(ui.px(8.0));
        let hint = ui.tr("saves.name");
        ui.text_field(Id::of("saves.name"), row, &hint, &mut state.name, 80);
        if ui.button(Id::of("saves.save"), place, &words, Look::Main) {
            asked = Some(Ask::Save(std::mem::take(&mut state.name).trim().to_owned()));
        }
    }
    if state.drives.is_empty() {
        ui.words(&mut room, Letters::TEXT, palette::SOFT, &words);
        return asked;
    }
    let all = state.drives.clone();
    ui.scroll(id, room, |ui, room| {
        for drive in &all {
            let sure = state.deletes.as_ref() == Some(&drive.id);
            let go_on = ui.tr("saves.go_on");
            let delete = ui.tr(if sure { "saves.really" } else { "saves.delete" });
            let mut all = Vec::new();
            if drive.fault.is_none() {
                all.push((Id::of(("go on", &drive.id)), go_on.as_str(), Look::Plain));
            }
            let look = if sure { Look::Plain } else { Look::Quiet };
            all.push((Id::of(("delete", &drive.id)), delete.as_str(), look));
            let (name, note, code) = drive_lines(ui, drive);
            let entry = Entry {
                name: &name,
                note: &note,
                code,
                quiet: drive.fault.is_some(),
                shy: None,
                all: &all,
            };
            match entry.show(ui, room) {
                Some(0) if drive.fault.is_none() => asked = Some(Ask::GoOn(drive.id.clone())),
                Some(_) if sure => {
                    asked = Some(Ask::DeleteDrive(drive.id.clone()));
                    state.deletes = None;
                }
                Some(_) => state.deletes = Some(drive.id.clone()),
                None => {}
            }
        }
    });
    asked
}

/// The two lines which say what a drive is.
fn drive_lines(ui: &Ui, drive: &SavedDrive) -> (String, String, u32) {
    let header = &drive.header;
    let stamp = rsz_launcher_core::date::stamp(header.saved);
    let scenery = header
        .scenery
        .trim_start_matches('$')
        .trim_end_matches(".scn")
        .to_owned();
    let name = if header.name.is_empty() {
        scenery.clone()
    } else {
        header.name.clone()
    };
    let by_itself = if header.kind == SaveKind::Automatic {
        format!(" ({})", ui.tr("saves.by_itself"))
    } else {
        String::new()
    };
    let first = format!("{name}{by_itself}");
    if let Some(fault) = &drive.fault {
        return (first, ui.say(&fault.message).to_owned(), palette::CAUTION);
    }
    let mut parts = vec![stamp];
    if !header.name.is_empty() {
        // what it is called says nothing of where it is
        parts.push(scenery);
    }
    parts.extend(header.vehicle_name.as_ref().map(|name| name.to_uppercase()));
    parts.extend(header.time.map(|time| time.to_string()));
    if header.kilometres >= 0.1 {
        parts.push(format!("{} km", number(ui.language(), header.kilometres, 1)));
    }
    (first, parts.join(" · "), palette::SOFT)
}

/// The picture of a drive, for whoever draws one.
pub fn picture_of(drive: &SavedDrive) -> Option<&PathBuf> {
    drive.picture.as_ref()
}

/// A window which is drawn for a test, by its name.
#[cfg(test)]
type Example = (&'static str, Box<dyn FnMut(&mut Ui)>);

/// The windows with something in them, for the test which looks for words cut off.
#[cfg(test)]
pub(crate) fn examples() -> Vec<Example> {
    let quit = |name, how| -> Example { (name, Box::new(move |ui: &mut Ui| drop(quit(ui, how)))) };
    let invited_now = |name, how| -> Example { (name, Box::new(move |ui: &mut Ui| drop(invited(ui, how)))) };
    vec![
        quit("quit a drive", Leaving::Drive { saves: true }),
        quit("quit without saving", Leaving::Drive { saves: false }),
        quit("quit a session", Leaving::Lead),
        quit("quit a visit", Leaving::Visit),
        invited_now("called from a drive", Leaving::Drive { saves: true }),
        invited_now("called without saving", Leaving::Drive { saves: false }),
        invited_now("called from a session", Leaving::Lead),
        invited_now("called from a visit", Leaving::Visit),
        ("microphone", Box::new(|ui| drop(microphone(ui)))),
        (
            "session",
            Box::new(|ui| {
                let mut state = State {
                    friends: vec![("7".into(), "Bartłomiej Dłuższy".into())],
                    ..State::default()
                };
                drop(session(ui, &mut state, &tests::scene()));
            }),
        ),
        (
            "chat",
            Box::new(|ui| drop(chat(ui, &mut State::default(), &tests::scene()))),
        ),
        (
            "drives",
            Box::new(|ui| drop(drives(ui, &mut State::default(), true))),
        ),
        (
            "session over",
            Box::new(|ui| drop(ended(ui, &mut State::default(), &say("session.left"), true))),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::TrainLine;
    use crate::session::scene::Door;
    use crate::ui::UiInput;
    use rsz_core::VehicleId;
    use rsz_launcher_core::saves::SaveHeader;
    use rsz_launcher_core::text::Language;
    use rsz_net::roles::Permissions;
    use std::sync::Arc;

    pub(super) fn scene() -> SessionScene {
        let player = |id: u16, name: &str, role| PlayerLine {
            id: PlayerId(id),
            name: name.into(),
            role,
            presence: Presence::Playing,
            muted: false,
            ping: 40,
            speaks: false,
        };
        SessionScene {
            leads: true,
            permissions: Permissions::ALL,
            door: Some(Door {
                code: Some("ABCD-EFGH-JKLM".into()),
                link: "ruszyna://join/ABCD".into(),
                ..Door::default()
            }),
            players: vec![player(0, "Host", Role::Moderator), player(1, "Ann", Role::Driver)],
            requests: vec![(7, "Bob".into())],
            trains: vec![TrainLine {
                vehicle: VehicleId(3),
                name: "ep07".into(),
                crew: vec![PlayerId(0)],
                open: false,
            }],
            chat: Arc::new(vec![ChatLine {
                number: 1,
                from: Some((PlayerId(1), "Ann".into())),
                scope: ChatScope::Everybody,
                text: Message::plain("hello"),
            }]),
            speed: 1.0,
            ..SessionScene::default()
        }
    }

    fn ui() -> Ui {
        let mut ui = Ui::default();
        ui.set_look(Language::Polish, 1.0, 0.65);
        ui
    }

    /// Presses the button with this name, wherever it is, and says what came of it.
    fn enter(ui: &mut Ui, id: Id, mut show: impl FnMut(&mut Ui) -> Option<Ask>) -> Option<Ask> {
        let size = Vec2::new(1920.0, 1080.0);
        for _ in 0..2 {
            ui.begin(size, UiInput::default(), 0.016);
            show(ui);
            ui.focus(id);
            ui.end();
        }
        let input = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, input, 0.016);
        let asked = show(ui);
        ui.end();
        asked
    }

    #[test]
    fn the_host_lets_somebody_in() {
        let (mut ui, mut state, scene) = (ui(), State::default(), scene());
        let asked = enter(&mut ui, Id::of(("request 7", "yes")), |ui| {
            session(ui, &mut state, &scene)
        });
        let admit = SessionAct::Answer {
            request: 7,
            admit: true,
        };
        assert_eq!(asked, Some(Ask::Session(admit)));
        // the row of a player opens, and there they can be sent out
        assert_eq!(
            enter(&mut ui, Id::of(("player", 1_u16)), |ui| session(
                ui, &mut state, &scene
            )),
            None
        );
        assert_eq!(state.chosen, Some(PlayerId(1)));
    }

    #[test]
    fn a_friend_who_asks_in_discord_is_answered_on_the_page_of_the_session() {
        let (mut ui, scene) = (ui(), scene());
        let mut state = State {
            friends: vec![("77".into(), "Ann".into())],
            ..State::default()
        };
        for (word, admits) in [("yes", true), ("no", false)] {
            let asked = enter(&mut ui, Id::of(("friend 77", word)), |ui| {
                session(ui, &mut state, &scene)
            });
            let id = "77".into();
            assert_eq!(asked, Some(Ask::Friend { id, admits }));
        }
    }

    #[test]
    fn whoever_is_called_away_may_save_first_or_stay() {
        let mut ui = ui();
        let mut answer = |id: &str, how| enter(&mut ui, Id::of(id), |ui| invited(ui, how));
        let drive = Leaving::Drive { saves: true };
        assert_eq!(answer("invited.save", drive), Some(Ask::Visit { saves: true }));
        assert_eq!(answer("invited.go", drive), Some(Ask::Visit { saves: false }));
        assert_eq!(answer("quit.stay", drive), Some(Ask::Stay));
        // a guest has nothing to save
        assert_eq!(answer("invited.save", Leaving::Visit), None);
        assert_eq!(
            answer("invited.go", Leaving::Visit),
            Some(Ask::Visit { saves: false })
        );
    }

    #[test]
    fn the_code_and_the_link_are_copied_with_a_button() {
        let (mut ui, mut state, scene) = (ui(), State::default(), scene());
        for (id, words) in [
            ("session.code", "ABCD-EFGH-JKLM"),
            ("session.link", "ruszyna://join/ABCD"),
        ] {
            assert_eq!(ui.take_copies(), None);
            let asked = enter(&mut ui, Id::of(id), |ui| session(ui, &mut state, &scene));
            assert_eq!(asked, None);
            assert_eq!(ui.take_copies().as_deref(), Some(words));
        }
    }

    #[test]
    fn a_line_is_sent_and_an_empty_one_closes_the_window() {
        let (mut ui, mut state, scene) = (ui(), State::default(), scene());
        let size = Vec2::new(1280.0, 720.0);
        ui.begin(size, UiInput::default(), 0.016);
        chat(&mut ui, &mut state, &scene);
        ui.end();
        let typed = UiInput {
            typed: "cześć".into(),
            ..UiInput::default()
        };
        ui.begin(size, typed, 0.016);
        assert_eq!(chat(&mut ui, &mut state, &scene), None);
        ui.end();
        let done = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, done.clone(), 0.016);
        let said = chat(&mut ui, &mut state, &scene);
        ui.end();
        assert_eq!(said, Some(Ask::Say(ChatScope::Everybody, "cześć".into())));
        ui.begin(size, done, 0.016);
        assert_eq!(chat(&mut ui, &mut state, &scene), Some(Ask::Back));
        ui.end();
    }

    #[test]
    fn a_password_goes_with_enter() {
        let (mut ui, mut state) = (ui(), State::default());
        let reason = Message {
            key: "net.refused.password".into(),
            ..Message::plain("no")
        };
        let size = Vec2::new(1280.0, 720.0);
        ui.begin(size, UiInput::default(), 0.016);
        ended(&mut ui, &mut state, &reason, false);
        ui.end();
        let typed = UiInput {
            typed: "semafor".into(),
            ..UiInput::default()
        };
        ui.begin(size, typed, 0.016);
        assert_eq!(ended(&mut ui, &mut state, &reason, false), None);
        ui.end();
        let done = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        ui.begin(size, done, 0.016);
        let asked = ended(&mut ui, &mut state, &reason, false);
        ui.end();
        assert_eq!(asked, Some(Ask::JoinAgain(Some("semafor".into()))));
    }

    #[test]
    fn a_drive_is_deleted_only_when_asked_twice() {
        let mut state = State {
            drives: vec![SavedDrive {
                id: "2026-12-24".into(),
                header: SaveHeader {
                    scenery: "$td.scn".into(),
                    ..SaveHeader::default()
                },
                ..SavedDrive::default()
            }],
            ..State::default()
        };
        let mut ui = ui();
        let id = String::from("2026-12-24");
        let delete = Id::of(("delete", &id));
        assert_eq!(enter(&mut ui, delete, |ui| drives(ui, &mut state, true)), None);
        assert_eq!(
            enter(&mut ui, delete, |ui| drives(ui, &mut state, true)),
            Some(Ask::DeleteDrive(id.clone()))
        );
        assert_eq!(
            enter(&mut ui, Id::of(("go on", &id)), |ui| drives(ui, &mut state, true)),
            Some(Ask::GoOn(id))
        );
    }
}
