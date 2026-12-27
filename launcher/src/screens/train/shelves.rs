// SPDX-License-Identifier: MPL-2.0
//! The vehicles there are, as they look: series on their shelves, the vehicles of a series, what fits the words which were typed, and the
//! trains the player has kept.

use std::time::Duration;

use gpui_kit::{canvas, fill, point, px, size};
use rsz_launcher_core::portraits::Wish;

use super::held::{InHand, Part};
use super::*;
use crate::stage::likeness::{HEIGHT, scale_for};
use crate::ui::choice::select;
use crate::ui::height;
use crate::ui::motion::appeared;
use crate::ui::rows::Rows;
use crate::ui::yard::Yard;

/// The column of the shelves, and the room beside it.
const SIDE: (f32, f32) = (220.0, 32.0);
/// From the edge of a stand to its vehicle and its words.
const INSET: f32 = 12.0;
/// Over the vehicles, between the rail and the words, and the words with the room below them: a name, and what there is to say about it.
const SPACES: (f32, f32, f32, f32) = (6.0, 10.0, 36.0, 18.0);
/// The scales vehicles are shown in, pixels for a metre.
const SCALES: (f32, f32) = (6.0, 12.0);
/// The height of a kept train, and of its vehicles in pixels for a metre.
const KEPT: (f32, f32) = (76.0, 7.0);
/// So many vehicles of a kept train are drawn: more have no room.
const MOST: usize = 14;
/// A length for a vehicle nobody can draw, m.
const UNKNOWN: f32 = 15.0;
/// Vehicles which were waited for need a moment to come.
const COMING: Duration = Duration::from_millis(220);

/// How large vehicles are shown, and how many beside each other.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measures {
    columns: usize,
    /// The width of a stand, and pixels for a metre.
    stand: f32,
    metre: f32,
    /// Whether there is a second line.
    told: bool,
}

impl Measures {
    /// For vehicles of this length in so much room.
    fn of(reach: f32, width: f32, told: bool) -> Self {
        let wanted = (reach * 10.0 + 2.0 * INSET).clamp(250.0, 460.0);
        let columns = (width / wanted).floor().max(1.0);
        let stand = width / columns;
        let metre = ((stand - 2.0 * INSET) / reach).clamp(SCALES.0, SCALES.1);
        Self {
            columns: columns as usize,
            stand,
            metre,
            told,
        }
    }

    /// From the top of a stand to its rail.
    fn rail(self) -> f32 {
        SPACES.0 + HEIGHT * self.metre
    }

    fn height(self) -> f32 {
        self.rail() + SPACES.1 + SPACES.2 + if self.told { SPACES.3 } else { 0.0 }
    }
}

/// The usual length of what is on a shelf, m. Longer ones are drawn smaller.
fn reach(shelf: Option<Shelf>) -> f32 {
    match shelf {
        Some(Shelf::Electric | Shelf::Diesel) => 21.0,
        Some(Shelf::Steam | Shelf::Wagons | Shelf::Others) => 23.0,
        Some(Shelf::Units) => 62.0,
        Some(Shelf::Coaches) | None => 27.0,
    }
}

fn shelf_name(shelf: Option<Shelf>) -> &'static str {
    match shelf {
        Some(Shelf::Electric) => "shelf.electric",
        Some(Shelf::Diesel) => "shelf.diesel",
        Some(Shelf::Steam) => "shelf.steam",
        Some(Shelf::Units) => "shelf.units",
        Some(Shelf::Coaches) => "shelf.coaches",
        Some(Shelf::Wagons) => "shelf.wagons",
        Some(Shelf::Others) => "shelf.others",
        None => "train.kept",
    }
}

/// What stands on one place of the yard.
struct Stand {
    /// Tells it from others.
    key: String,
    /// The one shown, or the example of a series.
    fetched: Fetched,
    wishes: Vec<Wish>,
    name: String,
    /// How many there are of a series.
    count: Option<usize>,
    /// Where it lives and who made it.
    about: String,
}

/// The vehicles of a hit as they stand in the window, the front on the right.
fn wishes(hit: &VehicleHit) -> Vec<Wish> {
    let one = |folder: &str, model: &str, skin: &str| Wish {
        folder: folder.to_owned(),
        model: model.to_owned(),
        skin: (!skin.is_empty()).then(|| skin.to_owned()),
        turned: true,
        ..Wish::default()
    };
    let rest = hit.rest.iter();
    std::iter::once(one(&hit.folder, &hit.model, &hit.skin.name))
        .chain(rest.map(|part| one(&part.folder, &part.model, &part.skin)))
        .collect()
}

/// One of several vehicles which stand behind each other.
#[derive(Clone)]
struct Stood {
    likeness: Likeness,
    /// Its right end behind the front of the first, m.
    front: f32,
    /// Its place among them.
    place: usize,
}

/// The pictures of vehicles which stand behind each other, as soon as all of them are there.
fn standing(
    likenesses: &Entity<Likenesses>,
    wishes: &[Wish],
    scale: f32,
    cx: &mut App,
) -> Option<Vec<Stood>> {
    likenesses.update(cx, |likenesses, cx| {
        let mut front = 0.0;
        let mut all = Some(Vec::with_capacity(wishes.len()));
        for (place, wish) in wishes.iter().enumerate() {
            let wish = Wish {
                scale,
                ..wish.clone()
            };
            // all are asked for, also when the first isn't there
            match likenesses.get(&wish, cx) {
                Known::Coming => all = None,
                Known::None => front += UNKNOWN,
                Known::There(likeness) => {
                    let length = likeness.length();
                    if let Some(all) = &mut all {
                        all.push(Stood {
                            likeness,
                            front,
                            place,
                        });
                    }
                    front += length;
                }
            }
        }
        all
    })
}

/// How long they are together.
fn length(standing: &[Stood]) -> f32 {
    standing
        .last()
        .map_or(0.0, |last| last.front + last.likeness.length())
}

impl Train {
    /// How many stands there are now.
    fn count(&self) -> usize {
        match (&self.shown, self.shelf) {
            (Shown::Series, Some(shelf)) => {
                let all = self.series.ready();
                all.map_or(0, |all| shelf.series(all).count())
            }
            (Shown::Series, None) => 0,
            _ => self.hits.ready().map_or(0, Vec::len),
        }
    }

    fn series_at(&self, place: usize) -> Option<&VehicleSeries> {
        match (&self.shown, self.shelf) {
            (Shown::Series, Some(shelf)) => shelf.series(self.series.ready()?).nth(place),
            _ => None,
        }
    }

    fn stand(&self, place: usize, cx: &App) -> Option<Stand> {
        let series = self.series_at(place);
        let hit = match series {
            Some(series) => &series.example,
            None => self.hits.ready()?.get(place)?,
        };
        let info = hit.skin.info.as_ref();
        let name = series.map(|series| series.name.clone()).unwrap_or_else(|| {
            let name = info.map(|info| info.name.trim()).unwrap_or_default();
            if name.is_empty() { &hit.skin.name } else { name }.to_owned()
        });
        let about = if series.is_some() {
            String::new()
        } else {
            let home = info.map(|info| info.location.trim()).unwrap_or_default();
            let author = info.map(|info| info.texture_author.trim()).unwrap_or_default();
            let author = (!author.is_empty()).then(|| trf(cx, "train.texture", &[("author", author)]));
            let home = (!home.is_empty()).then(|| home.to_owned());
            let all: Vec<String> = home
                .into_iter()
                .chain(author.map(|words| words.to_string()))
                .collect();
            all.join(" · ")
        };
        Some(Stand {
            key: format!("{}/{}", hit.id, hit.skin.name),
            fetched: Fetched::of(hit),
            wishes: wishes(hit),
            name,
            count: series.map(|series| series.count).filter(|count| *count > 1),
            about,
        })
    }

    /// A click on a stand: a series is opened, a vehicle goes to the end of the train.
    fn take(&mut self, place: usize, window: &Window, cx: &mut Context<Self>) {
        self.at = window.last_input_was_keyboard().then_some(place);
        if let Some(series) = self.series_at(place).filter(|series| series.count > 1).cloned() {
            self.open_series(series, cx);
        } else if let Some(stand) = self.stand(place, cx) {
            self.to_rear = true;
            self.add(stand.fetched, None, cx);
        }
    }

    pub(super) fn shelves(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let wide = room(window, cx) >= BESIDE;
        // while something is searched for, all shelves are
        let shown = (self.shown != Shown::Found).then_some(self.shelf);
        let shelves = self.series.ready().map(|all| {
            Shelf::ALL
                .into_iter()
                .filter(|shelf| shelf.series(all).next().is_some())
                .map(Some)
                .collect::<Vec<_>>()
        });
        let shelves = shelves.unwrap_or_else(|| self.shelf.map(Some).into_iter().collect());
        let shelves = shelves.into_iter().chain([None]);
        let shelves = shelves.map(|shelf| (shelf, tr(cx, shelf_name(shelf))));
        let search = field("vehicle-search", Some(Icon::Search), &self.search, window, cx);
        let this = cx.entity();
        let side = if wide {
            let open = move |shelf, window: &mut Window, cx: &mut App| {
                this.update(cx, |train, cx| train.open_shelf(shelf, window, cx));
            };
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(u(SIDE.0))
                .gap(u(12.0))
                .child(search)
                .child(
                    crate::ui::reveal(div(), &self.side)
                        .id("shelves")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&self.side)
                        .pb(u(16.0))
                        .child(page::parts("shelf", tr(cx, "train.shelf"), shelves, shown, open)),
                )
        } else {
            let open = move |shelf: &Option<Shelf>, window: &mut Window, cx: &mut App| {
                this.update(cx, |train, cx| train.open_shelf(*shelf, window, cx));
            };
            let list = select(
                "shelf",
                tr(cx, "train.shelf"),
                shelves.collect(),
                &self.shelf,
                open,
                cx,
            );
            div()
                .flex()
                .flex_none()
                .gap(u(8.0))
                .child(div().w(u(SIDE.0)).child(match &self.shown {
                    // the way back to the shelf stands where the shelf is chosen
                    Shown::Of(_) => any(self.head(cx).unwrap_or_else(div).pl(u(8.0))),
                    _ => any(list),
                }))
                .child(div().flex_1().child(search))
        };
        let width = room(window, cx) - 2.0 * 40.0 - if wide { SIDE.0 + SIDE.1 } else { 0.0 };
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(u(40.0))
            .pt(u(if height(window, cx) < LOW { 4.0 } else { 16.0 }))
            .map(|this| {
                if wide {
                    this.gap(u(SIDE.1))
                } else {
                    this.flex_col().gap(u(12.0))
                }
            })
            .child(side)
            .child(self.yard(width, wide, window, cx))
    }

    /// What is shown, where that is not a whole shelf, and the way back to it.
    fn head(&self, cx: &mut Context<Self>) -> Option<Div> {
        let count = self.count();
        let head = match &self.shown {
            Shown::Series => None,
            Shown::Of(series) => Some((
                series.name.clone().into(),
                trn(cx, "count.cars", self.total.max(count)),
                true,
            )),
            Shown::Found if self.hits.ready().is_none() => None,
            Shown::Found => Some((trn(cx, "count.cars", self.total), SharedString::default(), false)),
        };
        head.map(|(name, facts, back): (SharedString, SharedString, bool)| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(u(8.0))
                .h(u(36.0))
                .when(back, |this| {
                    this.child(
                        icon_button("back", Icon::Left, tr(cx, "train.back"), cx)
                            .ml(u(-8.0))
                            .on_click(cx.listener(|train, _, _, cx| train.close_series(cx))),
                    )
                })
                .when(!back, |this| this.pl(u(INSET)))
                .child(div().heading().child(text(name)))
                .child(div().data().text_color(ink(palette(cx).quiet)).child(text(facts)))
        })
    }

    /// What is on the shelf.
    fn yard(&mut self, width: f32, wide: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let place = div().flex().flex_col().flex_1().min_w_0().min_h_0();
        if (&self.shown, self.shelf) == (&Shown::Series, None) {
            return place.child(self.kept_trains(cx));
        }
        let fault = match (&self.shown, &self.series, &self.hits) {
            (Shown::Series, Load::Failed(fault), _) => Some(fault),
            (Shown::Of(_) | Shown::Found, _, Load::Failed(fault)) => Some(fault),
            _ => None,
        };
        if let Some(fault) = fault {
            let again = button("again", Kind::Plain, None, tr(cx, "again"), cx)
                .on_click(cx.listener(|train, _, _, cx| train.ask_series(cx)));
            return place.child(failed(fault, Some(again), cx));
        }
        if self.shown == Shown::Series && self.series.is_waiting() {
            return place.child(waiting(tr(cx, "train.reading"), None, cx));
        }
        let count = self.count();
        if count == 0 {
            // what is asked for comes in a moment: nothing flickers until then
            let none = self
                .hits
                .ready()
                .is_some()
                .then(|| empty(tr(cx, "train.none"), tr(cx, "train.none.about"), None, cx).px(u(INSET)));
            return place.children(none);
        }

        let shelf = match &self.shown {
            Shown::Series => self.shelf,
            Shown::Of(series) => Some(Shelf::of(series.kind)),
            Shown::Found => None,
        };
        let measures = Measures::of(reach(shelf), width, self.shown != Shown::Series);
        let (this, of_go, of_take) = (cx.entity(), cx.entity(), cx.entity());
        let label = match &self.shown {
            Shown::Series => tr(cx, shelf_name(self.shelf)),
            _ => tr(cx, "train.vehicles"),
        };
        let yard = Yard {
            id: "yard",
            label,
            count,
            columns: measures.columns,
            at: self.at.filter(|at| *at < count),
        };
        let yard = yard.show(
            &self.yard.0,
            &self.yard.1,
            move |place, window, cx| {
                this.update(cx, |train, cx| {
                    // the next ones are asked for before the end is in sight
                    if place + measures.columns * 4 >= count {
                        train.ask_more(cx);
                    }
                });
                let stand = this.read(cx).stand(place, cx);
                stand.map_or_else(
                    || any(div()),
                    |stand| any(one(&this, place, stand, measures, window, cx)),
                )
            },
            move |place, _, cx| {
                of_go.update(cx, |train, cx| {
                    train.at = Some(place);
                    cx.notify();
                });
            },
            move |place, window, cx| of_take.update(cx, |train, cx| train.take(place, window, cx)),
            cx,
        );
        let head = self.head(cx).filter(|_| wide);
        place
            .children(head.map(|head| head.mb(u(8.0))))
            .child(self.turned_to(yard, window, cx))
    }

    /// Another shelf comes up from a little below.
    fn turned_to(&self, yard: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let key = format!(
            "{:?} {}",
            self.shelf,
            match &self.shown {
                Shown::Series => String::new(),
                Shown::Of(series) => series.name.clone(),
                Shown::Found => "?".to_owned(),
            }
        );
        let came = if cx.reduce_motion() {
            1.0
        } else {
            appeared(("turned", hash(&key)), COMING, window, cx)
        };
        yard.opacity(came).top(u(8.0 * (1.0 - came)))
    }

    /// The next page of what is shown, if there is one.
    fn ask_more(&mut self, cx: &mut Context<Self>) {
        let there = self.hits.ready().map_or(0, Vec::len);
        if self.shown != Shown::Series && !self.more_asked && there > 0 && there < self.total {
            self.ask_hits(there, cx);
        }
    }

    fn kept_trains(&self, cx: &mut Context<Self>) -> AnyElement {
        let kept = match &self.kept {
            Load::Ready(kept) => kept,
            Load::Waiting => return any(waiting(tr(cx, "train.kept.reading"), None, cx)),
            Load::Failed(message) => return any(failed(message, None, cx)),
        };
        if kept.is_empty() {
            let (name, about) = (tr(cx, "train.kept.none"), tr(cx, "train.kept.none.about"));
            return any(empty(name, about, None, cx));
        }
        let (this, of_go, of_take) = (cx.entity(), cx.entity(), cx.entity());
        let rows = Rows {
            id: "kept",
            label: tr(cx, "train.kept"),
            count: kept.len(),
            chosen: self.at.filter(|at| *at < kept.len()),
            heading: None,
        };
        any(rows.show(
            &self.kept_list.0,
            &self.kept_list.1,
            move |place, window, cx| {
                let train = this
                    .read(cx)
                    .kept
                    .ready()
                    .and_then(|kept| kept.get(place))
                    .cloned();
                train.map_or_else(
                    || any(div()),
                    |train| any(kept_train(&this, place, &train, window, cx)),
                )
            },
            // a click puts it on the rail, the arrows only go along the list
            move |place, window, cx| {
                of_go.update(cx, |train, cx| {
                    train.at = Some(place);
                    if !window.last_input_was_keyboard() {
                        train.put_kept(place, window, cx);
                    }
                    cx.notify();
                });
            },
            move |place, window, cx| {
                of_take.update(cx, |train, cx| train.put_kept(place, window, cx));
            },
            cx,
        ))
    }

    fn put_kept(&mut self, place: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(train) = self.kept.ready().and_then(|kept| kept.get(place)).cloned() {
            self.begin(train.name, train.cars, window, cx);
        }
    }
}

fn hash(key: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash as _, Hasher as _};
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    hasher.finish()
}

/// A thin rail through the whole width, with vehicles on it. Those which were waited for come out of nothing.
fn on_rail(
    key: &str,
    vehicles: Option<Vec<Stood>>,
    (rail, metre): (f32, f32),
    right: impl Fn(f32, f32) -> f32 + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let there = vehicles.is_some();
    let waited = window.use_keyed_state(("waited", hash(key)), cx, |_, _| !there);
    let came = if there && *waited.read(cx) && !cx.reduce_motion() {
        appeared(("came", hash(key)), COMING, window, cx)
    } else {
        1.0
    };
    let line = ink(palette(cx).line);
    let place = || div().absolute().inset_0();
    div()
        .relative()
        .w_full()
        .h(px(rail + 2.0))
        .child(
            place().child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let factor = window.scale_factor();
                        let top = px(((f32::from(bounds.top()) + rail) * factor).round() / factor);
                        let line_of =
                            Bounds::new(point(bounds.left(), top), size(bounds.size.width, px(1.0)));
                        window.paint_quad(fill(line_of, line));
                    },
                )
                .size_full(),
            ),
        )
        .children(vehicles.map(|vehicles| {
            place().opacity(came).child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        let width = f32::from(bounds.size.width);
                        let right = f32::from(bounds.left()) + right(width, length(&vehicles) * metre);
                        for vehicle in &vehicles {
                            let right = right - vehicle.front * metre;
                            let rail = f32::from(bounds.top()) + rail;
                            vehicle.likeness.paint(right, rail, metre, window);
                        }
                    },
                )
                .size_full(),
            )
        }))
}

/// A stand of the yard: its vehicle on the rail, its name, and what there is to say about it.
fn one(
    of: &Entity<Train>,
    place: usize,
    stand: Stand,
    measures: Measures,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = palette(cx);
    let zoom = look(cx).scale;
    let train = of.read(cx);
    let (likenesses, track) = (train.likenesses.clone(), train.track.clone());
    let scale = scale_for(measures.metre * zoom, window.scale_factor());
    let vehicles = standing(&likenesses, &stand.wishes, scale, cx);
    // one longer than the stand is drawn smaller
    let long = vehicles.as_deref().map_or(0.0, length);
    let fits = (measures.stand - 2.0 * INSET) / long.max(1.0);
    let metre = measures.metre.min(fits) * zoom;
    let (rail, inset) = (measures.rail() * zoom, INSET * zoom);
    let parts = vehicles.clone().unwrap_or_default();
    let picture = on_rail(
        &stand.key,
        vehicles,
        (rail, metre),
        move |_, length| inset + length,
        window,
        cx,
    );
    let of = of.downgrade();
    div()
        .id(("take", place))
        .on_drag(
            Held::Vehicle(stand.fetched, f64::from(long)),
            move |_, taken, _, cx| {
                let right = inset + long * metre;
                let grip = (right - f32::from(taken.x)) / metre;
                let _gone = of.update(cx, |train, _| train.grip = grip);
                let parts = parts
                    .iter()
                    .filter_map(|part| {
                        Some(Part {
                            likeness: part.likeness.clone(),
                            wish: stand.wishes.get(part.place)?.clone(),
                            right: right - part.front * metre,
                        })
                    })
                    .collect();
                let (likenesses, track) = (likenesses.clone(), track.clone());
                cx.new(|_| InHand::new(parts, likenesses, (rail, metre), taken, track))
            },
        )
        .flex()
        .flex_col()
        .w_full()
        .h(u(measures.height()))
        .child(picture)
        .child(
            div()
                .flex()
                .flex_col()
                .px(u(INSET))
                .pt(u(SPACES.1))
                .child(
                    div()
                        .flex()
                        .gap(u(8.0))
                        .control()
                        .child(div().min_w_0().truncate().strong().child(silent(stand.name)))
                        .children(stand.count.map(|count| {
                            div()
                                .flex_none()
                                .text_color(ink(p.quiet))
                                .child(silent(count.to_string()))
                        })),
                )
                .when(measures.told, |this| {
                    let about = silent(stand.about);
                    this.child(div().truncate().note().text_color(ink(p.soft)).child(about))
                }),
        )
}

/// A kept train: its name, and the train itself.
fn kept_train(
    of: &Entity<Train>,
    place: usize,
    train: &SavedTrain,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let p = palette(cx);
    let zoom = look(cx).scale;
    let likenesses = of.read(cx).likenesses.clone();
    let wishes: Vec<Wish> = train.cars.iter().take(MOST).map(|car| wish(car, true)).collect();
    let scale = scale_for(KEPT.1 * zoom, window.scale_factor());
    let vehicles = standing(&likenesses, &wishes, scale, cx);
    let language = look(cx).language;
    let day = format::day(
        train.at,
        format::now(),
        language,
        &tr(cx, "today"),
        &tr(cx, "yesterday"),
    );
    let facts = format!("{} · {day}", trn(cx, "count.cars", train.cars.len()));
    let margin = 16.0 * zoom;
    let picture = on_rail(
        &train.id,
        vehicles,
        ((KEPT.0 - 18.0) * zoom, KEPT.1 * zoom),
        move |width, _| width - margin,
        window,
        cx,
    );
    let of = of.clone();
    div()
        .flex()
        .items_center()
        .gap(u(16.0))
        .h(u(KEPT.0))
        .pl(u(INSET))
        .pr(u(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .w(u(220.0))
                .child(
                    div()
                        .truncate()
                        .control()
                        .strong()
                        .child(silent(train.name.clone())),
                )
                .child(
                    div()
                        .truncate()
                        .note()
                        .text_color(ink(p.soft))
                        .child(silent(facts)),
                ),
        )
        .child(div().flex_1().h_full().min_w_0().overflow_hidden().child(picture))
        .child(
            icon_button(("forget", place), Icon::Bin, tr(cx, "train.forget.yes"), cx).on_click(
                move |_, _, cx| {
                    cx.stop_propagation();
                    of.update(cx, |train, cx| train.forget(place, cx));
                },
            ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicles_have_room_in_every_window() {
        for width in [640.0, 948.0, 1588.0, 2200.0] {
            for shelf in Shelf::ALL.into_iter().map(Some).chain([None]) {
                let measures = Measures::of(reach(shelf), width, true);
                assert!(
                    measures.stand >= 250.0 && measures.stand <= width,
                    "{width} {shelf:?}"
                );
                assert!(measures.metre >= SCALES.0 && measures.metre <= SCALES.1);
                assert!((measures.stand * measures.columns as f32 - width).abs() < 0.1);
            }
        }
        // more of them in a larger window, and not larger ones only
        let one = |width| Measures::of(reach(Some(Shelf::Electric)), width, false).columns;
        assert!(one(1588.0) > one(948.0));
    }
}
