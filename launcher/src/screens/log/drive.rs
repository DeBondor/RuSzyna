// SPDX-License-Identifier: MPL-2.0
//! One drive: the speed along its way, the stops, the mark and where its points went, what happened, and its report.

use std::rc::Rc;

use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, SharedString, Window, div};
use rsz_launcher_core::launcher::{DriveRow, RecordRequest, RecordResponse};
use rsz_launcher_core::profile::{DriveDetails, Program, ReportForm};
use rsz_launcher_core::text::Level;
use rsz_record::drive::station_name;

use super::chart::{self, Fault, Picture};
use super::{Log, Shown};
use crate::answer;
use crate::ask::ask_records;
use crate::desk::{Dialog, Screen};
use crate::format;
use crate::load::Load;
use crate::logic::log as logic;
use crate::logic::log::{FORMS, Made, StopLine, report_file};
use crate::logic::prose::station;
use crate::screens::together::{home, tell_written};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{select, switch};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::states::{bar, notice};
use crate::ui::{Kind, button, faint, heading, lamp, page, room, text, wrap};

/// So many lines of what happened are shown. The report has all of them.
const MOST_EVENTS: usize = 80;
/// With so much room beside the board the stops and the mark stand side by side.
const BESIDE: f32 = 760.0;
/// What a scrolled place keeps at its sides, with the room before the words.
const SIDES: f32 = 50.0;
/// The widest a table is, so that its two ends are read as one line.
const TABLE: f32 = 560.0;
/// The height of a line of a table.
const LINE: f32 = 28.0;

impl Log {
    /// Tells of a drive, a recording or the driver, and asks for all that is known of it.
    pub(super) fn open(&mut self, what: Shown, cx: &mut Context<Self>) {
        cx.notify();
        if self.shown == what && (what == Shown::Driver || self.reading.is_some()) {
            return self.show_sight(cx);
        }
        if let Some(reading) = self.reading.take() {
            reading.cancel();
        }
        self.side.set_offset(gpui_kit::Point::default());
        (self.details, self.chart, self.places) = (Load::Waiting, None, Vec::new());
        self.pointed = None;
        self.shown = what.clone();
        self.show_sight(cx);
        let request = match &what {
            Shown::Driver => return,
            Shown::Drive(id) => RecordRequest::Drive { id: id.clone() },
            Shown::Recording(name) => RecordRequest::Recording { name: name.clone() },
        };
        let backend = self.desk.read(cx).backend();
        self.reading = Some(ask_records(&backend, request, cx, move |log, result, cx| {
            // meanwhile another one may have been chosen
            if log.shown == what {
                log.details = answer!(result, RecordResponse::Drive(view) => view).into();
                if let Some(view) = log.details.ready() {
                    let of = &view.details.log;
                    log.chart = logic::chart(of.trace.points()).map(Rc::new);
                    log.places = logic::places(of);
                }
                if matches!(what, Shown::Recording(_)) {
                    log.show_sight(cx);
                }
                cx.notify();
            }
        }));
    }

    fn write_report(&mut self, scenery: &str, cx: &mut Context<Self>) {
        let (id, recording) = match self.shown.clone() {
            Shown::Drive(id) => (Some(id), None),
            Shown::Recording(name) => (None, Some(name)),
            Shown::Driver => return,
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

    /// What is told on the picture: the name, and in one line the day, the train, the way and the mark.
    fn words(&self, row: Option<&DriveRow>, cx: &Context<Self>) -> (SharedString, SharedString) {
        let language = look(cx).language;
        let details = self.details.ready().map(|view| &view.details);
        let Some(row) = row else {
            let Shown::Recording(name) = &self.shown else {
                return Default::default();
            };
            let file = self.recording(name);
            let scenery = file.map(|one| one.scenery.as_str()).unwrap_or_default();
            let mut facts: Vec<String> = file
                .map(|one| format::moment(&one.began, language))
                .into_iter()
                .collect();
            if let Some(details) = details {
                let log = &details.log;
                facts.push(log.vehicle_kind.to_uppercase());
                facts.push(
                    log.trains
                        .iter()
                        .map(|train| logic::train_name(train))
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                facts.push(format::kilometres(log.kilometres, language));
                facts.push(format::duration(log.duration.max(0.0) as u64));
                facts.extend(details.score.map(|score| self.mark(score, cx)));
            }
            facts.retain(|fact| !fact.is_empty());
            let stops = details.map(|details| &*details.log.stops).unwrap_or_default();
            let title = logic::between(stops.iter().map(|stop| &*stop.station))
                .unwrap_or_else(|| self.scenery(scenery, cx));
            return (title.into(), facts.join(" · ").into());
        };
        let drive = &row.drive;
        let board = self.desk.read(cx).board.ready();
        let title = logic::title(row, board.map(|board| &**board), language);
        let day = format::day(
            drive.began,
            format::now(),
            language,
            &tr(cx, "today"),
            &tr(cx, "yesterday"),
        );
        let mut facts = vec![day];
        facts.extend(drive.vehicle.as_ref().map(|vehicle| {
            // some have no series, but every one has a name
            if vehicle.series.is_empty() {
                vehicle.skin.clone().unwrap_or_else(|| vehicle.model.clone())
            } else {
                vehicle.series.clone()
            }
        }));
        facts.push(logic::train_name(&drive.train).to_owned());
        facts.extend(drive.kilometres.map(|way| format::kilometres(way, language)));
        facts.push(format::duration(drive.seconds));
        facts.extend(row.score.map(|score| self.mark(score, cx)));
        facts.extend(logic::mode(row).map(|key| tr(cx, key).to_string()));
        facts.retain(|fact| !fact.is_empty());
        (title.into(), facts.join(" · ").into())
    }

    /// The part beside the board, about a drive or a recording.
    pub(super) fn drive(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let row = match (&self.shown, self.profile.ready()) {
            (Shown::Drive(id), Some(profile)) => profile.drives.iter().find(|row| row.drive.id == *id),
            _ => None,
        }
        .cloned();
        let (title, facts) = self.words(row.as_ref(), cx);
        let hero = div()
            .flex()
            .flex_col()
            .items_start()
            .children(self.back(window, cx))
            .child(page::name_on_picture(title, Some(facts), window, cx));
        let name = match &self.shown {
            Shown::Drive(name) | Shown::Recording(name) => name.clone(),
            Shown::Driver => String::new(),
        };
        let here = if cx.reduce_motion() {
            1.0
        } else {
            appeared(SharedString::from(format!("told-{name}")), MOVE, window, cx)
        };
        let width = page::beside(window, cx) - SIDES;
        let below = div()
            .id("told")
            .flex()
            .flex_col()
            .gap(u(28.0))
            .opacity(here)
            .pb(u(24.0));
        let below = match &self.details {
            Load::Ready(view) => {
                let details = &view.details;
                let scenery = match &row {
                    Some(row) => row.drive.scenery.clone(),
                    None => details.log.scenery.clone(),
                };
                let stops = self.stops(details.log.stops.iter().map(logic::stop_line).collect(), cx);
                let mark = div()
                    .flex()
                    .flex_col()
                    .gap(u(28.0))
                    .min_w_0()
                    .child(self.points(details, cx))
                    .children(self.events(details, cx));
                let picture = self.speed(&name, details, width, window, cx);
                let two = width + SIDES >= BESIDE && stops.is_some();
                below
                    .when(!details.log.complete, |this| {
                        this.child(notice(Level::Note, tr(cx, "log.recording.cut"), cx))
                    })
                    .children(picture)
                    .map(|this| {
                        if two {
                            this.child(
                                div()
                                    .flex()
                                    .items_start()
                                    .gap(u(48.0))
                                    .children(stops.map(|stops| stops.flex_1().max_w(u(TABLE))))
                                    .child(mark.flex_1().max_w(u(TABLE))),
                            )
                        } else {
                            this.children(stops).child(mark)
                        }
                    })
                    .child(self.report(&scenery, cx))
            }
            Load::Waiting => {
                let words = if row.is_some() {
                    "log.details.reading"
                } else {
                    "log.recording.reading"
                };
                below.child(div().max_w(u(420.0)).child(bar(tr(cx, words), None, cx)))
            }
            Load::Failed(message) => match &row {
                // the older ones and those of the original have no more than their line
                Some(row) => below
                    .child(self.little(row, cx))
                    .children(self.mistakes(row, cx))
                    .children(
                        self.stops(known_stops(row), cx)
                            .map(|stops| stops.max_w(u(420.0))),
                    ),
                None => below.child(notice(
                    Level::Fault,
                    message.text(look(cx).language).to_owned(),
                    cx,
                )),
            },
        };
        let below = below.child(self.deeds(row.as_ref(), cx));
        let size = (room(window, cx), crate::ui::height(window, cx));
        let shares = page::shares(size, false, 0.0);
        page::told("drive-side", shares, hero, None, below, &self.side)
    }

    /// The speed along the way.
    fn speed(
        &self,
        name: &str,
        details: &DriveDetails,
        width: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let chart = self.chart.clone()?;
        let language = look(cx).language;
        let log = &details.log;
        let stops = log.stops.iter().zip(&self.places).filter_map(|(stop, km)| {
            let at = chart.along((*km)?);
            Some((at, station(&station_name(&stop.station))))
        });
        let faults = log
            .events
            .iter()
            .zip(&details.events)
            .filter(|(event, _)| event.km.is_finite())
            .map(|(event, told)| Fault {
                at: chart.along(event.km),
                grave: logic::is_grave(&event.what),
                words: told.text.text(language).to_owned().into(),
            });
        let speed = format::decimal(log.top_speed_kmh.into(), 0, language);
        let mut about = vec![trf(cx, "log.top_speed", &[("speed", &speed)]).to_string()];
        about.extend(log.energy_kwh.map(|energy| {
            let energy = format::with_unit(energy, 0, "kWh", language);
            trf(cx, "log.energy", &[("energy", &energy)]).to_string()
        }));
        let picture = Picture {
            name: name.to_owned().into(),
            stops: stops.collect(),
            faults: faults.collect(),
            pointed: self.pointed,
            about: about.join(" · ").into(),
            width,
            chart,
        };
        let this = cx.entity().downgrade();
        Some(chart::show(
            picture,
            &self.picture,
            move |at, _, cx| {
                let _gone = this.update(cx, |log, cx| log.point(at, cx));
            },
            window,
            cx,
        ))
    }

    fn point(&mut self, at: Option<f32>, cx: &mut Context<Self>) {
        if self.pointed != at {
            self.pointed = at;
            cx.notify();
        }
    }

    /// Why there is no more to tell.
    fn little(&self, row: &DriveRow, cx: &Context<Self>) -> Div {
        let key = if row.drive.program == Program::Classic {
            "log.classic.about"
        } else {
            "log.details.none"
        };
        div()
            .prose()
            .max_w(u(640.0))
            .text_color(ink(palette(cx).soft))
            .child(text(tr(cx, key)))
    }

    fn clean(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(u(12.0))
            .h(u(LINE))
            .control()
            .child(lamp(palette(cx).clear, 1.0))
            .child(text(tr(cx, "log.clean")))
    }

    /// The mistakes of a drive of which only the line is known.
    fn mistakes(&self, row: &DriveRow, cx: &Context<Self>) -> Option<Div> {
        let mistakes: Vec<_> = logic::mistakes(row)
            .into_iter()
            .enumerate()
            .map(|(place, (key, times))| {
                div()
                    .id(("mistake", place))
                    .control()
                    .child(text(trn(cx, key, times as usize)))
            })
            .collect();
        row.score?;
        let part = div().flex().flex_col().gap(u(8.0)).child(heading(tr(
            cx,
            if mistakes.is_empty() {
                "log.mark.clean"
            } else {
                "log.mark"
            },
        )));
        Some(if mistakes.is_empty() {
            part.child(self.clean(cx))
        } else {
            part.children(mistakes)
        })
    }

    /// The mark, and where its points went.
    fn points(&self, details: &DriveDetails, cx: &mut Context<Self>) -> Div {
        let look = look(cx);
        let lost = details.lost.iter().enumerate().map(|(place, lost)| {
            let points = format!("−{}", format::decimal(lost.points, 0, look.language));
            div()
                .id(("lost", place))
                .flex()
                .items_start()
                .gap(u(12.0))
                .min_h(u(LINE))
                .py(u(4.0))
                .child(div().flex_none().w(u(32.0)).data().strong().child(text(points)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .control()
                        .child(text(lost.rule.text(look.language).to_owned())),
                )
        });
        let lost: Vec<_> = lost.collect();
        let rules = button("rules", Kind::Quiet, None, tr(cx, "log.rules"), cx)
            .on_click(cx.listener(|log, _, _, cx| log.rules(cx)));
        let title = match details.score {
            Some(_) if lost.is_empty() => tr(cx, "log.mark.clean"),
            Some(_) => tr(cx, "log.mark"),
            None => tr(cx, "log.no_mark"),
        };
        let part = div().flex().flex_col().child(heading(title).pb(u(8.0)));
        let part = match details.score {
            None => part.child(faint(tr(cx, "log.too_short"), cx)),
            Some(_) if lost.is_empty() => part.child(self.clean(cx)),
            Some(_) => part.children(lost),
        };
        part.child(div().flex().ml(u(-10.0)).pt(u(4.0)).child(rules))
    }

    /// The stops, with the times by the timetable where they are known.
    fn stops(&self, stops: Vec<StopLine>, cx: &Context<Self>) -> Option<Div> {
        if stops.is_empty() {
            return None;
        }
        let p = palette(cx);
        let lines = stops.into_iter().enumerate().map(|(place, stop)| {
            let (words, colour) = match stop.made {
                Made::OnTime => (tr(cx, "log.stop.on_time"), p.soft),
                Made::Late(minutes) => {
                    let sign = if minutes > 0 { '+' } else { '−' };
                    (format!("{sign}{} min", minutes.abs()).into(), p.ink)
                }
                Made::Stopped => (tr(cx, "log.stop.made"), p.soft),
                Made::LeftEarly => (tr(cx, "log.stop.left_early"), p.stop),
                Made::Missed => (tr(cx, "log.stop.missed"), p.stop),
            };
            let late = matches!(stop.made, Made::Late(_));
            let time = |id: &'static str, time: Option<String>, colour| {
                div()
                    .id(id)
                    .flex_none()
                    .w(u(48.0))
                    .text_color(ink(colour))
                    .child(text(time.unwrap_or_default()))
            };
            let has_times = stop.planned.is_some() || stop.actual.is_some();
            div()
                .id(("stop", place))
                .flex()
                .items_center()
                .h(u(LINE))
                .data()
                .when(has_times, |this| {
                    this.child(time("planned", stop.planned, p.quiet)).child(time(
                        "actual",
                        stop.actual,
                        p.ink,
                    ))
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pr(u(12.0))
                        .truncate()
                        .child(text(station(&stop.station))),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(ink(colour))
                        .when(late, |this| this.strong())
                        .child(text(words)),
                )
        });
        let lines: Vec<_> = lines.collect();
        Some(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(heading(tr(cx, "log.stops")).pb(u(8.0)))
                .children(lines),
        )
    }

    /// What happened, in its order. Whoever points at a line sees its place in the picture.
    fn events(&self, details: &DriveDetails, cx: &mut Context<Self>) -> Option<Div> {
        if details.events.is_empty() {
            return None;
        }
        let look = look(cx);
        let p = look.palette;
        let shown = details.events.iter().take(MOST_EVENTS).enumerate();
        let lines: Vec<_> = shown
            .map(|(place, event)| {
                let time = logic::time_of_day(event.second_of_day).unwrap_or_default();
                let at = self.chart.as_ref().map(|chart| chart.along(event.km));
                div()
                    .id(("event", place))
                    .flex()
                    .items_start()
                    .min_h(u(LINE))
                    .py(u(4.0))
                    .on_hover(cx.listener(move |log, over: &bool, _, cx| {
                        log.point(at.filter(|_| *over), cx);
                    }))
                    .child(
                        div()
                            .flex_none()
                            .w(u(48.0))
                            .data()
                            .text_color(ink(p.soft))
                            .child(text(time)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .control()
                            .child(text(event.text.text(look.language).to_owned())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .pl(u(12.0))
                            .data()
                            .text_color(ink(p.soft))
                            .child(text(format::with_unit(event.km, 1, "km", look.language))),
                    )
            })
            .collect();
        let left = details.events.len().saturating_sub(MOST_EVENTS) + details.log.events_left_out as usize;
        Some(
            div()
                .flex()
                .flex_col()
                .child(heading(tr(cx, "log.events")).pb(u(8.0)))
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
    fn report(&self, scenery: &str, cx: &mut Context<Self>) -> Div {
        let (of_form, of_lines) = (cx.entity(), cx.entity());
        let forms: Vec<(ReportForm, SharedString)> =
            FORMS.iter().map(|(form, key, _)| (*form, tr(cx, key))).collect();
        let scenery = scenery.to_owned();
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(8.0))
            .child(heading(tr(cx, "log.report")).pb(u(4.0)))
            .child(
                wrap(8.0)
                    .child(div().w(u(232.0)).child(select(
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
                    )))
                    .child(
                        button("drive-report", Kind::Plain, None, tr(cx, "log.report.write"), cx)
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

    /// Driving it once more, and doing away with it.
    fn deeds(&self, row: Option<&DriveRow>, cx: &mut Context<Self>) -> Div {
        let board = self.desk.read(cx).board.ready().cloned();
        let duty = row
            .zip(board.as_ref())
            .and_then(|(row, board)| logic::duty_of(row, board))
            .map(|(place, _)| place);
        let again = duty.map(|place| {
            button("drive-again", Kind::Plain, None, tr(cx, "log.again"), cx).on_click(cx.listener(
                move |log, _, _, cx| {
                    log.desk.update(cx, |desk, cx| {
                        desk.take_duty(place, cx);
                        desk.go(Screen::Drive, cx);
                    });
                },
            ))
        });
        let file = match (&self.shown, row) {
            (Shown::Recording(name), _) => self.recording(name),
            (_, Some(row)) => (row.drive.recording.as_deref()).and_then(|name| self.recording(name)),
            _ => None,
        };
        let recording = file.map(|one| {
            let size = format::size(one.bytes, look(cx).language);
            let name = one.name.clone();
            button(
                "remove-recording",
                Kind::Grave,
                None,
                trf(cx, "log.recording.away", &[("size", &size)]),
                cx,
            )
            .on_click(cx.listener(move |log, _, _, cx| log.remove_recording(name.clone(), cx)))
        });
        let forget = row.map(|row| {
            let id = row.drive.id.clone();
            button("forget", Kind::Grave, None, tr(cx, "log.forget.yes"), cx)
                .on_click(cx.listener(move |log, _, _, cx| log.forget(Some(id.clone()), cx)))
        });
        wrap(8.0).children(again).children(recording).children(forget)
    }
}

/// The stops as the line of the log has them, without their times.
fn known_stops(row: &DriveRow) -> Vec<StopLine> {
    let stops = row.drive.stops.iter().map(|stop| StopLine {
        station: station_name(&stop.station),
        planned: None,
        actual: None,
        made: logic::late(stop.late.into()),
    });
    stops.collect()
}
