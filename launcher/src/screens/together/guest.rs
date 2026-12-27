// SPDX-License-Identifier: MPL-2.0
//! Somebody else's drive: what is played there and whether it is all here, once the player has asked, and keeping the invitation.

use super::*;
use crate::format::duration;
use crate::logic::together::role_text;
use crate::text::trn;
use crate::ui::states::{bar, notice};
use crate::ui::{lamp, room, text, wrap};

/// Who plays there and for how long, as far as the host has told.
fn who_is_there(comparison: &Comparison, cx: &App) -> Option<String> {
    let key = match comparison.players.len() {
        0 => return None,
        1 => "join.player",
        _ => "join.players",
    };
    let names = trf(cx, key, &[("names", &comparison.players.join(", "))]);
    let minutes = u64::from(comparison.seconds) / 60 * 60;
    Some(if minutes == 0 {
        names.to_string()
    } else {
        format!(
            "{names} · {}",
            trf(cx, "join.since", &[("time", &duration(minutes))])
        )
    })
}

impl Together {
    pub(super) fn guest(&mut self, invitation: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let servers = self.saved();
        let known = kept(&servers, invitation)
            .and_then(|place| servers.get(place))
            .cloned();
        let scene = self.scene_of(invitation, cx);
        let played = self.seen_of(invitation).map(|(comparison, _)| {
            let title = scene.as_ref().map(|scene| scene.title.clone());
            title.unwrap_or_else(|| comparison.scenery.clone())
        });
        let sent = matches!(&self.guest, Some((guest, true)) if guest == invitation);
        let of_code: Option<SharedString> = match code(invitation) {
            Some(code) => Some(code.to_owned().into()),
            None if sent => Some(tr(cx, "together.guest.link")),
            None if known.is_none() => Some(tr(cx, "together.guest.address")),
            None => None,
        };
        // the name one gave it, or else what is played, or else that it is an invitation
        let (title, facts): (SharedString, Option<SharedString>) = match (&known, played) {
            (Some(server), Some(played)) => (server.name.clone().into(), Some(played.into())),
            (Some(server), None) => (server.name.clone().into(), of_code),
            (None, Some(played)) => (played.into(), of_code),
            (None, None) => (tr(cx, "together.guest"), of_code),
        };
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = foot::without_train(page::shares(size, true, foot::FOOT));
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(self.back(window, cx))
            .child(page::name_on_picture(title, facts, window, cx));
        let door = self.door(invitation, cx);
        let keeping = self.keeping(known.as_ref(), window, cx);
        let words = div()
            .flex()
            .flex_col()
            .gap(u(24.0))
            .max_w(u(640.0))
            .child(door)
            .child(div().prose().child(text(tr(cx, role_text(self.role)))))
            .child(keeping);
        let trains = scene.map(|scene| scene.trains).unwrap_or_default();
        let trains = self.trains("join.trains", trains, cx);
        let below = self.beside(invitation, words, trains, window, cx);
        page::told("together", shares, hero, None, below, &self.scroll)
    }

    /// What was found at the door, or the way to look there.
    fn door(&self, invitation: &str, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let language = look(cx).language;
        let look_there = |key: &'static str, cx: &mut Context<Self>| {
            button("look-at", Kind::Plain, None, tr(cx, key), cx)
                .on_click(cx.listener(|together, _, _, cx| together.look_at(cx)))
        };
        let column = div().flex().flex_col().items_start().gap(u(12.0));
        match self.seen.get(invitation) {
            None => column.child(
                wrap(12.0)
                    .child(look_there("join.look", cx))
                    .child(faint(tr(cx, "join.look.about"), cx)),
            ),
            Some(Load::Waiting) => {
                let thinks = self.asking.as_ref().is_some_and(|(_, _, thinks)| *thinks);
                let words = tr(cx, if thinks { "join.host_asked" } else { "join.looking" });
                column
                    .child(div().w_full().max_w(u(420.0)).child(bar(words, None, cx)))
                    .child(
                        button("stop-asking", Kind::Plain, None, tr(cx, "stop"), cx)
                            .on_click(cx.listener(|together, _, _, cx| together.stop_asking(cx))),
                    )
            }
            Some(Load::Failed(message)) => column
                .child(notice(Level::Fault, message.text(language).to_owned(), cx))
                .child(look_there("join.look.again", cx)),
            Some(Load::Ready((comparison, message))) => {
                let verdict = if comparison.same {
                    div()
                        .flex()
                        .items_center()
                        .gap(u(12.0))
                        .prose()
                        .child(lamp(p.clear, 1.0))
                        // what is played stands above already
                        .child(text(tr(cx, "join.same")))
                } else {
                    // what is missing says it best; the sentence stands in where nothing is
                    let missing = comparison.missing.join(", ");
                    let words = if missing.is_empty() {
                        message.text(language).to_owned()
                    } else {
                        trf(cx, "join.missing", &[("names", &missing)]).to_string()
                    };
                    notice(Level::Warning, words, cx)
                };
                let more = (comparison.count as usize).saturating_sub(comparison.differences.len());
                let differences = comparison.differences.iter().enumerate().map(|(place, line)| {
                    div()
                        .id(("difference", place))
                        .prose()
                        .child(text(line.text(language).to_owned()))
                });
                let differences: Vec<_> = differences.collect();
                let to_addons = (!comparison.missing.is_empty()).then(|| {
                    button("to-addons", Kind::Plain, None, tr(cx, "join.to_addons"), cx).on_click(
                        cx.listener(|together, _, _, cx| {
                            together.desk.update(cx, |desk, cx| desk.go(Screen::Addons, cx));
                        }),
                    )
                });
                let there = who_is_there(comparison, cx).map(|words| div().lead().child(text(words)));
                let build = trf(cx, "join.version", &[("version", &comparison.build)]);
                column
                    .children(there)
                    .child(verdict)
                    .children(differences)
                    .when(more > 0, |this| {
                        this.child(faint(trn(cx, "count.more", more), cx))
                    })
                    // of use only to whoever looks for the reason
                    .when(!comparison.same, |this| this.child(faint(build, cx)))
                    .child(
                        wrap(8.0)
                            .children(to_addons)
                            .child(look_there("join.look.again", cx)),
                    )
            }
        }
    }

    /// Keeping the invitation under a name, giving it another one, or taking it off the list.
    fn keeping(&self, known: Option<&Server>, window: &Window, cx: &mut Context<Self>) -> Div {
        let typed = self.fields.server.read(cx).value().trim().to_owned();
        let changed = known.is_none_or(|server| server.name != typed) && !typed.is_empty();
        let (id, words) = match known {
            Some(_) => ("rename-server", "servers.rename"),
            None => ("add-server", "servers.add"),
        };
        let keep = button(id, Kind::Plain, None, tr(cx, words), cx)
            .disabled(!changed)
            .on_click(cx.listener(|together, _, _, cx| together.keep(cx)));
        let remove = known.map(|server| {
            let server = server.clone();
            button("remove-server", Kind::Quiet, None, tr(cx, "servers.remove"), cx)
                .on_click(cx.listener(move |together, _, _, cx| together.ask_to_remove(&server, cx)))
        });
        wrap(8.0)
            .child(field("server-name", None, &self.fields.server, window, cx).w(u(260.0)))
            .child(keep)
            .children(remove)
    }
}
