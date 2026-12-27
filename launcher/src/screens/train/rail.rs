// SPDX-License-Identifier: MPL-2.0
//! The train on its rail. A car is taken with the mouse and put down where it is to stand; the others make room and close up. Under the
//! rail are the joints, the names, and in one line what the train weighs and what is wrong with it.

use gpui_kit::base::{Button, Popover, Scrollbar, ScrollbarAxis};
use gpui_kit::{Anchor, DragMoveEvent, Role, canvas, fill, point, px, size};
use rsz_launcher_core::train::{Joint, couplings};

use super::held::{InHand, Part, Track};
use super::*;
use crate::logic::train::{
    lengths, notices, place_at, scale, stand, toggle_coupling, worst_of_car, worst_of_joint,
};
use crate::stage::likeness::{HEIGHT, scale_for};
use crate::theme::Palette;
use crate::ui::choice::switch;
use crate::ui::motion::since;
use crate::ui::states::{level, notice, notices as reports};
use crate::ui::{floating, height, lamp, ring};

/// From the front of the train to the edge of the window.
const MARGIN: f32 = 56.0;
/// Under the top of the rail: the sleepers, the joints and the names; and the line which tells of the train. Less in a low window.
const UNDER: (f32, f32) = (44.0, 48.0);
const UNDER_LOW: (f32, f32) = (36.0, 36.0);
/// A car on its way to another place, and one which rolls in, need so many seconds.
const SETTLE: (f32, f32) = (0.42, 0.9);
/// A name stands under each car which is so long on the screen.
const NAMED: f32 = 104.0;
/// What is held so near to an end of the window pulls the rail along, at most so fast, in pixels and pixels a second.
const EDGE: f32 = 90.0;
const SPEED: f32 = 900.0;
/// So many notices are listed. A train with more has the same one many times.
const NOTICES: usize = 40;

/// A car as it is painted: how it looks, where its front is, and how long it is, in metres.
type Painted = (Option<Likeness>, bool, f32, f32);

struct Picture {
    cars: Vec<Painted>,
    /// The front and the rear of the chosen one.
    chosen: Option<(f32, f32)>,
    /// Pixels for a metre, from the top to the rail, and from the front to the right edge.
    metre: f32,
    rail: f32,
    margin: f32,
}

impl Picture {
    fn paint(self, place: Bounds<Pixels>, window: &mut Window, p: &Palette) {
        let factor = window.scale_factor();
        let whole = |value: f32| px((value * factor).round() / factor);
        let front = f32::from(place.right()) - self.margin;
        let rail = f32::from(place.top()) + self.rail;
        let seen = window.content_mask().bounds;
        let gap = (0.6 * self.metre).max(5.0);
        // they lie still while the list is pulled along: counted from the front of the train
        let first = ((front - f32::from(seen.right())) / gap).floor();
        let mut x = front - first * gap;
        while x > f32::from(seen.left()) - gap {
            let sleeper = Bounds::new(point(px(x), whole(rail) + px(3.0)), size(px(gap * 0.42), px(2.0)));
            window.paint_quad(fill(sleeper, ink(p.line)));
            x -= gap;
        }
        let line = Bounds::new(point(seen.left(), whole(rail)), size(seen.size.width, px(2.0)));
        window.paint_quad(fill(line, ink(p.quiet)));
        for (likeness, missing, at, length) in &self.cars {
            let right = front - at * self.metre;
            if let Some(likeness) = likeness {
                likeness.paint(right, rail, self.metre, window);
            } else if *missing {
                // nobody can draw it, and it is there all the same
                let (width, high) = ((length - 1.2) * self.metre, 3.0 * self.metre);
                let corner = point(
                    px(right - width - 0.6 * self.metre),
                    px(rail - high - 0.9 * self.metre),
                );
                let body = Bounds::new(corner, size(px(width.max(1.0)), px(high)));
                window.paint_quad(fill(body, ink(p.chosen)).corner_radii(px(3.0)));
            }
        }
        if let Some((from, to)) = self.chosen {
            let (right, left) = (front - from * self.metre, front - to * self.metre);
            let mark = Bounds::new(
                point(px(left + 3.0), whole(rail) + px(8.0)),
                size(px((right - left - 6.0).max(2.0)), px(3.0)),
            );
            window.paint_quad(fill(mark, ink(p.ink)).corner_radii(px(1.5)));
        }
    }
}

/// What a car is known by while it moves. A scenery may have several without a name.
fn known_by(car: &Car, place: usize) -> String {
    if car.name.is_empty() {
        format!("#{place}")
    } else {
        car.name.clone()
    }
}

fn under(window: &Window, cx: &App) -> (f32, f32) {
    if height(window, cx) < LOW {
        UNDER_LOW
    } else {
        UNDER
    }
}

impl Train {
    /// How far everything is on its way. Gives whether something still moves.
    fn go_on(&mut self, fronts: &[f64], lengths: &[f64], metre: f32, step: f32, still: bool) -> bool {
        let mut moves = false;
        let mut spring = |spring: &mut Spring, goal: f32, settle: f32, hair: f32| {
            spring.go(goal, settle, step);
            if still || spring.is_at(goal, hair) {
                *spring = Spring::resting(goal);
            } else {
                moves = true;
            }
        };
        spring(
            self.metre.get_or_insert(Spring::resting(metre)),
            metre,
            SETTLE.0,
            0.002,
        );
        let whole = self.ways.is_empty();
        let mut ways = HashMap::with_capacity(self.view.cars.len());
        for (place, (car, front)) in self.view.cars.iter().zip(fronts).enumerate() {
            let (key, goal) = (known_by(car, place), *front as f32);
            let mut way = self.ways.remove(&key).unwrap_or_else(|| {
                // a new one comes from where it was dropped, or rolls up from the rear
                let (from, settle) = match (whole, self.landing) {
                    (true, _) => (goal + 34.0, SETTLE.1),
                    (false, Some(at)) => (at, SETTLE.0),
                    (false, None) => (goal + 7.0, SETTLE.1 * 0.7),
                };
                Way {
                    front: Spring::resting(from),
                    settle,
                }
            });
            spring(&mut way.front, goal, way.settle, 0.01);
            if way.front == Spring::resting(goal) {
                way.settle = SETTLE.0;
            }
            ways.insert(key, way);
        }
        self.ways = ways;
        if !self.view.cars.is_empty() {
            self.landing = None;
        }
        let chosen = self.chosen.and_then(|place| {
            let front = *fronts.get(place)? as f32;
            Some((front, front + *lengths.get(place)? as f32))
        });
        self.marked = chosen.map(|(front, rear)| {
            let there = (Spring::resting(front), Spring::resting(rear));
            let (mut one, mut other) = self.marked.unwrap_or(there);
            let back = front > one.at;
            let (quick, slow) = (0.17, 0.30);
            spring(&mut one, front, if back { slow } else { quick }, 0.01);
            spring(&mut other, rear, if back { quick } else { slow }, 0.01);
            (one, other)
        });
        moves
    }

    /// The pictures of the cars. Until one of the right scale is there, the one before stays.
    fn looks(&mut self, scale: f32, cx: &mut Context<Self>) -> Vec<(Option<Likeness>, bool)> {
        let wishes = self.view.cars.iter().map(|car| {
            let mut wish = wish(car, true);
            wish.scale = scale;
            wish
        });
        let wishes: Vec<_> = wishes.collect();
        let known: Vec<Known> = self.likenesses.update(cx, |likenesses, cx| {
            let known = wishes.iter().map(|wish| likenesses.get(wish, cx));
            known.collect()
        });
        let mut looks = HashMap::with_capacity(known.len());
        let cars = self.view.cars.iter().enumerate();
        let all = cars.zip(known).map(|((place, car), known)| {
            let key = known_by(car, place);
            match known {
                Known::There(likeness) => {
                    looks.insert(key, likeness.clone());
                    (Some(likeness), false)
                }
                Known::Coming => {
                    let like = || self.likenesses.read(cx).like(wishes.get(place)?);
                    let before = self.looks.remove(&key).or_else(like);
                    if let Some(before) = &before {
                        looks.insert(key, before.clone());
                    }
                    (before, false)
                }
                Known::None => (None, true),
            }
        });
        let all = all.collect();
        self.looks = looks;
        all
    }

    /// The metres behind the front of the train under the pointer.
    fn metres_at(&self, x: Pixels) -> f32 {
        let track = self.track.get();
        // the train goes on beyond the edge of the window
        let front =
            f32::from(track.bounds.right()) - self.margin + self.outside + f32::from(self.strip.offset().x);
        (front - f32::from(x)) / track.metre.max(0.1)
    }

    /// Something is held over the rail, or beside it.
    fn hold(&mut self, held: &Held, x: Option<Pixels>, cx: &mut Context<Self>) {
        let mut lengths = lengths(&self.view);
        let (lifted, room) = match held {
            Held::Car(place) => {
                let unit = unit_at(&self.view.cars, *place);
                let room = lengths.get(unit.clone()).map(|unit| unit.iter().sum());
                (unit, room.unwrap_or_default())
            }
            Held::Vehicle(_, length) => (0..0, *length),
        };
        if let Some(lifted) = lengths.get_mut(lifted.clone()) {
            lifted.fill(0.0);
        }
        self.held = x.map(|_| held.clone());
        let gap = x.map(|x| {
            // the middle of what is held says where it goes, not the point it was taken at
            let middle = f64::from(self.metres_at(x) - self.grip) + room / 2.0;
            (beside_units(&self.view.cars, place_at(&lengths, middle)), room)
        });
        if (&self.lifted, self.gap) != (&lifted, gap) {
            (self.lifted, self.gap) = (lifted, gap);
            cx.notify();
        }
    }

    /// What is held is put down on the rail.
    fn put_down(&mut self, held: &Held, x: Pixels, cx: &mut Context<Self>) {
        self.hold(held, Some(x), cx);
        self.held = None;
        let at = self.metres_at(x) - self.grip;
        let gap = self.gap.take();
        match held {
            Held::Car(place) => {
                let mut front = at;
                let lengths = lengths(&self.view);
                for place in std::mem::take(&mut self.lifted) {
                    let key = self.view.cars.get(place).map(|car| known_by(car, place));
                    if let Some(way) = key.and_then(|key| self.ways.get_mut(&key)) {
                        way.front = Spring::resting(front);
                    }
                    front += lengths.get(place).copied().unwrap_or_default() as f32;
                }
                if let Some((to, _)) = gap {
                    self.carry(*place, to, cx);
                }
            }
            Held::Vehicle(fetched, _) => {
                self.landing = Some(at);
                self.add(fetched.clone(), gap.map(|(to, _)| to), cx);
            }
        }
        cx.notify();
    }

    /// The rail with the train, and the line which tells of it.
    pub(super) fn rail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        if !cx.has_active_drag() {
            (self.lifted, self.gap, self.held) = (0..0, None, None);
        }
        let zoom = look(cx).scale;
        let wide = room(window, cx);
        let high = (height(window, cx) * 0.2).clamp(72.0, 184.0);
        let (under, _) = under(window, cx);
        let lengths = lengths(&self.view);
        let goal = scale(&lengths, wide - 2.0 * MARGIN, ((high - 8.0) / HEIGHT).min(26.0));
        let fronts = stand(&lengths, self.lifted.clone(), self.gap);
        let still = cx.reduce_motion();
        let step = since(&mut self.last, cx.background_executor().now());
        if self.go_on(&fronts, &lengths, goal, step, still) {
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        let metre = self.metre.map_or(goal, |metre| metre.at);
        self.margin = MARGIN * zoom;

        // pulled along when it is longer than the window; its front keeps its place when cars are put to the rear
        let total = lengths.iter().sum::<f64>() as f32 + self.gap.map_or(0.0, |(_, room)| room as f32);
        let strip = (total * metre + 2.0 * MARGIN).max(wide);
        let over = (strip - wide) * zoom;
        if (over - self.outside).abs() > 0.01 {
            let offset = self.strip.offset();
            self.strip
                .set_offset(point(offset.x - px(over - self.outside), offset.y));
            self.outside = over;
        }

        self.pull_along(over, step, still, window, cx);

        // asked for in steps, so that not every wagon more has them all drawn anew
        let steps = 4.0;
        let wanted = scale_for((goal * zoom * window.scale_factor() / steps).ceil() * steps, 1.0);
        let looks = self.looks(wanted, cx);
        let at = |place: usize, car: &Car| {
            let way = self.ways.get(&known_by(car, place));
            way.map_or(0.0, |way| way.front.at)
        };
        let cars = self.view.cars.iter().zip(&looks).zip(&lengths).enumerate();
        let cars = cars
            .filter(|(place, _)| !self.lifted.contains(place))
            .map(|(place, ((car, (likeness, missing)), length))| {
                (likeness.clone(), *missing, at(place, car), *length as f32)
            })
            .collect();
        let picture = Picture {
            cars,
            chosen: self
                .marked
                .filter(|_| self.lifted.is_empty())
                .map(|(front, rear)| (front.at, rear.at)),
            metre: metre * zoom,
            rail: high * zoom,
            margin: self.margin,
        };
        let scene = canvas(
            move |_, _, _| picture,
            |bounds, picture, window, cx| picture.paint(bounds, window, &palette(cx)),
        );

        let place_of = |front: f64, length: f64| {
            (
                strip - MARGIN - (front + length) as f32 * metre,
                length as f32 * metre,
            )
        };
        let count = self.view.cars.len();
        let mut parts = Vec::with_capacity(count * 2);
        for (place, (front, length)) in fronts.iter().zip(&lengths).enumerate() {
            let (left, width) = place_of(*front, *length);
            parts.push(any(self
                .car(place, &looks, &lengths, (metre * zoom, high), cx)
                .absolute()
                .left(u(left))
                .top_0()
                .w(u(width))
                .h(u(high + 14.0))));
            if !cx.has_active_drag() {
                parts.push(any(self
                    .name_of(place, width, cx)
                    .top(u(high + 14.0))
                    .left(u(left))));
                if place + 1 < count {
                    parts.push(any(div()
                        .absolute()
                        .left(u(left - 13.0))
                        .top(u(high + 12.0))
                        .child(self.joint(place, cx))));
                }
            }
        }
        let moved = cx.listener(|train, event: &DragMoveEvent<Held>, _, cx| {
            let over = event.bounds.contains(&event.event.position);
            let held = event.drag(cx).clone();
            train.hold(&held, over.then_some(event.event.position.x), cx);
        });
        let strip = div()
            .relative()
            .flex_none()
            .w(u(strip))
            .h_full()
            .child(scene.absolute().size_full())
            .children(parts);
        let nothing = (count == 0 && self.gap.is_none()).then(|| {
            div()
                .absolute()
                .inset_0()
                .pb(u(under + 14.0))
                .flex()
                .flex_col()
                .items_center()
                .justify_end()
                .child(div().lead().strong().child(text(tr(cx, "train.empty"))))
                .child(faint(tr(cx, "train.empty.about"), cx))
        });
        let (track, metre, rail) = (self.track.clone(), metre * zoom, high * zoom);
        let place = canvas(
            move |bounds, _, _| {
                track.set(Track {
                    bounds,
                    rail,
                    metre,
                    scale: wanted,
                });
            },
            |_, (), _, _| (),
        );
        // what gets the keyboard comes into sight
        let handle = Rc::new(self.strip.clone());
        let track = Scrollbar::bind_scroll_parent(div(), handle, ScrollbarAxis::Horizontal)
            .id("track")
            .role(Role::Group)
            .aria_label(trn(cx, "count.cars", count))
            .flex()
            .flex_none()
            .w_full()
            .h(u(high + under))
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .on_drag_move(moved)
            .on_drop(cx.listener(|train, held: &Held, window, cx| {
                train.put_down(held, window.mouse_position().x, cx);
            }))
            .child(strip);
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .child(
                div()
                    .relative()
                    .w_full()
                    .child(place.absolute().size_full())
                    .child(track)
                    .children(nothing),
            )
            .child(self.line(window, cx))
    }

    /// A rail longer than the window goes along: to a new vehicle at the rear, and under what is held near an end of the window.
    fn pull_along(&mut self, over: f32, step: f32, still: bool, window: &mut Window, cx: &mut Context<Self>) {
        let offset = self.strip.offset();
        if std::mem::take(&mut self.to_rear) && over > 0.0 {
            self.slide = Some(Spring::resting(f32::from(offset.x)));
        }
        if let Some(slide) = &mut self.slide {
            slide.go(0.0, SETTLE.0, step);
            if still || slide.is_at(0.0, 0.5) {
                self.strip.set_offset(point(px(0.0), offset.y));
                self.slide = None;
            } else {
                self.strip.set_offset(point(px(slide.at), offset.y));
                window.request_animation_frame();
            }
        }
        let Some(held) = self.held.clone().filter(|_| over > 0.0) else {
            return;
        };
        let (track, x) = (self.track.get(), window.mouse_position().x);
        let near = |distance: Pixels| (1.0 - f32::from(distance) / EDGE).clamp(0.0, 1.0);
        let push = near(x - track.bounds.left()) - near(track.bounds.right() - x);
        let to = (f32::from(offset.x) + push * SPEED * step).clamp(-over, 0.0);
        if (to - f32::from(offset.x)).abs() > 0.01 {
            self.strip.set_offset(point(px(to), offset.y));
            self.hold(&held, Some(x), cx);
            window.request_animation_frame();
        }
    }

    /// The place of a car: a press shows its settings, a pull takes it.
    fn car(
        &self,
        place: usize,
        looks: &[(Option<Likeness>, bool)],
        lengths: &[f64],
        (metre, high): (f32, f32),
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let p = palette(cx);
        let zoom = look(cx).scale;
        let Some(car) = self.view.cars.get(place) else {
            return div().id(("carry", place));
        };
        let name = self.title_of(car);
        let of = trf(
            cx,
            "train.car",
            &[("place", &(place + 1).to_string()), ("name", &name)],
        );
        let worst = worst_of_car(&self.view, place).filter(|worst| *worst != Level::Note);
        let said = match worst {
            Some(worst) => format!("{of}, {}", level(worst, cx).2),
            None => of.to_string(),
        };
        // the whole unit is taken, each vehicle seen from the place of this one
        let unit = unit_at(&self.view.cars, place);
        let before = |to: usize| {
            lengths
                .get(unit.start..to)
                .map_or(0.0, |part| part.iter().sum::<f64>()) as f32
        };
        let width = lengths.get(place).copied().unwrap_or_default() as f32 * metre;
        let own = before(place);
        let parts: Vec<_> = unit
            .clone()
            .filter_map(|other| {
                Some(Part {
                    likeness: looks.get(other)?.0.clone()?,
                    wish: wish(self.view.cars.get(other)?, true),
                    right: width + (own - before(other)) * metre,
                })
            })
            .collect();
        let (this, track) = (cx.entity().downgrade(), self.track.clone());
        let likenesses = self.likenesses.clone();
        div()
            .id(("carry", place))
            .on_hover(cx.listener(move |train, over: &bool, _, cx| {
                if *over {
                    train.over = Some(place);
                } else if train.over == Some(place) {
                    train.over = None;
                }
                cx.notify();
            }))
            .on_drag(Held::Car(place), move |_, taken, _, cx| {
                let grip = own + (width - f32::from(taken.x)) / metre;
                let _gone = this.update(cx, |train, _| train.grip = grip);
                let parts = parts.clone();
                let (likenesses, track) = (likenesses.clone(), track.clone());
                cx.new(|_| InHand::new(parts, likenesses, (high * zoom, metre), taken, track))
            })
            .on_key_down(cx.listener(move |train, event: &KeyDownEvent, window, cx| {
                train.car_keys(place, event, window, cx);
            }))
            .child(
                Button::new(("car", place))
                    .accessibility_label(said)
                    .selected(self.chosen == Some(place))
                    .size_full()
                    .rounded(u(4.0))
                    .cursor_pointer()
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_click(cx.listener(move |train, _, window, cx| {
                        let again = train.chosen == Some(place);
                        train.choose((!again).then_some(place), window, cx);
                    })),
            )
    }

    /// The name under a car: under each where there is room, else under the one the pointer is at or which is chosen.
    fn name_of(&self, place: usize, width: f32, cx: &App) -> Div {
        let p = palette(cx);
        let shown = self.over.or(self.chosen) == Some(place);
        let roomy = width >= NAMED;
        let Some(car) = self.view.cars.get(place).filter(|_| shown || roomy) else {
            return div();
        };
        // a longer one goes over its neighbours
        let more = if shown && !roomy { 160.0 } else { 0.0 };
        div()
            .absolute()
            .ml(u(-more))
            .w(u(width + 2.0 * more))
            .px(u(16.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .note()
                    .text_color(ink(if shown { p.ink } else { p.quiet }))
                    .when(more > 0.0, |this| this.px(u(6.0)).bg(ink(p.ground)))
                    .child(silent(self.title_of(car))),
            )
    }

    /// The keys of a car: the arrows go along the train as it is seen, with Alt they move the car.
    fn car_keys(&mut self, place: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        // the front is on the right
        let to_the_rear = stroke.key == "left";
        match stroke.key.as_str() {
            "left" | "right" if stroke.modifiers.alt => self.shift(place, to_the_rear, cx),
            "left" | "right" => {
                let next = if to_the_rear {
                    Some(place + 1).filter(|next| *next < self.view.cars.len())
                } else {
                    place.checked_sub(1)
                };
                let Some(next) = next else { return };
                if self.chosen.is_some() {
                    self.choose(Some(next), window, cx);
                }
                self.over = Some(next);
                // the joint is between them
                for _ in 0..2 {
                    if to_the_rear {
                        window.focus_next(cx);
                    } else {
                        window.focus_prev(cx);
                    }
                }
            }
            "delete" | "backspace" => self.remove(place, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The joint behind a car: a dot, and what it is coupled with when it is pressed.
    fn joint(&self, place: usize, cx: &mut Context<Self>) -> Popover {
        let p = palette(cx);
        let worst = worst_of_joint(&self.view, place).filter(|worst| *worst != Level::Note);
        let apart = self.view.cars.get(place).is_some_and(|car| car.coupling == 0);
        let (colour, word) = match worst {
            Some(worst) => {
                let (_, colour, word) = level(worst, cx);
                (colour, word)
            }
            None if apart => (p.soft, tr(cx, "joint.apart")),
            None => (p.quiet, tr(cx, "joint.fine")),
        };
        let name = self.joint_name(place, cx);
        let of = cx.entity();
        let trigger = Button::new(("joint", place))
            .accessibility_label(format!("{name}, {word}"))
            .size(u(26.0))
            .rounded_full()
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .child(
                div()
                    .size(u(if worst.is_some() { 8.0 } else { 6.0 }))
                    .rounded_full()
                    .map(|this| {
                        if apart && worst.is_none() {
                            this.border_1().border_color(ink(colour))
                        } else {
                            this.bg(ink(colour))
                        }
                    }),
            );
        Popover::new(("joint-of", place))
            .anchor(Anchor::TopCenter)
            .offset(px(6.0))
            .trigger(trigger)
            .content(move |_, _, cx| {
                let content = of.update(cx, |train, cx| train.about_joint(place, cx));
                floating(cx).child(content)
            })
    }

    fn joint_name(&self, place: usize, cx: &App) -> SharedString {
        let name = |place: usize| {
            let car = self.view.cars.get(place);
            car.map(|car| self.title_of(car)).unwrap_or_default()
        };
        trf(
            cx,
            "train.joint",
            // as they stand in the window: the front of the train is on the right
            &[("one", &name(place + 1)), ("other", &name(place))],
        )
    }

    fn about_joint(&self, place: usize, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let joint: Joint = self.view.report.joints.get(place).cloned().unwrap_or_default();
        let coupling = self.view.cars.get(place).map_or(0, |car| car.coupling);
        let parts: Vec<_> = couplings()
            .into_iter()
            .filter(|(bit, _)| (joint.possible | coupling) & bit != 0)
            .map(|(bit, message)| {
                let (this, joint) = (cx.entity(), joint.clone());
                switch(
                    ("part", u64::from(bit)),
                    message.text(language).to_owned().into(),
                    coupling & bit != 0,
                    move |_, _, cx| {
                        this.update(cx, |train, cx| {
                            let mut cars = train.view.cars.clone();
                            toggle_coupling(&mut cars, place, bit, &joint);
                            train.change(cars, |cars| Request::CheckTrain { cars }, cx);
                        });
                    },
                    cx,
                )
            })
            .collect();
        let suggested = joint.suggested;
        div()
            .flex()
            .flex_col()
            .w(u(388.0))
            .p(u(16.0))
            .gap(u(8.0))
            .child(div().control().strong().child(text(self.joint_name(place, cx))))
            .children(reports("joint-notices", &joint.notices, cx))
            .when(parts.is_empty(), |this| {
                this.child(faint(tr(cx, "joint.nothing"), cx))
            })
            .child(div().flex().flex_col().children(parts))
            .child(
                div()
                    .flex()
                    .gap(u(8.0))
                    .child(
                        button("as-usual", Kind::Plain, None, tr(cx, "joint.usual"), cx)
                            .disabled(coupling == suggested)
                            .on_click(cx.listener(move |train, _, _, cx| {
                                train.edit(place, |car| car.coupling = suggested, cx);
                            })),
                    )
                    .child(
                        button("couple", Kind::Quiet, None, tr(cx, "train.couple"), cx).on_click(
                            cx.listener(|train, _, _, cx| {
                                let cars = train.view.cars.clone();
                                train.change(cars, |cars| Request::CoupleTrain { cars, keep: false }, cx);
                            }),
                        ),
                    ),
            )
    }

    /// What the train is, and what is wrong with it.
    fn line(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let report = &self.view.report;
        let count = self.view.cars.len();
        let mut facts = Vec::new();
        if count > 0 {
            facts.push(trn(cx, "count.cars", count).to_string());
            facts.push(format::metres(report.length, language));
            facts.push(format::tonnes(report.mass + report.load, language));
            if report.power > 0.0 {
                facts.push(format::with_unit(report.power, 0, "kW", language));
            }
            if let Some(speed) = report.max_speed {
                facts.push(format::with_unit(speed, 0, "km/h", language));
            }
        }
        let holds = cx.has_active_drag() && !self.lifted.is_empty();
        let state = if holds {
            Some(any(faint(tr(cx, "train.drop"), cx)))
        } else {
            (count > 0).then(|| self.state(room(window, cx) * 0.45 - 60.0, cx))
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(u(24.0))
            .h(u(under(window, cx).1))
            .px(u(40.0))
            .child(
                div()
                    .flex_none()
                    .data()
                    .text_color(ink(p.soft))
                    .child(text(facts.join(" · "))),
            )
            .children(state)
    }

    fn state(&self, most: f32, cx: &mut Context<Self>) -> AnyElement {
        let (language, p) = (look(cx).language, palette(cx));
        let all = notices(&self.view);
        let bad = all.iter().filter(|(level, ..)| *level != Level::Note).count();
        let Some((worst, _, first)) = all.first().filter(|_| bad > 0) else {
            return any(div()
                .flex()
                .items_center()
                .gap(u(10.0))
                .control()
                .child(lamp(p.clear, 1.0).size(u(10.0)))
                .child(text(tr(cx, "train.good"))));
        };
        let (_, colour, word) = level(*worst, cx);
        // the first sentence says what it is; what to do about it is in the list
        let words = first.text(language);
        let words = words.split_once(". ").map_or(words, |(first, _)| first);
        let words = SharedString::from(words.trim_end_matches('.').to_owned());
        let more = (bad > 1).then(|| trf(cx, "train.more", &[("count", &(bad - 1).to_string())]));
        let trigger = Button::new(("state", 0_usize))
            .accessibility_label(format!("{word}, {words}"))
            .gap(u(10.0))
            .h(u(36.0))
            .px(u(12.0))
            .mr(u(-12.0))
            .rounded(u(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .control()
            .child(lamp(colour, 1.0).size(u(10.0)))
            .child(div().max_w(u(most)).truncate().child(silent(words)))
            .children(more.map(|more| div().flex_none().text_color(ink(p.soft)).child(silent(more))));
        let of = cx.entity();
        any(div().flex_none().child(
            Popover::new("state-of")
                .anchor(Anchor::TopRight)
                .offset(px(4.0))
                .trigger(trigger)
                .content(move |_, _, cx| {
                    let state = cx.entity();
                    let content = of.update(cx, |train, cx| train.all_notices(&state, cx));
                    floating(cx).child(content)
                }),
        ))
    }

    /// Everything there is to say. A press goes to the car it is about.
    fn all_notices(
        &self,
        popover: &Entity<gpui_kit::base::PopoverState>,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<Div> {
        let (language, p) = (look(cx).language, palette(cx));
        let rows =
            notices(&self.view)
                .into_iter()
                .take(NOTICES)
                .enumerate()
                .map(|(place, (of, about, message))| {
                    let words = message.text(language).to_owned();
                    let row = div().w_full().child(notice(of, words.clone(), cx));
                    let About::Car(car) = about else {
                        return any(div().id(("about", place)).p(u(10.0)).child(row));
                    };
                    let popover = popover.clone();
                    any(Button::new(("about", place))
                        .accessibility_label(words)
                        .w_full()
                        .justify_start()
                        .p(u(10.0))
                        .rounded(u(6.0))
                        .cursor_pointer()
                        .hover(move |style| style.bg(ink(p.hover)))
                        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.raised)))
                        .on_click(cx.listener(move |train, _, window, cx| {
                            train.choose(Some(car), window, cx);
                            popover.update(cx, |popover, cx| popover.dismiss(window, cx));
                        }))
                        .child(row))
                });
        div()
            .id("notices")
            .flex()
            .flex_col()
            .w(u(440.0))
            .max_h(u(420.0))
            .overflow_y_scroll()
            .p(u(6.0))
            .children(rows.collect::<Vec<_>>())
    }
}
