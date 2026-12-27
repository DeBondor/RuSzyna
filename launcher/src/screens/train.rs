// SPDX-License-Identifier: MPL-2.0
//! Building a train: the train itself from the side, the vehicles there are, and all about what is chosen.

mod catalogue;

use std::collections::HashMap;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, FontWeight, KeyDownEvent, ScrollHandle,
    ScrollStrategy, Subscription, UniformListScrollHandle, Window, div,
};
use rsz_launcher_core::launcher::{Request, Response, TrainView};
use rsz_launcher_core::library::{VehicleHit, VehicleType, vehicle_id};
use rsz_launcher_core::train::{Car, SavedTrain};

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::{Load, Turn};
use crate::logic::train::{About, PAGE, Shelf, move_car, remove_car, shift_car, unit_at};
use crate::pictures::{Album, album};
use crate::screens::train_parts::Fetched;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{segments, select};
use crate::ui::input::{field, field_state, name, search_state};
use crate::ui::old::{card, head};
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, waiting};
use crate::ui::vehicle::{HEIGHT, Shape, side_view};
use crate::ui::{Kind, any, button, faint, icon_button, room, silent, text};

/// So many steps back are kept.
const HISTORY: usize = 60;
/// The longest side a picture of a vehicle is asked for in.
pub(super) const SIDE: u32 = 256;

/// What the lower part shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tab {
    /// The vehicles there are.
    Vehicles,
    /// The trains the player has kept.
    Kept,
    /// What is chosen.
    Chosen,
}

/// Building a train.
pub struct Train {
    pub(super) desk: Entity<Desk>,
    pub(super) view: TrainView,
    pub(super) chosen: About,
    history: Vec<Vec<Car>>,
    name: Entity<InputState>,
    pub(super) destination: Entity<InputState>,
    search: Entity<InputState>,
    shelf: Shelf,
    hits: Load<Vec<VehicleHit>>,
    total: usize,
    more_asked: bool,
    picked: Option<usize>,
    /// What is known of the types of the vehicles in the train, for their pictures. Nothing for one which isn't there.
    pub(super) types: HashMap<String, Option<VehicleType>>,
    kept: Load<Vec<SavedTrain>>,
    tab: Tab,
    /// Where what is dragged over the train would go.
    pub(super) gap: Option<usize>,
    /// Where the train is drawn, to tell the place under the pointer.
    pub(super) drawn: std::rc::Rc<std::cell::Cell<gpui_kit::Bounds<gpui_kit::Pixels>>>,
    pub(super) load_amount: FocusHandle,
    list: (FocusHandle, UniformListScrollHandle),
    kept_list: (FocusHandle, UniformListScrollHandle),
    pub(super) strip: ScrollHandle,
    pub(super) side: ScrollHandle,
    turn: Turn,
    hits_turn: Turn,
    language: rsz_launcher_core::text::Language,
    album: Entity<Album>,
    _watching: Vec<Subscription>,
}

impl Train {
    /// An empty track.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "train.search"), window, cx);
        let train_name = field_state(tr(cx, "train.name"), "", window, cx);
        let destination = field_state(tr(cx, "car.destination"), "", window, cx);
        let pictures = desk.read(cx).pictures.clone();
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.observe(&pictures, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |train, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    train.look_for(cx);
                }
            }),
            cx.subscribe(&destination, |train, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    train.take_destination(cx);
                }
            }),
            cx.subscribe_in(&desk, window, |train, _, news, window, cx| match news {
                News::ContentChanged => {
                    train.types.clear();
                    train.look_for(cx);
                    train.check(cx);
                }
                News::Went(Screen::Train) => train.fetch(window, cx),
                _ => {}
            }),
        ];
        let mut train = Self {
            desk,
            view: TrainView::default(),
            chosen: About::Train,
            history: Vec::new(),
            name: train_name,
            destination,
            search,
            shelf: Shelf::default(),
            hits: Load::Waiting,
            total: 0,
            more_asked: false,
            picked: None,
            types: HashMap::new(),
            kept: Load::Waiting,
            tab: Tab::Vehicles,
            gap: None,
            drawn: std::rc::Rc::default(),
            load_amount: cx.focus_handle(),
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            kept_list: (cx.focus_handle(), UniformListScrollHandle::new()),
            strip: ScrollHandle::new(),
            side: ScrollHandle::new(),
            turn: Turn::default(),
            hits_turn: Turn::default(),
            language: look(cx).language,
            album: album(cx),
            _watching: watching,
        };
        train.name_fields(window, cx);
        if train.desk.read(cx).library.ready().is_some() {
            train.look_for(cx);
        }
        ask(
            &train.desk.read(cx).backend(),
            Request::SavedTrains {},
            cx,
            Self::take_kept,
        );
        train.fetch(window, cx);
        train
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        for (state, label, words) in [
            (&self.search, "train.search", "train.search.words"),
            (&self.name, "train.name", "train.name.words"),
            (&self.destination, "car.destination", "car.destination.words"),
        ] {
            let (label, words) = (tr(cx, label), tr(cx, words));
            state.update(cx, |state, cx| {
                name(state, label);
                state.set_placeholder(words, window, cx);
            });
        }
    }

    /// Takes the train another screen has sent here.
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sent = self.desk.update(cx, |desk, _| desk.workshop.take());
        if let Some((title, cars)) = sent {
            self.begin(title, cars, window, cx);
        }
    }

    /// Puts another train in the place of this one. The old one is a step back.
    fn begin(&mut self, title: String, cars: Vec<Car>, window: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |state, cx| state.set_value(title, window, cx));
        self.chosen = About::Train;
        self.change(cars, |cars| Request::CheckTrain { cars }, cx);
    }

    fn take_kept(&mut self, result: rsz_launcher_core::text::Result<Response>, cx: &mut Context<Self>) {
        self.kept = answer!(result, Response::SavedTrains(trains) => trains).into();
        cx.notify();
    }

    /// Asks for the vehicles of the shelf anew.
    fn look_for(&mut self, cx: &mut Context<Self>) {
        self.picked = None;
        self.list.1.scroll_to_item(0, ScrollStrategy::Top);
        self.ask_hits(0, cx);
    }

    fn ask_hits(&mut self, skip: usize, cx: &mut Context<Self>) {
        let turn = self.hits_turn.anew();
        self.more_asked = true;
        let query = self.shelf.query(&self.search.read(cx).value(), skip);
        ask(
            &self.desk.read(cx).backend(),
            Request::Vehicles(query),
            cx,
            move |train, result, cx| {
                if !train.hits_turn.is(turn) {
                    return;
                }
                train.more_asked = false;
                match answer!(result, Response::Vehicles(page) => page) {
                    Ok(page) => {
                        train.total = page.total;
                        match &mut train.hits {
                            Load::Ready(hits) if skip > 0 => hits.extend(page.hits),
                            hits => *hits = Load::Ready(page.hits),
                        }
                    }
                    Err(message) => train.hits = Load::Failed(message),
                }
                cx.notify();
            },
        );
    }

    /// Shows a change at once and lets the core say what comes of it. What there was is a step back.
    pub(super) fn change(
        &mut self,
        cars: Vec<Car>,
        request: impl FnOnce(Vec<Car>) -> Request,
        cx: &mut Context<Self>,
    ) {
        if cars != self.view.cars {
            self.keep_step();
            self.view.cars.clone_from(&cars);
        }
        self.send(request(cars), cx);
    }

    fn keep_step(&mut self) {
        self.history.push(self.view.cars.clone());
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
    }

    fn send(&mut self, request: Request, cx: &mut Context<Self>) {
        let turn = self.turn.anew();
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |train, result, cx| {
                if !train.turn.is(turn) {
                    return;
                }
                match answer!(result, Response::Train(view) => *view) {
                    Ok(view) => {
                        train.view = view;
                        train.know_types(cx);
                    }
                    Err(message) => train.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx)),
                }
                cx.notify();
            },
        );
        cx.notify();
    }

    fn check(&mut self, cx: &mut Context<Self>) {
        self.send(
            Request::CheckTrain {
                cars: self.view.cars.clone(),
            },
            cx,
        );
    }

    /// Asks for the types of the vehicles which aren't known yet.
    fn know_types(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .view
            .cars
            .iter()
            .map(|car| vehicle_id(&car.folder, &car.model))
            .collect();
        for id in ids {
            if self.types.contains_key(&id) {
                continue;
            }
            self.types.insert(id.clone(), None);
            ask(
                &self.desk.read(cx).backend(),
                Request::Vehicle { id: id.clone() },
                cx,
                move |train, result, cx| {
                    // a vehicle which isn't there is drawn, and the report says so
                    if let Ok(Response::Vehicle(vehicle)) = result {
                        train.types.insert(id, Some(*vehicle));
                        cx.notify();
                    }
                },
            );
        }
    }

    /// Puts a vehicle into the train.
    pub(super) fn add(&mut self, vehicle: &Fetched, place: Option<usize>, cx: &mut Context<Self>) {
        self.keep_step();
        self.chosen = About::Car(place.unwrap_or(self.view.cars.len()));
        let request = Request::AddCar {
            cars: self.view.cars.clone(),
            vehicle: vehicle.id.clone(),
            skin: vehicle.skin.clone(),
            place,
        };
        self.send(request, cx);
    }

    /// Moves a car before another one.
    pub(super) fn carry(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(place) = move_car(&mut cars, from, to) {
            self.chosen = About::Car(place);
            self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
        }
    }

    pub(super) fn shift(&mut self, place: usize, to_the_rear: bool, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(place) = shift_car(&mut cars, place, to_the_rear) {
            self.chosen = About::Car(place);
            self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
        }
    }

    pub(super) fn remove(&mut self, place: usize, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        let from = unit_at(&cars, place).start;
        remove_car(&mut cars, place);
        self.chosen = if cars.is_empty() {
            About::Train
        } else {
            About::Car(from.min(cars.len() - 1))
        };
        self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
    }

    pub(super) fn turn_around(&mut self, place: usize, cx: &mut Context<Self>) {
        let unit = unit_at(&self.view.cars, place);
        self.keep_step();
        let request = Request::TurnTrain {
            cars: self.view.cars.clone(),
            first: unit.start,
            last: unit.end - 1,
        };
        self.send(request, cx);
    }

    /// Changes a car, as its load or its brake.
    pub(super) fn edit(&mut self, place: usize, change: impl FnOnce(&mut Car), cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(car) = cars.get_mut(place) {
            change(car);
            self.change(cars, |cars| Request::CheckTrain { cars }, cx);
        }
    }

    fn take_destination(&mut self, cx: &mut Context<Self>) {
        let About::Car(place) = self.chosen else {
            return;
        };
        let typed = self.destination.read(cx).value().trim().to_owned();
        let typed = (!typed.is_empty()).then_some(typed);
        if self
            .view
            .cars
            .get(place)
            .is_some_and(|car| car.destination != typed)
        {
            self.edit(place, |car| car.destination = typed, cx);
        }
    }

    /// Chooses a car or a joint, and shows it.
    pub(super) fn choose(&mut self, about: About, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = about;
        self.tab = Tab::Chosen;
        self.side.set_offset(gpui_kit::Point::default());
        if let About::Car(place) = about {
            let words = self
                .view
                .cars
                .get(place)
                .and_then(|car| car.destination.clone())
                .unwrap_or_default();
            self.destination
                .update(cx, |state, cx| state.set_value(words, window, cx));
        }
        cx.notify();
    }

    fn step_back(&mut self, cx: &mut Context<Self>) {
        if let Some(cars) = self.history.pop() {
            self.view.cars = cars;
            self.chosen = About::Train;
            self.check(cx);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            self.desk.update(cx, |desk, cx| {
                desk.tell(
                    rsz_launcher_core::text::Level::Warning,
                    tr(cx, "train.name.missing"),
                    cx,
                );
            });
            return;
        }
        let request = Request::SaveTrain {
            name: typed.clone(),
            cars: self.view.cars.clone(),
        };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |train, result, cx| {
                if result.is_ok() {
                    train.desk.update(cx, |desk, cx| {
                        let words = trf(cx, "train.saved", &[("name", &typed)]);
                        desk.tell(rsz_launcher_core::text::Level::Note, words, cx);
                    });
                    train.take_kept(result, cx);
                } else if let Err(failure) = result {
                    train
                        .desk
                        .update(cx, |desk, cx| desk.tell_failure(&failure.message, cx));
                }
            },
        );
    }

    fn forget(&mut self, place: usize, cx: &mut Context<Self>) {
        let Some(train) = self.kept.ready().and_then(|trains| trains.get(place)).cloned() else {
            return;
        };
        let words = (
            trf(cx, "train.forget", &[("name", &train.name)]),
            tr(cx, "train.forget.body"),
            tr(cx, "train.forget.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let id = train.id.clone();
                    let _gone = this.update(cx, |this, cx| {
                        ask(
                            &this.desk.read(cx).backend(),
                            Request::RemoveTrain { id },
                            cx,
                            Self::take_kept,
                        );
                    });
                },
                cx,
            );
        });
    }

    /// Takes the train to the screen where a drive is chosen.
    fn use_it(&mut self, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        let title = if typed.is_empty() {
            tr(cx, "train.unnamed").to_string()
        } else {
            typed
        };
        let cars = self.view.cars.clone();
        self.desk.update(cx, |desk, cx| {
            desk.choice.cars = Some((title, cars));
            desk.go(Screen::Drive, cx);
        });
    }

    fn keys(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        if stroke.modifiers.control && stroke.key == "z" {
            cx.stop_propagation();
            self.step_back(cx);
        }
    }

    /// The picture of a vehicle, by its path in the game.
    pub(super) fn picture(&self, path: Option<&str>, cx: &mut App) -> Option<std::path::PathBuf> {
        let pictures = self.desk.read(cx).pictures.clone();
        pictures.update(cx, |pictures, cx| pictures.get(path?, SIDE, cx))
    }

    fn tools(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let nothing = self.view.cars.is_empty();
        div()
            .flex()
            .flex_none()
            .flex_wrap()
            .items_center()
            .gap(u(8.0))
            .child(div().flex_1().min_w(u(180.0)).max_w(u(340.0)).child(field(
                "name",
                Some(Icon::Train),
                &self.name,
                window,
                cx,
            )))
            .child(
                button("save", Kind::Plain, Some(Icon::Check), tr(cx, "train.save"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| train.save(cx))),
            )
            .child(
                button("undo", Kind::Plain, Some(Icon::Undo), tr(cx, "train.undo"), cx)
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|train, _, _, cx| train.step_back(cx))),
            )
            .child(
                button("clear", Kind::Plain, Some(Icon::Bin), tr(cx, "train.clear"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| {
                        train.chosen = About::Train;
                        train.change(Vec::new(), |cars| Request::CheckTrain { cars }, cx);
                    })),
            )
            .child(div().flex_1())
            .child(
                button("use", Kind::Go, None, tr(cx, "train.use"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| train.use_it(cx)))
                    .child(crate::ui::tinted(Icon::Right, 16.0)),
            )
    }
}

impl Render for Train {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let p = palette(cx);
        let wide = room(window, cx) >= 1000.0;
        let low = f32::from(window.viewport_size().height) / look(cx).scale < 640.0;
        let tab = if wide && self.tab == Tab::Chosen {
            Tab::Vehicles
        } else {
            self.tab
        };
        let mut tabs = vec![
            (Tab::Vehicles, tr(cx, "train.vehicles")),
            (Tab::Kept, tr(cx, "train.kept")),
        ];
        if !wide {
            tabs.push((Tab::Chosen, tr(cx, "train.chosen")));
        }
        let of_tab = cx.entity();
        let left = match tab {
            Tab::Vehicles => any(self.vehicles(window, cx)),
            Tab::Kept => self.kept(cx),
            Tab::Chosen => self.about(window, cx),
        };
        let side = wide.then(|| {
            card(cx)
                .flex_none()
                .w(u(400.0))
                .h_full()
                .child(self.about(window, cx))
        });
        div()
            .image_cache(self.album.clone())
            .id("train")
            .on_key_down(cx.listener(Self::keys))
            .flex()
            .flex_col()
            .size_full()
            .gap(u(if low { 10.0 } else { 14.0 }))
            .p(u(18.0))
            .when(!low, |this| {
                this.child(head(tr(cx, "nav.train"), tr(cx, "train.about"), cx))
            })
            .child(self.tools(window, cx))
            .child(self.track(window, cx))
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
                                    .p(u(8.0))
                                    .border_b_1()
                                    .border_color(ink(p.line))
                                    .child(segments(
                                        "tabs",
                                        tr(cx, "train.tabs"),
                                        tabs,
                                        Some(tab),
                                        move |tab, _, cx| {
                                            of_tab.update(cx, |train, cx| {
                                                train.tab = tab;
                                                cx.notify();
                                            });
                                        },
                                        cx,
                                    )),
                            )
                            .child(left),
                    )
                    .children(side),
            )
    }
}

impl Render for Fetched {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(u(10.0))
            .py(u(5.0))
            .rounded(u(3.0))
            .bg(ink(p.raised))
            .text_color(ink(p.ink))
            .text_size(u(14.0))
            .child(silent(self.title.clone()))
    }
}
