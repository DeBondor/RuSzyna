// SPDX-License-Identifier: MPL-2.0
//! Building a train: the player's train on its rail, taken apart and put together with the mouse, and below it the vehicles there are,
//! as they look.

mod car;
mod held;
mod rail;
mod shelves;

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Context, Div, Entity, FocusHandle, KeyDownEvent, Pixels, ScrollHandle,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window, div,
};
use rsz_launcher_core::launcher::{Request, Response, TrainView};
use rsz_launcher_core::library::{UnitPart, VehicleHit, VehicleSeries, VehicleType, vehicle_id};
use rsz_launcher_core::text::Level;
use rsz_launcher_core::train::{Car, SavedTrain, TrainPlace};

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::{Desk, News, Screen};
use crate::format;
use crate::load::{Load, Turn};
use crate::logic::train::{About, Shelf, beside_units, move_car, query, remove_car, shift_car, unit_at};
use crate::stage::likeness::{Known, Likeness, Likenesses, wish};
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::input::{field, field_state, name, search_state};
use crate::ui::letters::Letters as _;
use crate::ui::motion::Spring;
use crate::ui::states::{empty, failed, waiting};
use crate::ui::{Kind, any, button, faint, icon_button, page, room, silent, text};

/// So many steps back are kept.
const HISTORY: usize = 60;
/// With so much room the shelves stand beside the vehicles, with less over them.
const BESIDE: f32 = 900.0;
/// A lower window has less room between the parts.
const LOW: f32 = 600.0;

/// A vehicle to be put into the train, with what belongs to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The id of its type.
    id: String,
    /// Its skin.
    skin: String,
    /// What stands behind it, as the other vehicles of a multiple unit.
    rest: Vec<UnitPart>,
}

impl Fetched {
    fn of(hit: &VehicleHit) -> Self {
        Self {
            id: hit.id.clone(),
            skin: hit.skin.name.clone(),
            rest: hit.rest.clone(),
        }
    }
}

/// What is in the hand of the player.
#[derive(Clone, Debug)]
enum Held {
    /// A car of the train, with those it can't be parted from.
    Car(usize),
    /// A vehicle from the shelves, so many metres long.
    Vehicle(Fetched, f64),
}

/// Which vehicles are shown.
#[derive(Clone, Debug, Default, PartialEq)]
enum Shown {
    /// The series of the shelf.
    #[default]
    Series,
    /// The vehicles of a series.
    Of(Box<VehicleSeries>),
    /// What fits the words which were typed.
    Found,
}

/// A car on its way to its place.
#[derive(Clone, Copy)]
struct Way {
    front: Spring,
    settle: f32,
}

/// Building a train.
pub struct Train {
    desk: Entity<Desk>,
    view: TrainView,
    /// The place the train begins at, that of the chosen duty, and how much rail there is, m, once that is known.
    begins: Option<(String, TrainPlace)>,
    room: Option<f64>,
    /// The car whose settings are shown in the place of the shelves.
    chosen: Option<usize>,
    history: Vec<Vec<Car>>,
    /// The train is the one of the chosen duty, and nobody has worked on it.
    untouched: bool,
    name: Entity<InputState>,
    destination: Entity<InputState>,
    search: Entity<InputState>,

    /// All series there are.
    series: Load<Vec<VehicleSeries>>,
    /// The shelf which is open; nothing for the trains which were kept.
    shelf: Option<Shelf>,
    shown: Shown,
    hits: Load<Vec<VehicleHit>>,
    total: usize,
    more_asked: bool,
    /// Where the keyboard is among the vehicles.
    at: Option<usize>,
    kept: Load<Vec<SavedTrain>>,
    /// What is known of the types of the vehicles in the train, for their names. Nothing for one which isn't there.
    types: HashMap<String, Option<VehicleType>>,

    likenesses: Entity<Likenesses>,
    /// Where each car is, by its name: metres behind the front of the train.
    ways: HashMap<String, Way>,
    metre: Option<Spring>,
    last: Option<Instant>,
    /// Those which are in the hand, and where what is in the hand would go, with its length.
    lifted: std::ops::Range<usize>,
    gap: Option<(usize, f64)>,
    /// The car under the pointer.
    over: Option<usize>,
    /// The rail as it was drawn, to tell the place under the pointer.
    track: Rc<Cell<held::Track>>,
    /// From the front of the train to the right edge of its track, and how much of the track is outside of the window, in pixels.
    margin: f32,
    outside: f32,
    /// How each car looked last, by its name.
    looks: HashMap<String, Likeness>,
    /// The front and the rear of the mark under the chosen car.
    marked: Option<(Spring, Spring)>,
    /// What is in the hand was taken so many metres behind its front, and a new vehicle was dropped with its front there.
    grip: f32,
    landing: Option<f32>,
    /// What was held over the rail last. Near an end of a long train the rail goes on under it.
    held: Option<Held>,
    /// The rear of the train is to come into sight, and how far the rail is on the way there.
    to_rear: bool,
    slide: Option<Spring>,

    load_amount: FocusHandle,
    yard: (FocusHandle, UniformListScrollHandle),
    kept_list: (FocusHandle, UniformListScrollHandle),
    strip: ScrollHandle,
    side: ScrollHandle,
    turn: Turn,
    hits_turn: Turn,
    language: rsz_launcher_core::text::Language,
    _watching: Vec<Subscription>,
}

impl Train {
    /// The train of the chosen duty, or an empty track.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "train.search"), window, cx);
        let train_name = field_state(tr(cx, "train.name"), "", window, cx);
        let destination = field_state(tr(cx, "car.destination"), "", window, cx);
        let likenesses = desk.read(cx).stage.likenesses.clone();
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.observe(&likenesses, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |train, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    train.typed(cx);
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
                    train.ask_series(cx);
                    // another scenery may lie under the same name
                    train.begins = None;
                    train.ask_room(cx);
                    train.check(cx);
                }
                News::Went(Screen::Train) => train.fetch(window, cx),
                _ => {}
            }),
        ];
        let mut train = Self {
            desk,
            view: TrainView::default(),
            begins: None,
            room: None,
            chosen: None,
            history: Vec::new(),
            untouched: true,
            name: train_name,
            destination,
            search,
            series: Load::Waiting,
            shelf: Some(Shelf::default()),
            shown: Shown::default(),
            hits: Load::Waiting,
            total: 0,
            more_asked: false,
            at: None,
            kept: Load::Waiting,
            types: HashMap::new(),
            likenesses,
            ways: HashMap::new(),
            metre: None,
            last: None,
            lifted: 0..0,
            gap: None,
            over: None,
            track: Rc::default(),
            margin: 0.0,
            outside: 0.0,
            looks: HashMap::new(),
            marked: None,
            grip: 0.0,
            landing: None,
            held: None,
            to_rear: false,
            slide: None,
            load_amount: cx.focus_handle(),
            yard: (cx.focus_handle(), UniformListScrollHandle::new()),
            kept_list: (cx.focus_handle(), UniformListScrollHandle::new()),
            strip: ScrollHandle::new(),
            side: ScrollHandle::new(),
            turn: Turn::default(),
            hits_turn: Turn::default(),
            language: look(cx).language,
            _watching: watching,
        };
        train.name_fields(window, cx);
        if train.desk.read(cx).library.ready().is_some() {
            train.ask_series(cx);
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

    /// Asks how much rail there is where the train begins, when the chosen duty is another one than before.
    fn ask_room(&mut self, cx: &mut Context<Self>) {
        let duty = || {
            let duty = &self.desk.read(cx).duty()?.duty;
            Some((duty.scenery.clone(), duty.train.clone()))
        };
        let begins = duty();
        if begins == self.begins {
            return;
        }
        self.begins.clone_from(&begins);
        self.room = None;
        self.view.report.stand_on(None);
        let Some((scenery, train)) = begins.clone() else {
            return;
        };
        let request = Request::TrainRoom { scenery, train };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |train, result, cx| {
                // without an answer nothing is said about it
                if let Ok(Response::TrainRoom(room)) = result
                    && train.begins == begins
                {
                    train.room = room;
                    train.view.report.stand_on(room);
                    cx.notify();
                }
            },
        );
    }

    /// Takes the train another page has sent here, or that of the chosen duty as long as nobody has worked on this one.
    fn fetch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_room(cx);
        let untouched = self.untouched || self.view.cars.is_empty();
        let sent = self.desk.update(cx, |desk, _| {
            let of_duty = || {
                let duty = || Some((desk.duty()?.title.clone(), desk.duty()?.duty.cars.clone()));
                desk.choice.cars.clone().or_else(duty)
            };
            let own = untouched.then(of_duty).flatten();
            desk.workshop.take().or(own)
        });
        let Some((title, cars)) = sent else {
            return;
        };
        if cars != self.view.cars {
            let empty = self.view.cars.is_empty();
            self.begin(title, cars, window, cx);
            if empty {
                self.history.clear();
            }
        }
        self.untouched = true;
    }

    /// Puts another train in the place of this one. The old one is a step back.
    fn begin(&mut self, title: String, cars: Vec<Car>, window: &mut Window, cx: &mut Context<Self>) {
        self.name
            .update(cx, |state, cx| state.set_value(title, window, cx));
        self.chosen = None;
        // it rolls in as a whole
        self.ways.clear();
        self.strip
            .set_offset(gpui_kit::point(gpui_kit::px(-self.outside), Pixels::ZERO));
        self.change(cars, |cars| Request::CheckTrain { cars }, cx);
    }

    fn take_kept(&mut self, result: rsz_launcher_core::text::Result<Response>, cx: &mut Context<Self>) {
        self.kept = answer!(result, Response::SavedTrains(trains) => trains).into();
        cx.notify();
    }

    fn ask_series(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.desk.read(cx).backend(),
            Request::VehicleSeries(query("", None, 0)),
            cx,
            |train, result, cx| {
                train.series = answer!(result, Response::VehicleSeries(series) => series).into();
                // a shelf which has nothing is none
                if let (Some(all), Some(shelf)) = (train.series.ready(), train.shelf)
                    && shelf.series(all).next().is_none()
                {
                    train.shelf = all.first().map(|series| Shelf::of(series.kind));
                }
                cx.notify();
            },
        );
        if self.shown != Shown::Series {
            self.look_for(cx);
        }
    }

    /// Something was typed: what fits is shown from all shelves. Without words the shelf is there again.
    fn typed(&mut self, cx: &mut Context<Self>) {
        self.shown = if self.search.read(cx).value().trim().is_empty() {
            Shown::Series
        } else {
            Shown::Found
        };
        self.look_for(cx);
        cx.notify();
    }

    /// Opens a shelf, or the kept trains.
    fn open_shelf(&mut self, shelf: Option<Shelf>, window: &mut Window, cx: &mut Context<Self>) {
        self.shelf = shelf;
        self.shown = Shown::Series;
        self.at = None;
        self.yard.1.scroll_to_item(0, ScrollStrategy::Top);
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        cx.notify();
    }

    /// Shows the vehicles of a series.
    fn open_series(&mut self, series: VehicleSeries, cx: &mut Context<Self>) {
        self.shown = Shown::Of(Box::new(series));
        self.look_for(cx);
        cx.notify();
    }

    /// Back to the series of the shelf.
    fn close_series(&mut self, cx: &mut Context<Self>) {
        self.shown = Shown::Series;
        self.at = None;
        self.yard.1.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Asks for the vehicles which are shown anew.
    fn look_for(&mut self, cx: &mut Context<Self>) {
        self.at = None;
        self.hits = Load::Waiting;
        self.yard.1.scroll_to_item(0, ScrollStrategy::Top);
        self.ask_hits(0, cx);
    }

    fn ask_hits(&mut self, skip: usize, cx: &mut Context<Self>) {
        let turn = self.hits_turn.anew();
        self.more_asked = true;
        let query = match &self.shown {
            Shown::Series => return,
            Shown::Of(series) => query("", Some(series), skip),
            Shown::Found => query(&self.search.read(cx).value(), None, skip),
        };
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
    fn change(&mut self, cars: Vec<Car>, request: impl FnOnce(Vec<Car>) -> Request, cx: &mut Context<Self>) {
        if cars != self.view.cars {
            self.keep_step();
            // the joints are told anew in a moment; until then those of before would stand at wrong places
            self.view.report.joints.clear();
            self.view.cars.clone_from(&cars);
        }
        self.send(request(cars), cx);
    }

    fn keep_step(&mut self) {
        self.untouched = false;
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
                        train.view.report.stand_on(train.room);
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

    /// Puts a vehicle into the train, with all which belongs to it.
    fn add(&mut self, vehicle: Fetched, place: Option<usize>, cx: &mut Context<Self>) {
        self.keep_step();
        let place = place.map(|place| beside_units(&self.view.cars, place));
        let request = Request::AddCar {
            cars: self.view.cars.clone(),
            vehicle: vehicle.id,
            skin: vehicle.skin,
            rest: vehicle.rest,
            place,
        };
        self.send(request, cx);
    }

    /// Moves a car before another one.
    fn carry(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(place) = move_car(&mut cars, from, to) {
            self.chosen = self.chosen.map(|_| place);
            self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
        }
    }

    fn shift(&mut self, place: usize, to_the_rear: bool, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(place) = shift_car(&mut cars, place, to_the_rear) {
            self.chosen = self.chosen.map(|_| place);
            self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
        }
    }

    fn remove(&mut self, place: usize, cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        remove_car(&mut cars, place);
        self.chosen = None;
        self.over = None;
        self.change(cars, |cars| Request::CoupleTrain { cars, keep: true }, cx);
    }

    fn turn_around(&mut self, place: usize, cx: &mut Context<Self>) {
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
    fn edit(&mut self, place: usize, change: impl FnOnce(&mut Car), cx: &mut Context<Self>) {
        let mut cars = self.view.cars.clone();
        if let Some(car) = cars.get_mut(place) {
            change(car);
            self.change(cars, |cars| Request::CheckTrain { cars }, cx);
        }
    }

    fn take_destination(&mut self, cx: &mut Context<Self>) {
        let Some(place) = self.chosen else {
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

    /// Shows what can be set for a car, or the shelves again.
    fn choose(&mut self, place: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = place;
        self.side.set_offset(gpui_kit::Point::default());
        let words = place
            .and_then(|place| self.view.cars.get(place)?.destination.clone())
            .unwrap_or_default();
        self.destination
            .update(cx, |state, cx| state.set_value(words, window, cx));
        cx.notify();
    }

    fn step_back(&mut self, cx: &mut Context<Self>) {
        if let Some(cars) = self.history.pop() {
            self.view.cars = cars;
            self.chosen = None;
            self.check(cx);
        }
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let typed = self.name.read(cx).value().trim().to_owned();
        if typed.is_empty() {
            self.desk.update(cx, |desk, cx| {
                desk.tell(Level::Warning, tr(cx, "train.name.missing"), cx);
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
                        desk.tell(Level::Note, words, cx);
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
            desk.show_choice(cx);
            desk.go(Screen::Drive, cx);
        });
    }

    fn keys(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        if stroke.modifiers.control && stroke.key == "z" {
            self.step_back(cx);
        } else if stroke.key == "escape" && self.chosen.is_some() {
            self.choose(None, window, cx);
        } else if stroke.key == "escape" && matches!(self.shown, Shown::Of(_)) {
            self.close_series(cx);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn type_of(&self, car: &Car) -> Option<&VehicleType> {
        self.types.get(&vehicle_id(&car.folder, &car.model))?.as_ref()
    }

    /// What a car is called: what its skin says, or its skin, or its type.
    fn title_of(&self, car: &Car) -> String {
        let skin = car.skin.as_deref().unwrap_or_default();
        let known = self.type_of(car).and_then(|vehicle| {
            let mut skins = vehicle.skins.iter();
            skins.find(|entry| entry.name.eq_ignore_ascii_case(skin))
        });
        let name = known
            .and_then(|entry| entry.info.as_ref())
            .map(|info| info.name.trim())
            .unwrap_or_default();
        if !name.is_empty() {
            name.to_owned()
        } else if skin.is_empty() {
            car.model.clone()
        } else {
            skin.to_owned()
        }
    }

    /// What can be done with the whole train.
    fn deeds(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let nothing = self.view.cars.is_empty();
        let wide = room(window, cx) >= BESIDE;
        div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(
                icon_button("undo", Icon::Undo, tr(cx, "train.undo"), cx)
                    .disabled(self.history.is_empty())
                    .on_click(cx.listener(|train, _, _, cx| train.step_back(cx))),
            )
            .child(
                icon_button("clear", Icon::Bin, tr(cx, "train.clear"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| {
                        train.chosen = None;
                        train.change(Vec::new(), |cars| Request::CheckTrain { cars }, cx);
                    })),
            )
            .child(
                div()
                    .w(u(if wide { 260.0 } else { 170.0 }))
                    .child(field("name", None, &self.name, window, cx)),
            )
            .child(
                button("save", Kind::Plain, None, tr(cx, "train.save"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| train.save(cx))),
            )
            .child(
                button("use", Kind::Go, None, tr(cx, "train.use"), cx)
                    .disabled(nothing)
                    .on_click(cx.listener(|train, _, _, cx| train.use_it(cx))),
            )
    }
}

impl Render for Train {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let deeds = self.deeds(window, cx);
        let rail = self.rail(window, cx);
        let below = match self.chosen.filter(|place| *place < self.view.cars.len()) {
            Some(place) => self.about(place, window, cx),
            None => self.shelves(window, cx),
        };
        let content = div().flex().flex_col().size_full().child(rail).child(below);
        div()
            .id("train")
            .size_full()
            .on_key_down(cx.listener(Self::keys))
            .child(page::work(tr(cx, "nav.train"), Some(any(deeds)), content))
    }
}
