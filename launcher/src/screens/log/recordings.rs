// SPDX-License-Identifier: MPL-2.0
//! The recordings of the black box. One which belongs to a drive is told of with it; here is what becomes of all of them.

use gpui_kit::Context;
use gpui_kit::Div;
use gpui_kit::div;
use gpui_kit::prelude::*;
use rsz_launcher_core::launcher::{RecordRequest, RecordResponse};
use rsz_launcher_core::recordings::RecordingFile;
use rsz_launcher_core::text::Level;

use super::Log;
use crate::answer;
use crate::ask::ask_records;
use crate::format;
use crate::load::Load;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::states::{bar, notice};
use crate::ui::{Kind, button, heading, text};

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
                    log.recordings = Load::Ready(view);
                    log.sort_out();
                    if log.profile.ready().is_some() {
                        log.keep_shown(false, cx);
                    }
                }
                Err(message) if log.recordings.ready().is_some() => {
                    log.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                }
                Err(message) => log.recordings = Load::Failed(message),
            }
            cx.notify();
        });
    }

    /// Removes a recording after a question.
    pub(super) fn remove_recording(&mut self, name: String, cx: &mut Context<Self>) {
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

    /// A recording which is still there, by the name of its file.
    pub(super) fn recording(&self, name: &str) -> Option<&RecordingFile> {
        let view = self.recordings.ready()?;
        view.recordings.iter().find(|one| one.name == name)
    }

    /// What the black box keeps, how much room it takes, and the way to less.
    pub(super) fn black_box(&self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let part = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(heading(tr(cx, "log.box")));
        let view = match &self.recordings {
            Load::Waiting => return part.child(bar(tr(cx, "log.recordings.reading"), None, cx)),
            Load::Failed(message) => {
                let words = message.text(language).to_owned();
                let again = button("recordings-again", Kind::Plain, None, tr(cx, "again"), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.ask_recordings(cx)));
                return part.child(notice(Level::Fault, words, cx)).child(again);
            }
            Load::Ready(view) => view,
        };
        let words = if view.recordings.is_empty() {
            tr(cx, "log.recordings.about")
        } else {
            trf(
                cx,
                "log.recordings.room",
                &[
                    ("count", &trn(cx, "count.recordings", view.recordings.len())),
                    ("size", &format::size(view.bytes, language)),
                    ("most", &view.most.to_string()),
                    ("most_size", &format::size(view.most_bytes, language)),
                ],
            )
        };
        let too_much = view.recordings.len() > view.most || view.bytes > view.most_bytes;
        part.child(div().prose().text_color(ink(palette(cx).soft)).child(text(words)))
            .when(!view.enabled, |this| {
                this.child(notice(Level::Note, tr(cx, "log.recordings.off"), cx))
            })
            .when(too_much, |this| {
                this.child(
                    button("prune", Kind::Plain, None, tr(cx, "log.recordings.prune"), cx).on_click(
                        cx.listener(|log, _, _, cx| {
                            log.send_recordings(RecordRequest::PruneRecordings {}, cx)
                        }),
                    ),
                )
            })
    }
}
