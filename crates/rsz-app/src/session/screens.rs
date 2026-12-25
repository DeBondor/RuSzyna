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
use crate::screens::{Ask, Menu, board};
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};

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
}

fn role_key(role: Role) -> Message {
    role_name(role)
}

fn text(ui: &mut Ui, rect: Rect, weight: Weight, code: u32, align: Align, words: &str) {
    let size = ui.px(TEXT);
    ui.canvas
        .text_in(rect, size, weight, colour(code, 1.0), align, words);
}

/// A small heading over a part of a window.
fn heading(ui: &mut Ui, room: &mut Rect, key: &str) {
    room.cut_top(ui.px(10.0));
    let row = room.cut_top(ui.px(26.0));
    let words = ui.tr(key);
    let size = ui.px(SMALL);
    ui.canvas.text_in(
        row,
        size,
        Weight::Bold,
        colour(palette::FAINT, 1.0),
        Align::Left,
        &words,
    );
}

/// Buttons beside each other, all as wide. Gives the number of the one which was pressed.
fn buttons(ui: &mut Ui, room: &mut Rect, id: &str, names: &[String], look: Look) -> Option<usize> {
    let mut row = room.cut_top(ui.px(ROW - 4.0));
    room.cut_top(ui.px(8.0));
    let gap = ui.px(8.0);
    let width = (row.width() - gap * (names.len().max(1) - 1) as f32) / names.len().max(1) as f32;
    let mut pressed = None;
    for (number, name) in names.iter().enumerate() {
        let place = row.cut_left(width);
        row.cut_left(gap);
        if ui.button(Id::of((id, number)), place, name, look) {
            pressed = Some(number);
        }
    }
    pressed
}

/// The window of the session: the ways in, who is there, and what one may do with them.
pub fn session(ui: &mut Ui, state: &mut State, scene: &SessionScene) -> Option<Ask> {
    ui.dim(0.45);
    let title = ui.tr("session.title");
    let (mut room, back) = board(ui, 760.0, 800.0, &title);
    let mut asked = back.then_some(Ask::Back);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(10.0));
    let leave = foot.cut_right(ui.px(230.0));
    let words = ui.tr(if scene.leads {
        "session.end"
    } else {
        "session.leave"
    });
    if ui.button(Id::of("session.leave"), leave, &words, Look::Plain) {
        asked = Some(Ask::Open(Menu::Quit));
    }
    ui.scroll(Id::of("session"), room, |ui, room| {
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

/// What waits for an answer.
fn requests(ui: &mut Ui, room: &mut Rect, scene: &SessionScene) -> Option<SessionAct> {
    let mut asked = None;
    let question = |ui: &mut Ui, room: &mut Rect, words: Message, id: &str, keys: [&str; 2]| {
        let mut row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(6.0));
        let (no, yes) = (ui.tr(keys[1]), ui.tr(keys[0]));
        let place = row.cut_right(ui.px(130.0));
        row.cut_right(ui.px(8.0));
        let refused = ui.button(Id::of((id, "no")), place, &no, Look::Plain);
        let place = row.cut_right(ui.px(130.0));
        row.cut_right(ui.px(8.0));
        let granted = ui.button(Id::of((id, "yes")), place, &yes, Look::Main);
        let words = ui.say(&words).to_owned();
        text(ui, row, Weight::Regular, palette::INK, Align::Left, &words);
        (granted || refused).then_some(granted)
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
        ui.label(room, &words, palette::CAUTION);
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
    let row = room.cut_top(ui.px(28.0));
    let way = way_name(scene.voice_way);
    let way = ui.say(&way).to_owned();
    text(ui, row, Weight::Regular, palette::FAINT, Align::Left, &way);
    asked
}

/// The ways into a session which is led here.
fn door(ui: &mut Ui, room: &mut Rect, state: &mut State, scene: &SessionScene) -> Option<SessionAct> {
    let door = scene.door.as_ref()?;
    let mut asked = None;
    heading(ui, room, "session.door");
    match &door.code {
        Some(code) => {
            let mut row = room.cut_top(ui.px(ROW));
            let place = row.cut_left(ui.px(200.0));
            let name = ui.tr("session.code");
            text(ui, place, Weight::Regular, palette::INK, Align::Left, &name);
            let size = ui.px(TEXT * 1.3);
            ui.canvas.text_in(
                row,
                size,
                Weight::Bold,
                colour(palette::ACCENT, 1.0),
                Align::Right,
                code,
            );
        }
        None if door.code_failed => {
            let words = ui.tr("session.code_failed");
            ui.paragraph(room, &words, SMALL, palette::CAUTION);
        }
        None => {}
    }
    let name = ui.tr("session.link");
    ui.label(room, &name, palette::INK);
    ui.paragraph(room, &door.link, SMALL, palette::FAINT);
    room.cut_top(ui.px(8.0));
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
    let mut row = room.cut_top(ui.px(ROW));
    let set = row.cut_right(ui.px(130.0));
    row.cut_right(ui.px(8.0));
    let hint = ui.tr(if door.has_password {
        "session.password_set"
    } else {
        "session.password"
    });
    ui.text_field(Id::of("session.password"), row, &hint, &mut state.password, 60);
    let words = ui.tr(if state.password.trim().is_empty() && door.has_password {
        "session.password_off"
    } else {
        "session.set"
    });
    if ui.button(Id::of("session.password.set"), set, &words, Look::Plain) {
        let password = std::mem::take(&mut state.password);
        asked = Some(SessionAct::Password(
            Some(password).filter(|password| !password.trim().is_empty()),
        ));
    }
    asked
}

fn presence(player: &PlayerLine) -> (Message, u32) {
    match player.presence {
        Presence::Loading => (say("session.loads"), palette::FAINT),
        Presence::Faltering => (say("session.falters"), palette::CAUTION),
        Presence::Away => (say("session.away"), palette::STOP),
        Presence::Playing => (
            say_with("session.delay", &[("ms", &player.ping.to_string())]),
            palette::FAINT,
        ),
    }
}

fn players(ui: &mut Ui, room: &mut Rect, state: &mut State, scene: &SessionScene) -> Option<SessionAct> {
    let mut asked = None;
    heading(ui, room, "session.players");
    for player in &scene.players {
        let mut row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(4.0));
        let is_me = player.id == scene.me;
        let open = state.chosen == Some(player.id);
        let place = row.cut_left(row.width() * 0.36);
        row.cut_left(ui.px(12.0));
        let mark = if player.speaks { "• " } else { "" };
        let name = format!("{mark}{}", player.name);
        if is_me {
            text(ui, place, Weight::Bold, palette::INK, Align::Left, &name);
        } else {
            let look = if open { Look::Chosen } else { Look::Plain };
            if ui.button(Id::of(("player", player.id.0)), place, &name, look) {
                state.chosen = (!open).then_some(player.id);
            }
        }
        let (line, code) = presence(player);
        let line = ui.say(&line).to_owned();
        let place = row.cut_right(row.width() * 0.3);
        text(ui, place, Weight::Regular, code, Align::Right, &line);
        let role = ui.say(&role_key(player.role)).to_owned();
        let train = scene.trains.iter().find(|train| train.crew.contains(&player.id));
        let muted = if player.muted {
            format!(", {}", ui.tr("session.muted"))
        } else {
            String::new()
        };
        let words = match train {
            Some(train) => format!("{role}{muted}, {}", train.name.to_uppercase()),
            None => format!("{role}{muted}"),
        };
        text(ui, row, Weight::Regular, palette::INK, Align::Left, &words);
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
    for some in acts.chunks(3) {
        let names: Vec<String> = some.iter().map(|(key, _)| ui.tr(key)).collect();
        let id = some.first().map_or("", |(key, _)| key);
        if let Some(number) = buttons(ui, room, id, &names, Look::Plain) {
            asked = some.get(number).map(|(_, act)| act.clone());
        }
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
        let mut row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(4.0));
        let place = row.cut_right(ui.px(170.0));
        let words = ui.tr("session.unban");
        if ui.button(Id::of(("unban", identity)), place, &words, Look::Plain) {
            asked = Some(SessionAct::Unban(*identity));
        }
        text(ui, row, Weight::Regular, palette::INK, Align::Left, name);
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
        None => (words.to_owned(), palette::FAINT),
        Some((_, name)) if line.scope == ChatScope::Everybody => (format!("{name}: {words}"), palette::INK),
        Some((_, name)) => (
            format!("{name} ({}): {words}", ui.tr(scope_key(line.scope))),
            palette::INK,
        ),
    }
}

/// Lines of the chat, the last one at the foot of the room.
fn lines(ui: &mut Ui, room: Rect, shown: &[(&ChatLine, f32)]) {
    let size = ui.px(SMALL * 1.1);
    let height = ui.canvas.fonts.line(size) * 1.1;
    let mut foot = room.max.y - height * 0.3;
    for (line, opacity) in shown.iter().rev() {
        let (words, code) = line_of(ui, line);
        let rows = ui
            .canvas
            .fonts
            .wrap(&words, size, Weight::Regular, room.width() - ui.px(16.0));
        let top = foot - height * rows.len() as f32;
        if top < room.min.y {
            break;
        }
        let ground = Rect::new(room.min.x, top + height * 0.25, room.width(), foot - top);
        ui.canvas
            .rect(ground, ui.px(4.0), colour(palette::PAPER, 0.5 * opacity));
        for (number, row) in rows.iter().enumerate() {
            let at = Vec2::new(room.min.x + ui.px(8.0), top + height * (number + 1) as f32);
            ui.canvas.text(
                at,
                size,
                Weight::Regular,
                colour(code, *opacity),
                Align::Left,
                row,
            );
        }
        foot = top;
    }
}

fn chat_room(ui: &Ui) -> Rect {
    let whole = ui.canvas.whole();
    let margin = ui.px(18.0);
    let width = ui.px(520.0).min(whole.width() - margin * 2.0);
    let foot = whole.max.y - ui.px(64.0);
    let height = ui.px(420.0).min(foot - margin);
    Rect::new(whole.min.x + margin, foot - height, width, height)
}

/// The line for writing to the others, with what was said before.
pub fn chat(ui: &mut Ui, state: &mut State, scene: &SessionScene) -> Option<Ask> {
    let mut room = chat_room(ui);
    let mut row = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(6.0));
    let to = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(6.0));
    let last: Vec<(&ChatLine, f32)> = scene
        .chat
        .iter()
        .rev()
        .take(LINES_OPEN)
        .map(|line| (line, 1.0))
        .collect();
    let last: Vec<_> = last.into_iter().rev().collect();
    lines(ui, room, &last);
    let ground = Rect::new(to.min.x, to.min.y, to.width(), to.height());
    ui.canvas.rect(ground, ui.px(6.0), colour(palette::PAPER, 0.75));
    let names = SCOPES.map(|scope| ui.tr(scope_key(scope)));
    let name = ui.tr("session.chat.to");
    ui.choice(
        Id::of("session.chat.to"),
        to.shrunk(ui.px(2.0)),
        &name,
        &mut state.scope,
        &names.each_ref().map(String::as_str),
    );
    if !scene.may(Permission::Chat) {
        let words = ui.tr("session.chat.not_allowed");
        ui.canvas.rect(row, ui.px(6.0), colour(palette::PAPER, 0.75));
        text(ui, row, Weight::Regular, palette::CAUTION, Align::Centre, &words);
        return ui.take_key(NavKey::Escape).then_some(Ask::Back);
    }
    let send = row.cut_right(ui.px(110.0));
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
    let words = ui.tr("session.chat.send");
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
pub fn over(
    ui: &mut Ui,
    state: &mut State,
    scene: &SessionScene,
    labels: &[Label],
    talk: TalkState,
    writes: bool,
) {
    for label in labels {
        let size = ui.px(SMALL);
        let words = if label.speaks {
            format!("• {}", label.name)
        } else {
            label.name.clone()
        };
        let width = ui.canvas.fonts.width(&words, size, Weight::Bold) + ui.px(12.0);
        let ground = Rect::new(
            label.at.x - width * 0.5,
            label.at.y - size * 1.4,
            width,
            size * 1.5,
        );
        ui.canvas
            .rect(ground, ui.px(4.0), colour(palette::PAPER, 0.55 * label.opacity));
        let code = if label.speaks {
            palette::ACCENT
        } else {
            palette::INK
        };
        ui.canvas.text_in(
            ground,
            size,
            Weight::Bold,
            colour(code, label.opacity),
            Align::Centre,
            &words,
        );
    }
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
        let mut room = chat_room(ui);
        room.cut_bottom(ui.px(ROW));
        lines(ui, room, &fresh[first..]);
    }
    let whole = ui.canvas.whole();
    let mut y = whole.min.y + ui.px(70.0);
    let mut banner = |ui: &mut Ui, words: &str, code: u32| {
        let size = ui.px(TEXT);
        let width = ui.canvas.fonts.width(words, size, Weight::Bold) + ui.px(32.0);
        let rect = Rect::new(whole.centre().x - width * 0.5, y, width, size * 1.9);
        ui.canvas.rect(rect, ui.px(6.0), colour(palette::PAPER, 0.75));
        ui.canvas
            .text_in(rect, size, Weight::Bold, colour(code, 1.0), Align::Centre, words);
        y += size * 2.2;
    };
    let line = match scene.line {
        LineState::Good => None,
        LineState::Silent(seconds) => Some(say_with("session.silent", &[("seconds", &seconds.to_string())])),
        LineState::Lost => Some(say("session.line_lost")),
        LineState::Returning => Some(say("session.returning")),
    };
    if let Some(line) = line {
        let words = ui.say(&line).to_owned();
        banner(ui, &words, palette::CAUTION);
    }
    if scene.paused {
        let words = ui.tr("session.paused");
        banner(ui, &words, palette::INK);
    }
    let waiting = scene.requests.len()
        + scene.role_wishes.len()
        + usize::from(scene.offered.is_some())
        + usize::from(scene.coupling_asked.is_some());
    if waiting > 0 && !writes {
        let words = say_with("session.waiting", &[("count", &waiting.to_string())]);
        let words = ui.say(&words).to_owned();
        banner(ui, &words, palette::ACCENT);
    }
    let talk = match talk {
        TalkState::Idle => None,
        TalkState::Sending => Some((way_name(scene.voice_way), palette::CLEAR)),
        TalkState::OpeningMicrophone => Some((say("session.talk.opens"), palette::FAINT)),
        TalkState::NoWay => Some((say("session.talk.no_way"), palette::CAUTION)),
        TalkState::NotAllowed => Some((say("session.talk.not_allowed"), palette::CAUTION)),
        TalkState::NoMicrophone => Some((say("session.talk.no_microphone"), palette::CAUTION)),
        TalkState::TooLong => Some((say("session.talk.too_long"), palette::CAUTION)),
    };
    if let Some((words, code)) = talk {
        let words = ui.say(&words).to_owned();
        banner(ui, &words, code);
    }
}

/// The session is over, or the way into it: why, and back again.
pub fn ended(ui: &mut Ui, state: &mut State, reason: &Message, covers: bool) -> Option<Ask> {
    let whole = ui.canvas.whole();
    if covers {
        ui.canvas.rect(whole, 0.0, colour(palette::PAPER, 1.0));
    } else {
        ui.dim(0.6);
    }
    let rect = whole.middle(ui.px(620.0).min(whole.width() * 0.9), ui.px(320.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("session.over");
    ui.title(&mut room, &title);
    let mut foot = room.cut_bottom(ui.px(ROW));
    room.cut_bottom(ui.px(12.0));
    let words = ui.say(reason).to_owned();
    ui.paragraph(&mut room, &words, TEXT, palette::INK);
    room.cut_top(ui.px(12.0));
    let needs_password = matches!(
        reason.key.as_str(),
        "net.refused.password" | "net.refused.password_needed"
    );
    let mut again = false;
    if needs_password {
        let row = room.cut_top(ui.px(ROW));
        let field = Id::of("session.their_password");
        if !ui.has_focus() {
            ui.focus(field);
        }
        again |= ui.take_enter(field) || ui.take_key(NavKey::Enter);
        let hint = ui.tr("session.their_password");
        ui.text_field(field, row, &hint, &mut state.password, 60);
    }
    let half = (foot.width() - ui.px(12.0)) * 0.5;
    let leave = foot.cut_left(half);
    let join = foot.cut_right(half);
    let (leave_words, join_words) = (ui.tr("session.close"), ui.tr("session.join_again"));
    let leaves = ui.button(Id::of("session.close"), leave, &leave_words, Look::Plain);
    again |= ui.button(Id::of("session.join_again"), join, &join_words, Look::Main);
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
    ui.dim(0.55);
    let rect = ui.canvas.whole().middle(ui.px(560.0), ui.px(270.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("session.microphone");
    ui.title(&mut room, &title);
    let words = ui.tr("session.microphone.text");
    ui.paragraph(&mut room, &words, TEXT, palette::FAINT);
    let mut foot = room.cut_bottom(ui.px(ROW));
    let half = (foot.width() - ui.px(12.0)) * 0.5;
    let no = foot.cut_left(half);
    let yes = foot.cut_right(half);
    let (no_words, yes_words) = (ui.tr("session.microphone.no"), ui.tr("session.microphone.yes"));
    let refuses = ui.button(Id::of("session.microphone.no"), no, &no_words, Look::Plain);
    let agrees = ui.button(Id::of("session.microphone.yes"), yes, &yes_words, Look::Main);
    if !ui.has_focus() {
        ui.focus(Id::of("session.microphone.no"));
    }
    if agrees {
        Some(Ask::Microphone)
    } else {
        (refuses || ui.take_key(NavKey::Escape)).then_some(Ask::Back)
    }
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
    ui.dim(0.55);
    let rect = ui.canvas.whole().middle(ui.px(640.0), ui.px(240.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("quit.title");
    ui.title(&mut room, &title);
    let words = ui.tr(match how {
        Leaving::Drive { saves: true } => "quit.unsaved",
        Leaving::Drive { saves: false } => "quit.text",
        Leaving::Lead => "quit.lead",
        Leaving::Visit => "quit.visit",
    });
    ui.paragraph(&mut room, &words, TEXT, palette::FAINT);
    let mut foot = room.cut_bottom(ui.px(ROW));
    let mut entries = vec![("quit.stay", Ask::Back)];
    if matches!(how, Leaving::Drive { saves: true } | Leaving::Lead) {
        entries.push(("quit.save", Ask::SaveAndQuit));
    }
    entries.push(("quit.leave", Ask::Quit));
    let gap = ui.px(12.0);
    let width = (foot.width() - gap * (entries.len() - 1) as f32) / entries.len() as f32;
    let last = entries.len() - 1;
    let mut asked = None;
    for (number, (key, ask)) in entries.into_iter().enumerate() {
        let place = foot.cut_left(width);
        foot.cut_left(gap);
        let words = ui.tr(key);
        let look = if number == last { Look::Main } else { Look::Plain };
        if ui.button(Id::of(key), place, &words, look) {
            asked = Some(ask);
        }
    }
    if !ui.has_focus() {
        ui.focus(Id::of("quit.stay"));
    }
    asked.or(ui.take_key(NavKey::Escape).then_some(Ask::Back))
}

/// The saved drives, and saving this one. `can_save`: it is the player's own.
pub fn drives(ui: &mut Ui, state: &mut State, can_save: bool) -> Option<Ask> {
    ui.dim(0.45);
    let title = ui.tr("saves.title");
    let (mut room, back) = board(ui, 860.0, 760.0, &title);
    let mut asked = back.then_some(Ask::Back);
    if can_save {
        let mut row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(14.0));
        let place = row.cut_right(ui.px(170.0));
        row.cut_right(ui.px(8.0));
        let hint = ui.tr("saves.name");
        ui.text_field(Id::of("saves.name"), row, &hint, &mut state.name, 80);
        let words = ui.tr("saves.save");
        if ui.button(Id::of("saves.save"), place, &words, Look::Main) {
            asked = Some(Ask::Save(std::mem::take(&mut state.name).trim().to_owned()));
        }
    }
    if state.drives.is_empty() {
        let words = ui.tr("saves.none");
        ui.paragraph(&mut room, &words, TEXT, palette::FAINT);
        return asked;
    }
    let all = state.drives.clone();
    ui.scroll(Id::of("saves"), room, |ui, room| {
        for drive in &all {
            let mut row = room.cut_top(ui.px(64.0));
            room.cut_top(ui.px(8.0));
            ui.canvas.rect(row, ui.px(6.0), colour(palette::PAPER, 0.45));
            row = Rect::new(
                row.min.x + ui.px(12.0),
                row.min.y,
                row.width() - ui.px(24.0),
                row.height(),
            );
            let middle = |ui: &Ui, place: Rect| place.middle(place.width(), ui.px(ROW - 4.0));
            let place = row.cut_right(ui.px(120.0));
            row.cut_right(ui.px(8.0));
            let sure = state.deletes.as_ref() == Some(&drive.id);
            let words = ui.tr(if sure { "saves.really" } else { "saves.delete" });
            let place = middle(ui, place);
            if ui.button(Id::of(("delete", &drive.id)), place, &words, Look::Plain) {
                if sure {
                    asked = Some(Ask::DeleteDrive(drive.id.clone()));
                    state.deletes = None;
                } else {
                    state.deletes = Some(drive.id.clone());
                }
            }
            if drive.fault.is_none() {
                let place = row.cut_right(ui.px(130.0));
                row.cut_right(ui.px(8.0));
                let place = middle(ui, place);
                let words = ui.tr("saves.go_on");
                if ui.button(Id::of(("go on", &drive.id)), place, &words, Look::Main) {
                    asked = Some(Ask::GoOn(drive.id.clone()));
                }
            }
            let mut upper = row;
            let lower = upper.cut_bottom(row.height() * 0.5);
            let (first, second, code) = drive_lines(ui, drive);
            text(ui, upper, Weight::Bold, palette::INK, Align::Left, &first);
            let size = ui.px(SMALL);
            ui.canvas.text_in(
                lower,
                size,
                Weight::Regular,
                colour(code, 1.0),
                Align::Left,
                &second,
            );
        }
    });
    asked
}

/// The two lines which say what a drive is.
fn drive_lines(ui: &Ui, drive: &SavedDrive) -> (String, String, u32) {
    let header = &drive.header;
    let stamp = rsz_launcher_core::date::stamp(header.saved);
    let name = if header.name.is_empty() {
        header
            .scenery
            .trim_start_matches('$')
            .trim_end_matches(".scn")
            .to_owned()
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
    let mut parts = vec![stamp, header.scenery.clone()];
    parts.extend(header.vehicle_name.as_ref().map(|name| name.to_uppercase()));
    parts.extend(header.time.map(|time| time.to_string()));
    if header.kilometres >= 0.1 {
        parts.push(format!("{:.1} km", header.kilometres));
    }
    (first, parts.join("  ·  "), palette::FAINT)
}

/// The picture of a drive, for whoever draws one.
pub fn picture_of(drive: &SavedDrive) -> Option<&PathBuf> {
    drive.picture.as_ref()
}

/// Nothing is written over by a colour which can't be seen.
/// A window which is drawn for a test, by its name.
#[cfg(test)]
type Example = (&'static str, Box<dyn FnMut(&mut Ui)>);

/// The windows with something in them, for the test which looks for words cut off.
#[cfg(test)]
pub(crate) fn examples() -> Vec<Example> {
    let quit = |name, how| -> Example { (name, Box::new(move |ui: &mut Ui| drop(quit(ui, how)))) };
    vec![
        quit("quit a drive", Leaving::Drive { saves: true }),
        quit("quit without saving", Leaving::Drive { saves: false }),
        quit("quit a session", Leaving::Lead),
        quit("quit a visit", Leaving::Visit),
        ("microphone", Box::new(|ui| drop(microphone(ui)))),
        (
            "session",
            Box::new(|ui| drop(session(ui, &mut State::default(), &tests::scene()))),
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
