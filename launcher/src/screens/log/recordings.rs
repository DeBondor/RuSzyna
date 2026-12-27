// SPDX-License-Identifier: MPL-2.0
//! The recordings of the black box: which there are, how much room they take, and what the player did in one of them.

use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, FontWeight, div};
use rsz_launcher_core::launcher::{RecordRequest, RecordResponse};
use rsz_launcher_core::text::Level;

use super::{Log, Shown, scenery_name};
use crate::answer;
use crate::ask::ask_records;
use crate::assets::Icon;
use crate::format;
use crate::load::Load;
use crate::logic::log as logic;
use crate::text::{tr, trf, trn};
use crate::theme::{look, u};
use crate::ui::old::MONO;
use crate::ui::old::title;
use crate::ui::rows::Rows;
use crate::ui::states::{bar, empty, failed, notice, waiting};
use crate::ui::{Kind, any, button, fact, faint, text, wrap};

impl Log {
    /// Asks which recordings there are.
    pub(super) fn ask_recordings(&mut self, cx: &mut Context<Self>) {
        self.send_recordings(RecordRequest::Recordings {}, cx);
    }

    fn send_recordings(&mut self, request: RecordRequest, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        ask_records(&backend, request, cx, |log, result, cx| {
            match answer!(result, RecordResponse::Recordings(view) => view) {
                Ok(view) => {
                    if let Some(Shown::Recording(name)) = &log.shown
                        && !view.recordings.iter().any(|one| one.name == *name)
                    {
                        log.shut(cx);
                    }
                    log.recordings = Load::Ready(view);
                }
                Err(message) if log.recordings.ready().is_some() => {
                    log.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                }
                Err(message) => log.recordings = Load::Failed(message),
            }
            cx.notify();
        });
    }

    fn remove_recording(&mut self, name: String, cx: &mut Context<Self>) {
        let words = (
            tr(cx, "log.recording.remove"),
            tr(cx, "log.recording.remove.body"),
            tr(cx, "log.recording.remove.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let request = RecordRequest::RemoveRecording { name: name.clone() };
                    let _gone = this.update(cx, |log, cx| log.send_recordings(request, cx));
                },
                cx,
            );
        });
    }

    fn file(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let of = self.recordings.ready();
        let Some(one) = of.and_then(|view| view.recordings.get(place)) else {
            return any(div());
        };
        let known = if one.drive.is_some() {
            "log.recording.known"
        } else {
            "log.recording.alone"
        };
        any(div()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(54.0))
            .px(u(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .font_weight(FontWeight::BOLD)
                            .truncate()
                            .child(text(one.scenery.clone())),
                    )
                    .child(
                        faint(
                            format!("{} · {}", format::moment(&one.began, language), tr(cx, known)),
                            cx,
                        )
                        .truncate(),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(MONO)
                    .text_size(u(14.5))
                    .child(text(format::size(one.bytes, language))),
            ))
    }

    /// The list of them.
    pub(super) fn recorded(&self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let frame = div().flex().flex_col().size_full();
        let view = match &self.recordings {
            Load::Waiting => return frame.child(waiting(tr(cx, "log.recordings.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.ask_recordings(cx)));
                return frame.child(failed(message, Some(again), cx));
            }
            Load::Ready(view) => view,
        };
        let off = (!view.enabled).then(|| notice(Level::Note, tr(cx, "log.recordings.off"), cx));
        if view.recordings.is_empty() {
            return frame
                .children(off.map(|off| div().p(u(10.0)).child(off)))
                .child(empty(
                    tr(cx, "log.recordings.empty"),
                    tr(cx, "log.recordings.about"),
                    None,
                    cx,
                ));
        }
        let too_much = view.recordings.len() > view.most || view.bytes > view.most_bytes;
        let words = trf(
            cx,
            "log.recordings.room",
            &[
                ("count", &trn(cx, "count.recordings", view.recordings.len())),
                ("size", &format::size(view.bytes, language)),
                ("most", &view.most.to_string()),
                ("most_size", &format::size(view.most_bytes, language)),
            ],
        );
        let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
        let pick = |log: &gpui_kit::Entity<Self>, place: usize, cx: &mut gpui_kit::App| {
            log.update(cx, |log, cx| {
                let of = log.recordings.ready();
                if let Some(one) = of.and_then(|view| view.recordings.get(place)) {
                    log.open(Shown::Recording(one.name.clone()), cx);
                }
            });
        };
        let rows = Rows {
            id: "recordings",
            label: tr(cx, "log.recordings"),
            count: view.recordings.len(),
            chosen: match &self.shown {
                Some(Shown::Recording(name)) => view.recordings.iter().position(|one| one.name == *name),
                _ => None,
            },
            heading: None,
        };
        let rows = rows.show(
            &self.files.0,
            &self.files.1,
            move |place, _, cx| of_row.update(cx, |log, cx| log.file(place, cx)),
            move |place, _, cx| pick(&of_pick, place, cx),
            move |place, _, cx| pick(&of_open, place, cx),
            cx,
        );
        let head = div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(u(6.0))
            .p(u(10.0))
            .child(faint(tr(cx, "log.recordings.about"), cx))
            .child(faint(words, cx))
            .children(off)
            .when(too_much, |this| {
                this.child(
                    div().flex().child(
                        button(
                            "prune",
                            Kind::Plain,
                            Some(Icon::Bin),
                            tr(cx, "log.recordings.prune"),
                            cx,
                        )
                        .on_click(cx.listener(|log, _, _, cx| {
                            log.send_recordings(RecordRequest::PruneRecordings {}, cx);
                        })),
                    ),
                )
            });
        frame
            .child(head)
            .child(div().flex().flex_col().flex_1().min_h_0().child(rows))
    }

    /// What the player did in a recording.
    pub(super) fn recording(&self, name: &str, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let of = self.recordings.ready();
        let file = of.and_then(|view| view.recordings.iter().find(|one| one.name == name));
        let (scenery, began) = file
            .map(|one| (one.scenery.clone(), one.began.clone()))
            .unwrap_or_default();
        let frame = div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(scenery_name(&scenery), cx))
            .child(faint(format::moment(&began, language), cx));
        let frame = match &self.details {
            Load::Waiting => frame.child(bar(tr(cx, "log.recording.reading"), None, cx)),
            Load::Failed(message) => frame.child(notice(Level::Fault, message.text(language).to_owned(), cx)),
            Load::Ready(view) => {
                let (details, log) = (&view.details, &view.details.log);
                let what: Vec<_> = [&log.trains.join(", "), &log.vehicle_kind, &log.vehicle]
                    .into_iter()
                    .filter(|part| !part.is_empty())
                    .cloned()
                    .collect();
                let mut facts = vec![
                    fact(
                        tr(cx, "log.time"),
                        format::duration(log.duration.max(0.0) as u64),
                        cx,
                    ),
                    fact(
                        tr(cx, "log.distance"),
                        format::kilometres(log.kilometres, language),
                        cx,
                    ),
                ];
                facts.extend(
                    details
                        .score
                        .map(|score| fact(tr(cx, "log.score"), format::decimal(score, 0, language), cx)),
                );
                facts.extend(self.further(details, cx));
                frame
                    .when(!what.is_empty(), |this| this.child(faint(what.join(" · "), cx)))
                    .child(wrap(24.0).children(facts))
                    .when(!log.complete, |this| {
                        this.child(notice(Level::Note, tr(cx, "log.recording.cut"), cx))
                    })
                    .children(self.picture(details, cx))
                    .child(self.points(details, cx))
                    .children(self.stops(log.stops.iter().map(logic::stop_line).collect(), cx))
                    .children(self.events(details, cx))
                    .child(self.report(&scenery, cx))
            }
        };
        let name = name.to_owned();
        frame.child(
            div().flex().child(
                button(
                    "remove-recording",
                    Kind::Grave,
                    Some(Icon::Bin),
                    tr(cx, "log.recording.remove.yes"),
                    cx,
                )
                .on_click(cx.listener(move |log, _, _, cx| log.remove_recording(name.clone(), cx))),
            ),
        )
    }
}
