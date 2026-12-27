// SPDX-License-Identifier: MPL-2.0
//! One drive: what was driven, where the points went, the stops, what happened, and its report.

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, SharedString, div};
use rsz_launcher_core::date::Date;
use rsz_launcher_core::launcher::{DriveRow, ProfileView, RecordRequest, RecordResponse};
use rsz_launcher_core::profile::{DriveDetails, Program, ReportForm};
use rsz_launcher_core::text::Level;

use super::{Log, Shown, chart, scenery_name};
use crate::answer;
use crate::ask::ask_records;
use crate::assets::Icon;
use crate::desk::Dialog;
use crate::format;
use crate::load::Load;
use crate::logic::log as logic;
use crate::logic::log::{FORMS, Made, StopLine, report_file};
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{select, switch};
use crate::ui::old::MONO;
use crate::ui::old::{card, title};
use crate::ui::states::{bar, notice};
use crate::ui::{Kind, button, fact, faint, icon, scroll, text, wrap};

/// So many lines of what happened are shown. The report has all of them.
const MOST_EVENTS: usize = 80;

impl Log {
    /// Shows a drive or a recording, and asks for all that is known of it.
    pub(super) fn open(&mut self, what: Shown, cx: &mut Context<Self>) {
        if self.shown.as_ref() == Some(&what) {
            return;
        }
        self.shut(cx);
        self.side.set_offset(gpui_kit::Point::default());
        let request = match &what {
            Shown::Drive(id) => RecordRequest::Drive { id: id.clone() },
            Shown::Recording(name) => RecordRequest::Recording { name: name.clone() },
        };
        self.shown = Some(what.clone());
        let backend = self.desk.read(cx).backend();
        self.reading = Some(ask_records(&backend, request, cx, move |log, result, cx| {
            // meanwhile another one may have been chosen
            if log.shown.as_ref() == Some(&what) {
                log.details = answer!(result, RecordResponse::Drive(view) => view).into();
                cx.notify();
            }
        }));
    }

    /// Shows neither.
    pub(super) fn shut(&mut self, cx: &mut Context<Self>) {
        if let Some(reading) = self.reading.take() {
            reading.cancel();
        }
        (self.shown, self.details) = (None, Load::Waiting);
        cx.notify();
    }

    fn write_report(&mut self, scenery: &str, cx: &mut Context<Self>) {
        let (id, recording) = match self.shown.clone() {
            Some(Shown::Drive(id)) => (Some(id), None),
            Some(Shown::Recording(name)) => (None, Some(name)),
            None => return,
        };
        let (form, signature_lines) = (self.form, self.signatures);
        let asked = cx.prompt_for_new_path(&home(), Some(&report_file(scenery, form)));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let request = RecordRequest::DriveReport {
                id,
                recording,
                to,
                form,
                signature_lines,
            };
            let _gone = this.update(cx, |this, cx| {
                let backend = this.desk.read(cx).backend();
                ask_records(&backend, request, cx, |this, result, cx| {
                    tell_written(
                        &this.desk,
                        answer!(result, RecordResponse::File(file) => file),
                        cx,
                    );
                });
            });
        })
        .detach();
    }

    fn rules(&mut self, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        ask_records(&backend, RecordRequest::Rules {}, cx, |log, result, cx| {
            let language = look(cx).language;
            log.desk.update(cx, |desk, cx| {
                match answer!(result, RecordResponse::Rules(rules) => rules) {
                    Ok(rules) => {
                        let lines: Vec<_> = rules.iter().map(|rule| rule.text(language)).collect();
                        let dialog = Dialog::Read {
                            title: tr(cx, "log.rules"),
                            text: lines.join("\n").into(),
                            file: None,
                        };
                        desk.show(dialog, cx);
                    }
                    Err(message) => desk.tell_failure(&message, cx),
                }
            });
        });
    }

    /// The side: what is chosen, with a way back when it has the whole place.
    pub(super) fn side(&self, profile: &ProfileView, whole: bool, cx: &mut Context<Self>) -> Option<Div> {
        let back = whole.then(|| {
            let words = match self.shown {
                Some(Shown::Recording(_)) => "log.recordings.back",
                _ => "log.back",
            };
            div().flex().child(
                button("back", Kind::Quiet, Some(Icon::Left), tr(cx, words), cx)
                    .on_click(cx.listener(|log, _, _, cx| log.shut(cx))),
            )
        });
        let content = match self.shown.as_ref()? {
            Shown::Drive(id) => {
                let row = profile.drives.iter().find(|row| row.drive.id == *id)?;
                self.drive(row, cx)
            }
            Shown::Recording(name) => self.recording(name, cx),
        };
        let all = div().flex().flex_col().gap(u(10.0)).children(back).child(content);
        Some(
            card(cx)
                .size_full()
                .child(scroll("drive-side", &self.side, all.p(u(10.0)))),
        )
    }

    fn drive(&self, row: &DriveRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let drive = &row.drive;
        let id = drive.id.clone();
        let vehicle = drive.vehicle.as_ref().map(|vehicle| {
            let skin = vehicle.skin.as_deref().unwrap_or(&vehicle.model);
            if vehicle.series.is_empty() {
                skin.to_owned()
            } else {
                format!("{} · {skin}", vehicle.series)
            }
        });
        let mut facts = vec![
            fact(
                tr(cx, "log.day"),
                format::date(Date::of(drive.began), language),
                cx,
            ),
            fact(tr(cx, "log.time"), format::duration(drive.seconds), cx),
        ];
        facts.extend(
            drive
                .kilometres
                .map(|way| fact(tr(cx, "log.distance"), format::kilometres(way, language), cx)),
        );
        facts.extend(
            row.score
                .map(|score| fact(tr(cx, "log.score"), format::decimal(score, 0, language), cx)),
        );
        let details = self.details.ready().map(|view| &view.details);
        facts.extend(
            details
                .map(|details| self.further(details, cx))
                .unwrap_or_default(),
        );
        let classic = drive.program == Program::Classic;
        let known: Vec<StopLine> = drive
            .stops
            .iter()
            .map(|stop| StopLine {
                station: stop.station.clone(),
                planned: None,
                actual: None,
                made: logic::late(stop.late.into()),
            })
            .collect();
        let frame = div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(scenery_name(&drive.scenery), cx))
            .when(!drive.train.is_empty(), |this| {
                this.child(faint(drive.train.clone(), cx))
            })
            .children(vehicle.map(|vehicle| faint(vehicle, cx)))
            .child(wrap(24.0).children(facts))
            .when(classic, |this| this.child(faint(tr(cx, "log.classic.about"), cx)));
        let frame = match (&self.details, details) {
            (Load::Ready(_), Some(details)) => frame
                .children(self.picture(details, cx))
                .child(self.points(details, cx))
                .children(self.stops(details.log.stops.iter().map(logic::stop_line).collect(), cx))
                .children(self.events(details, cx))
                .child(self.report(&drive.scenery, cx)),
            // the older ones and those of the original have no more than their line
            _ => frame
                .children(self.mistakes(row, cx))
                .children(self.stops(known, cx))
                .when(self.details.is_waiting(), |this| {
                    this.child(bar(tr(cx, "log.details.reading"), None, cx))
                })
                .when(!self.details.is_waiting() && !classic, |this| {
                    this.child(faint(tr(cx, "log.details.none"), cx))
                }),
        };
        frame.child(
            div().flex().child(
                button(
                    "forget",
                    Kind::Grave,
                    Some(Icon::Bin),
                    tr(cx, "log.forget.yes"),
                    cx,
                )
                .on_click(cx.listener(move |log, _, _, cx| log.forget(Some(id.clone()), cx))),
            ),
        )
    }

    /// The numbers only the black box knows.
    pub(super) fn further(&self, details: &DriveDetails, cx: &Context<Self>) -> Vec<gpui_kit::Stateful<Div>> {
        let language = look(cx).language;
        let log = &details.log;
        let speed = |speed: f32| format::with_unit(speed.into(), 0, "km/h", language);
        let mut facts = vec![fact(tr(cx, "log.top_speed"), speed(log.top_speed_kmh), cx)];
        facts.extend(log.energy_kwh.map(|energy| {
            fact(
                tr(cx, "log.energy"),
                format::with_unit(energy, 0, "kWh", language),
                cx,
            )
        }));
        facts
    }

    /// The speed along the way.
    pub(super) fn picture(&self, details: &DriveDetails, cx: &Context<Self>) -> Option<Div> {
        logic::chart(details.log.trace.points()).map(|drawn| chart::show(drawn, cx))
    }

    fn clean(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(icon(Icon::Check, 18.0).text_color(ink(palette(cx).clear)))
            .child(text(tr(cx, "log.clean")))
    }

    /// The mistakes of a drive of which only the line is known.
    fn mistakes(&self, row: &DriveRow, cx: &Context<Self>) -> Option<Div> {
        let mistakes: Vec<_> = logic::mistakes(row)
            .into_iter()
            .enumerate()
            .map(|(place, (key, times))| {
                let words = trn(cx, key, times as usize);
                div()
                    .id(("mistake", place))
                    .child(notice(Level::Warning, words, cx))
            })
            .collect();
        if mistakes.is_empty() {
            // the original tells nothing of how one drove
            return row.score.map(|_| self.clean(cx));
        }
        let part = div().flex().flex_col().gap(u(8.0));
        Some(part.child(title(tr(cx, "log.mistakes"), cx)).children(mistakes))
    }

    /// Where the points of the mark went.
    pub(super) fn points(&self, details: &DriveDetails, cx: &mut Context<Self>) -> Div {
        let look = look(cx);
        let lost = details.lost.iter().enumerate().map(|(place, lost)| {
            let points = format!("−{}", format::decimal(lost.points, 1, look.language));
            line(
                ("lost", place),
                lost.rule.text(look.language).to_owned(),
                points,
                cx,
            )
        });
        let lost: Vec<_> = lost.collect();
        let rules = button("rules", Kind::Quiet, Some(Icon::Help), tr(cx, "log.rules"), cx)
            .on_click(cx.listener(|log, _, _, cx| log.rules(cx)));
        let part = div().flex().flex_col().gap(u(4.0)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(u(10.0))
                .child(title(tr(cx, "log.lost"), cx).flex_1())
                .child(rules),
        );
        match details.score {
            None => part.child(faint(tr(cx, "log.too_short"), cx)),
            Some(_) if lost.is_empty() => part.child(self.clean(cx)),
            Some(_) => part.children(lost),
        }
    }

    /// The stops, with the times by the timetable where they are known.
    pub(super) fn stops(&self, stops: Vec<StopLine>, cx: &Context<Self>) -> Option<Div> {
        if stops.is_empty() {
            return None;
        }
        let p = palette(cx);
        let lines = stops.into_iter().enumerate().map(|(place, stop)| {
            let (words, colour) = match stop.made {
                Made::OnTime => (tr(cx, "log.stop.on_time"), p.clear),
                Made::Late(minutes) => {
                    let sign = if minutes > 0 { '+' } else { '−' };
                    let words = format!("{sign}{} min", minutes.abs());
                    (words.into(), if minutes > 0 { p.caution } else { p.ink })
                }
                Made::Stopped => (tr(cx, "log.stop.made"), p.ink),
                Made::LeftEarly => (tr(cx, "log.stop.left_early"), p.stop),
                Made::Missed => (tr(cx, "log.stop.missed"), p.stop),
            };
            let time = |time: Option<String>, colour| {
                div()
                    .flex_none()
                    .w(u(42.0))
                    .text_color(ink(colour))
                    .child(text(time.unwrap_or_else(|| "–".to_owned())))
            };
            let has_times = stop.planned.is_some() || stop.actual.is_some();
            div()
                .id(("stop", place))
                .flex()
                .items_center()
                .gap(u(10.0))
                .py(u(3.0))
                .border_b_1()
                .border_color(ink(p.line))
                .text_size(u(14.5))
                .line_height(u(20.0))
                .child(div().flex_1().min_w_0().truncate().child(text(stop.station)))
                .when(has_times, |this| {
                    this.child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(u(6.0))
                            .font_family(MONO)
                            .child(time(stop.planned, p.soft))
                            .child(time(stop.actual, p.ink)),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .min_w(u(72.0))
                        .text_right()
                        .text_color(ink(colour))
                        .child(text(words)),
                )
        });
        let lines: Vec<_> = lines.collect();
        let part = div().flex().flex_col().gap(u(4.0));
        Some(part.child(title(tr(cx, "log.stops"), cx)).children(lines))
    }

    /// What happened, in its order.
    pub(super) fn events(&self, details: &DriveDetails, cx: &Context<Self>) -> Option<Div> {
        if details.events.is_empty() {
            return None;
        }
        let look = look(cx);
        let p = look.palette;
        let lines = details
            .events
            .iter()
            .take(MOST_EVENTS)
            .enumerate()
            .map(|(place, event)| {
                let time = logic::time_of_day(event.second_of_day).unwrap_or_default();
                div()
                    .id(("event", place))
                    .flex()
                    .gap(u(10.0))
                    .py(u(3.0))
                    .border_b_1()
                    .border_color(ink(p.line))
                    .text_size(u(14.5))
                    .line_height(u(20.0))
                    .child(div().flex_none().w(u(42.0)).font_family(MONO).child(text(time)))
                    .child(
                        div()
                            .flex_none()
                            .w(u(66.0))
                            .text_right()
                            .text_color(ink(p.soft))
                            .child(text(format::kilometres(event.km, look.language))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(text(event.text.text(look.language).to_owned())),
                    )
            });
        let lines: Vec<_> = lines.collect();
        let left = details.events.len().saturating_sub(MOST_EVENTS) + details.log.events_left_out as usize;
        let part = div().flex().flex_col().gap(u(4.0));
        Some(
            part.child(title(tr(cx, "log.events"), cx))
                .children(lines)
                .when(left > 0, |this| {
                    this.child(faint(
                        trf(cx, "log.events.more", &[("count", &left.to_string())]),
                        cx,
                    ))
                }),
        )
    }

    /// Writing the report.
    pub(super) fn report(&self, scenery: &str, cx: &mut Context<Self>) -> Div {
        let (of_form, of_lines) = (cx.entity(), cx.entity());
        let forms: Vec<(ReportForm, SharedString)> =
            FORMS.iter().map(|(form, key, _)| (*form, tr(cx, key))).collect();
        let scenery = scenery.to_owned();
        div()
            .flex()
            .flex_col()
            .gap(u(8.0))
            .child(title(tr(cx, "log.report"), cx))
            .child(faint(tr(cx, "log.report.about"), cx))
            .child(
                wrap(8.0)
                    .child(select(
                        "report-form",
                        tr(cx, "log.report"),
                        forms,
                        &self.form,
                        move |form, _, cx| {
                            of_form.update(cx, |log, cx| {
                                log.form = *form;
                                cx.notify();
                            });
                        },
                        cx,
                    ))
                    .child(
                        button(
                            "drive-report",
                            Kind::Plain,
                            Some(Icon::Document),
                            tr(cx, "log.report.write"),
                            cx,
                        )
                        .on_click(cx.listener(move |log, _, _, cx| log.write_report(&scenery, cx))),
                    ),
            )
            .when(self.form == ReportForm::Page, |this| {
                this.child(switch(
                    "signatures",
                    tr(cx, "log.report.signatures"),
                    self.signatures,
                    move |on, _, cx| {
                        of_lines.update(cx, |log, cx| {
                            log.signatures = on;
                            cx.notify();
                        });
                    },
                    cx,
                ))
            })
    }
}

/// A line of a form: a name, and a value at its end.
fn line(
    id: (&'static str, usize),
    name: String,
    value: String,
    cx: &Context<Log>,
) -> gpui_kit::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .justify_between()
        .gap(u(10.0))
        .py(u(3.0))
        .border_b_1()
        .border_color(ink(palette(cx).line))
        .text_size(u(14.5))
        .line_height(u(20.0))
        .child(div().flex_1().min_w_0().child(text(name)))
        .child(div().flex_none().font_family(MONO).child(text(value)))
}
