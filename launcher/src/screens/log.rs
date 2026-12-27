// SPDX-License-Identifier: MPL-2.0
//! The driver's log. On the left the drives by their months, with the driver over them; beside them the chosen drive with the speed along its
//! way, or the driver: which vehicles and lines they know, and what becomes of the log.

mod chart;
mod drive;
mod driver;
mod recordings;

use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, ObjectFit, PathPromptOptions, ScrollHandle,
    SharedString, Subscription, UniformListScrollHandle, Window, div, img,
};
use rsz_launcher_core::launcher::{Cancel, DriveView, ProfileView, Request, Response};
use rsz_launcher_core::profile::{ExportFormat, ReportForm};
use rsz_launcher_core::recordings::RecordingsView;
use rsz_launcher_core::text::Language;
use rsz_launcher_core::train::Car;

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::Load;
use crate::logic::log::{self as logic, Row};
use crate::screens::together::{home, tell_written};
use crate::stage::Sight;
use crate::stage::photograph::Place;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::input::{field_state, name};
use crate::ui::letters::Letters as _;
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, waiting};
use crate::ui::{Kind, any, button, icon, page, ring, silent, text};

/// Where the picture of this page is, in a window of this size.
pub fn picture(size: (f32, f32)) -> Place {
    page::picture(size, false, 0.0)
}

/// What is told of beside the board.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    /// The driver.
    Driver,
    /// A drive of the log, by its id.
    Drive(String),
    /// A recording the log knows nothing of, by the name of its file.
    Recording(String),
}

/// The driver's log.
pub struct Log {
    desk: Entity<Desk>,
    profile: Load<Box<ProfileView>>,
    name: Entity<InputState>,
    rows: Rc<Vec<Row>>,
    shown: Shown,
    /// With little room the board gives way to what was chosen.
    looking: bool,
    /// What is known of the drive.
    details: Load<Box<DriveView>>,
    /// The picture of its speed, and where on it the stops are.
    chart: Option<Rc<logic::Chart>>,
    places: Vec<Option<f64>>,
    /// The place of the picture which is read.
    pointed: Option<f32>,
    /// Stops the reading of a long recording nobody waits for any more.
    reading: Option<Cancel>,
    recordings: Load<RecordingsView>,
    form: ReportForm,
    signatures: bool,
    with_name: bool,
    /// All vehicles and lines are listed, not only the best known.
    all_known: bool,
    list: (FocusHandle, UniformListScrollHandle),
    picture: FocusHandle,
    side: ScrollHandle,
    language: Language,
    _watching: Vec<Subscription>,
}

impl Log {
    /// Asks for the log.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let name = field_state(tr(cx, "log.name"), "", window, cx);
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe_in(&desk, window, |log, _, news, window, cx| match news {
                News::DriveEnded => {
                    log.load(window, cx);
                    log.ask_recordings(cx);
                }
                // the picture may have been that of another page, and the names of the lines come with the board
                News::Went(Screen::Log) | News::BoardChanged => log.show_sight(cx),
                _ => {}
            }),
            // Enter and leaving the field keep the name
            cx.subscribe_in(&name, window, |log, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                    log.set_name(window, cx);
                }
            }),
        ];
        let mut log = Self {
            desk,
            profile: Load::Waiting,
            name,
            rows: Rc::default(),
            shown: Shown::Driver,
            looking: false,
            details: Load::Waiting,
            chart: None,
            places: Vec::new(),
            pointed: None,
            reading: None,
            recordings: Load::Waiting,
            form: ReportForm::Page,
            signatures: false,
            with_name: true,
            all_known: false,
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            picture: cx.focus_handle(),
            side: ScrollHandle::new(),
            language: look(cx).language,
            _watching: watching,
        };
        log.name_fields(window, cx);
        log.load(window, cx);
        log.ask_recordings(cx);
        log
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        let (label, words) = (tr(cx, "log.name"), tr(cx, "log.name.words"));
        self.name.update(cx, |state, cx| {
            name(state, label);
            state.set_placeholder(words, window, cx);
        });
    }

    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.send(Request::Profile {}, window, cx);
    }

    fn send(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        let handle = window.window_handle();
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |log, result, cx| {
                match answer!(result, Response::Profile(profile) => profile) {
                    Ok(profile) => {
                        let name = profile.player.name.clone();
                        let known = log.profile.ready().map(|profile| profile.player.name.clone());
                        let first = known.is_none();
                        log.profile = Load::Ready(profile);
                        log.sort_out();
                        log.keep_shown(first, cx);
                        // what the player is typing isn't taken from under their hands
                        if known.as_ref() != Some(&name) {
                            let field = log.name.clone();
                            cx.defer(move |cx| {
                                let _gone = handle.update(cx, |_, window, cx| {
                                    field.update(cx, |state, cx| state.set_value(name, window, cx));
                                });
                            });
                            log.desk.update(cx, |desk, cx| desk.ask_state(cx));
                        }
                    }
                    Err(message) if log.profile.ready().is_some() => {
                        log.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                    }
                    Err(message) => log.profile = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    fn sort_out(&mut self) {
        let drives = self.profile.ready().map_or(&[][..], |profile| &profile.drives);
        let recordings = self.recordings.ready().map_or(&[][..], |view| &view.recordings);
        self.rows = Rc::new(logic::rows(drives, recordings));
    }

    /// What a row stands for.
    fn of_row(&self, place: usize) -> Option<Shown> {
        match self.rows.get(place)? {
            Row::Month(..) => None,
            Row::Drive(place) => {
                let row = self.profile.ready()?.drives.get(*place)?;
                Some(Shown::Drive(row.drive.id.clone()))
            }
            Row::Recording(place) => {
                let one = self.recordings.ready()?.recordings.get(*place)?;
                Some(Shown::Recording(one.name.clone()))
            }
        }
    }

    /// Goes to the newest drive when nothing was chosen yet, or when what was shown is gone.
    fn keep_shown(&mut self, first: bool, cx: &mut Context<Self>) {
        let is_there = match &self.shown {
            Shown::Driver => !first,
            shown => (0..self.rows.len()).any(|place| self.of_row(place).as_ref() == Some(shown)),
        };
        if !is_there {
            let newest = (0..self.rows.len()).find_map(|place| self.of_row(place));
            self.looking = false;
            self.open(newest.unwrap_or(Shown::Driver), cx);
        }
    }

    /// Shows the picture which goes with what is told.
    fn show_sight(&self, cx: &mut Context<Self>) {
        let desk = self.desk.read(cx);
        let (Some(profile), Screen::Log) = (self.profile.ready(), desk.screen) else {
            return;
        };
        let (stage, width) = (desk.stage.clone(), desk.width);
        let drives = &profile.drives;
        let row = match &self.shown {
            Shown::Drive(id) => drives.iter().find(|row| row.drive.id == *id),
            // the driver before the vehicle they know best
            Shown::Driver => profile.statistics.series.first().and_then(|series| {
                let of = |row: &&_| -> bool {
                    let row: &rsz_launcher_core::launcher::DriveRow = row;
                    let vehicle = row.drive.vehicle.as_ref();
                    vehicle.is_some_and(|vehicle| vehicle.series == series.name)
                };
                drives.iter().find(of)
            }),
            Shown::Recording(_) => None,
        };
        let board = desk.board.ready().cloned();
        let duty = row
            .zip(board.as_ref())
            .and_then(|(row, board)| logic::duty_of(row, board));
        if let Some((_, entry)) = duty {
            return stage.show_photo(entry.sight(), width, cx);
        }
        let log = self.details.ready().map(|view| &view.details.log);
        let (car, series, stops, seed) = match (row, log) {
            (Some(row), _) => {
                let vehicle = row.drive.vehicle.clone().unwrap_or_default();
                let car = Car {
                    folder: vehicle.folder,
                    model: vehicle.model,
                    skin: vehicle.skin,
                    ..Car::default()
                };
                (car, vehicle.series, !row.drive.stops.is_empty(), &*row.drive.id)
            }
            (None, Some(log)) if matches!(self.shown, Shown::Recording(_)) => {
                let car = Car {
                    model: log.vehicle_kind.clone(),
                    skin: Some(log.vehicle.clone()),
                    ..Car::default()
                };
                (
                    car,
                    log.vehicle_kind.clone(),
                    !log.stops.is_empty(),
                    &*log.scenery,
                )
            }
            _ => (Car::default(), String::new(), true, "driver"),
        };
        let (kind, wires) = logic::looks_like(&series, stops);
        let sight = Sight {
            cars: &[car],
            led: 0,
            series: &series,
            kind,
            wires,
            seed,
        };
        stage.show_photo(sight, width, cx);
    }

    fn set_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        let known = self.profile.ready().map(|profile| profile.player.name.clone());
        if known.is_some_and(|known| known != typed) {
            self.send(Request::SetName { name: typed }, window, cx);
        }
    }

    fn choose_avatar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr(cx, "log.avatar")),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = asked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _gone = this.update_in(cx, |this, window, cx| {
                    this.send(Request::SetAvatar { path: Some(path) }, window, cx);
                });
            }
        })
        .detach();
    }

    fn export(&mut self, format: ExportFormat, cx: &mut Context<Self>) {
        let file = match format {
            ExportFormat::Html => "ruszyna.html",
            ExportFormat::Csv => "ruszyna.csv",
        };
        let asked = cx.prompt_for_new_path(&home(), Some(file));
        let with_name = self.with_name;
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(to))) = asked.await else {
                return;
            };
            let _gone = this.update(cx, |this, cx| {
                let request = Request::ExportDrives {
                    to,
                    format,
                    with_name,
                };
                ask(&this.desk.read(cx).backend(), request, cx, |this, result, cx| {
                    tell_written(&this.desk, answer!(result, Response::File(file) => file), cx);
                });
            });
        })
        .detach();
    }

    /// Forgets a drive, or all of them, after a question.
    fn forget(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let words = if id.is_some() {
            (
                tr(cx, "log.forget"),
                tr(cx, "log.forget.body"),
                tr(cx, "log.forget.yes"),
            )
        } else {
            (
                tr(cx, "log.forget_all"),
                tr(cx, "log.forget_all.body"),
                tr(cx, "log.forget_all.yes"),
            )
        };
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |window, cx| {
                    let id = id.clone();
                    let _gone = this.update(cx, |this, cx| {
                        this.send(Request::RemoveDrive { id }, window, cx);
                    });
                },
                cx,
            );
        });
    }

    /// The name of a line, as the board of departures has it.
    fn scenery(&self, file: &str, cx: &App) -> String {
        let desk = self.desk.read(cx);
        logic::scenery_name(file, desk.board.ready().map(|board| &**board), look(cx).language)
    }

    /// How much was driven in all, in one line.
    fn sums(&self, profile: &ProfileView, cx: &App) -> Vec<String> {
        let language = look(cx).language;
        let all = &profile.statistics;
        let mut sums = vec![
            trn(cx, "count.drives", all.drives as usize).to_string(),
            format::kilometres(all.kilometres, language),
            format::duration(all.seconds),
        ];
        sums.extend(all.score.map(|score| self.mark(score, cx)));
        sums
    }

    fn mark(&self, score: f64, cx: &App) -> String {
        let score = format::decimal(score, 0, look(cx).language);
        trf(cx, "log.marked", &[("score", &score)]).to_string()
    }

    fn driver_name(&self, profile: &ProfileView, cx: &App) -> SharedString {
        match profile.player.name.trim() {
            "" => tr(cx, "log.driver"),
            name => name.to_owned().into(),
        }
    }

    /// The picture of the driver, as on an identity card.
    fn portrait(&self, profile: &ProfileView, size: f32, cx: &App) -> Div {
        let p = palette(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(u(size))
            .rounded(u(6.0))
            .overflow_hidden()
            .bg(ink(p.raised))
            .map(|this| match profile.player.avatar.clone() {
                Some(avatar) => this.child(img(avatar).size_full().object_fit(ObjectFit::Cover)),
                None => this.child(icon(Icon::Player, size * 0.5).text_color(ink(p.quiet))),
            })
    }

    /// The driver over the board, with the sums of all drives. Chosen it tells what they know.
    fn head(&self, profile: &ProfileView, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let name = self.driver_name(profile, cx);
        let sums = if profile.drives.is_empty() {
            String::new()
        } else {
            self.sums(profile, cx).join(" · ")
        };
        let on = self.shown == Shown::Driver && (self.looking || !self.rows.is_empty());
        div().flex_none().px(u(8.0)).pt(u(10.0)).pb(u(4.0)).child(
            Button::new("driver")
                .accessibility_label(format!("{name}. {sums}"))
                .selected(on)
                .w_full()
                .justify_start()
                .gap(u(12.0))
                .h(u(60.0))
                .px(u(8.0))
                .rounded(u(6.0))
                .when(on, |this| this.bg(ink(p.chosen)))
                .when(!on, |this| this.hover(move |style| style.bg(ink(p.hover))))
                .cursor_pointer()
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .on_click(cx.listener(|log, _, _, cx| {
                    log.looking = true;
                    log.open(Shown::Driver, cx);
                }))
                .child(self.portrait(profile, 44.0, cx))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(div().control().strong().truncate().child(silent(name)))
                        .when(!sums.is_empty(), |this| {
                            this.child(
                                div()
                                    .data()
                                    .text_color(ink(p.soft))
                                    .truncate()
                                    .child(silent(sums)),
                            )
                        }),
                ),
        )
    }

    fn row(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let nothing = || any(div().h(u(52.0)));
        match self.rows.get(place) {
            Some(Row::Month(year, month)) => any(div()
                .flex()
                .items_end()
                .h(u(52.0))
                .px(u(12.0))
                .pb(u(6.0))
                .heading()
                .child(silent(logic::month(*year, *month, language)))),
            Some(Row::Drive(place)) => {
                let Some(row) = self
                    .profile
                    .ready()
                    .and_then(|profile| profile.drives.get(*place))
                else {
                    return nothing();
                };
                let drive = &row.drive;
                let desk = self.desk.read(cx);
                let title = logic::title(row, desk.board.ready().map(|board| &**board), language);
                let series = drive.vehicle.as_ref().map(|vehicle| vehicle.series.clone());
                let mut below: Vec<String> = series.into_iter().collect();
                below.push(logic::train_name(&drive.train).to_owned());
                below.extend(drive.kilometres.map(|way| format::kilometres(way, language)));
                below.extend(logic::mode(row).map(|key| tr(cx, key).to_string()));
                let day = rsz_launcher_core::date::Date::of(drive.began).day.to_string();
                let mark = row.score.map(|score| format::decimal(score, 0, language));
                any(line(day, title, below, mark, cx))
            }
            Some(Row::Recording(place)) => {
                let Some(one) = self
                    .recordings
                    .ready()
                    .and_then(|view| view.recordings.get(*place))
                else {
                    return nothing();
                };
                let day = logic::day_of(one).map_or_else(String::new, |day| day.day.to_string());
                let below = vec![tr(cx, "log.recording.alone").to_string()];
                any(line(day, self.scenery(&one.scenery, cx), below, None, cx))
            }
            None => nothing(),
        }
    }

    fn board(&self, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let frame = div().flex().flex_col().h_full().min_h_0();
        let profile = match &self.profile {
            Load::Waiting => return frame.child(waiting(tr(cx, "log.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx)
                    .on_click(cx.listener(|log, _, window, cx| log.load(window, cx)));
                return frame.child(failed(message, Some(again), cx));
            }
            Load::Ready(profile) => profile,
        };
        let frame = frame.child(self.head(profile, cx));
        if self.rows.is_empty() {
            let go = button("to-drive", Kind::Plain, None, tr(cx, "learn.to_drive"), cx).on_click(
                cx.listener(|log, _, _, cx| log.desk.update(cx, |desk, cx| desk.go(Screen::Drive, cx))),
            );
            return frame.child(empty(
                tr(cx, "log.empty"),
                tr(cx, "log.empty.about"),
                Some(go),
                cx,
            ));
        }
        let (of_row, of_pick, of_open, of_heading) =
            (cx.entity(), cx.entity(), cx.entity(), self.rows.clone());
        let pick = |log: &Entity<Self>, place: usize, cx: &mut App| {
            log.update(cx, |log, cx| {
                if let Some(shown) = log.of_row(place) {
                    log.looking = true;
                    log.open(shown, cx);
                }
            });
        };
        let rows = Rows {
            id: "drives",
            label: tr(cx, "log.drives"),
            count: self.rows.len(),
            chosen: (0..self.rows.len()).find(|place| self.of_row(*place).as_ref() == Some(&self.shown)),
            heading: Some(Rc::new(move |place| {
                matches!(of_heading.get(place), Some(Row::Month(..)))
            })),
        };
        frame.child(
            div()
                .relative()
                .flex()
                .flex_1()
                .min_h_0()
                .pl(u(8.0))
                .pr(u(4.0))
                .child(rows.show(
                    &self.list.0,
                    &self.list.1,
                    move |place, _, cx| of_row.update(cx, |log, cx| log.row(place, cx)),
                    move |place, _, cx| pick(&of_pick, place, cx),
                    move |place, _, cx| pick(&of_open, place, cx),
                    cx,
                ))
                // the rows go away under the driver, and aren't cut off
                .child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(u(12.0))
                        .bg(gpui_kit::linear_gradient(
                            180.0,
                            gpui_kit::linear_color_stop(ink(p.ground), 0.0),
                            gpui_kit::linear_color_stop(ink(p.ground).opacity(0.0), 1.0),
                        )),
                ),
        )
    }

    /// The way back to the board, where it has given way.
    fn back(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        (!page::is_two(window, cx)).then(|| {
            div().flex().pb(u(12.0)).child(
                button("back", Kind::Plain, Some(Icon::Left), tr(cx, "log.back"), cx).on_click(cx.listener(
                    |log, _, _, cx| {
                        log.looking = false;
                        cx.notify();
                    },
                )),
            )
        })
    }
}

/// A line of the board: the day, what was driven, what is known of it, and the mark at the end.
fn line(day: String, title: String, below: Vec<String>, mark: Option<String>, cx: &App) -> Div {
    let p = palette(cx);
    let below: Vec<String> = below.into_iter().filter(|part| !part.is_empty()).collect();
    div()
        .flex()
        .items_center()
        .gap(u(12.0))
        .h(u(52.0))
        .px(u(12.0))
        .child(div().flex_none().w(u(20.0)).data().strong().child(text(day)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().control().truncate().child(text(title)))
                .child(
                    div()
                        .data()
                        .text_color(ink(p.soft))
                        .truncate()
                        .child(text(below.join(" · "))),
                ),
        )
        .children(mark.map(|mark| div().flex_none().data().strong().child(text(mark))))
}

impl Render for Log {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let (board, told) = page::seen(self.looking, window, cx);
        let board = board.then(|| self.board(cx));
        let told = (told && self.profile.ready().is_some()).then(|| match &self.shown {
            Shown::Driver => self.driver(window, cx),
            Shown::Drive(_) | Shown::Recording(_) => self.drive(window, cx),
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(page::with_board(board, told, window, cx))
    }
}
