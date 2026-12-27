// SPDX-License-Identifier: MPL-2.0
//! The train on the rail: every vehicle as it is, drawn by our own engine from the side. A page says where the rail lies and how large the
//! train is; going to another page, the train goes there.

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    Asset as _, Bounds, Context, Corners, ImgResourceLoader, Pixels, RenderImage, Resource, Window, canvas,
    div, fill, linear_color_stop, linear_gradient, point, px, size,
};
use rsz_launcher_core::launcher::{Cancel, Request, Response};
use rsz_launcher_core::portraits::{Portrait, Wish};
use rsz_launcher_core::train::Car;

use crate::answer;
use crate::ask::job;
use crate::backend::Backend;
use crate::stage::run::{Phase, Run};
use crate::theme::{ink, palette};
use crate::ui::motion::{Spring, since};

/// So many are asked for at once. The program draws them one after another; those which are there come at once.
const AT_ONCE: usize = 4;
/// So many pictures are held. A long train has few kinds of wagons.
const HELD: usize = 120;
/// Seconds for the rail to go to its place on another page.
const GLIDE: f32 = 0.42;

/// Where the train stands on a page, in pixels of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stand {
    /// The front of the train.
    pub front: Pixels,
    /// The top of the rail.
    pub rail: Pixels,
    /// Pixels for a metre.
    pub metre: f32,
    /// The part of the window in which it is seen.
    pub room: Bounds<Pixels>,
}

/// A vehicle, and how it was drawn.
#[derive(Clone)]
struct Likeness {
    portrait: Portrait,
    image: Arc<RenderImage>,
}

/// What is known of a picture.
#[derive(Clone)]
enum Known {
    /// It is being drawn or read.
    Asked,
    There(Likeness),
    /// There is none.
    None,
}

struct Train {
    wishes: Vec<Wish>,
    run: Option<Run>,
    /// Its pictures, as soon as all are there. Those of another scale stay until the new ones are.
    shown: Vec<Likeness>,
}

/// The train of the moment.
pub struct Convoy {
    backend: Arc<dyn Backend>,
    known: HashMap<String, Known>,
    waiting: Vec<Wish>,
    asked: Vec<Cancel>,
    /// Goes up when nobody waits any more for what was asked.
    turn: u64,
    busy: usize,
    train: Option<Train>,
    stand: Rc<Cell<Option<Stand>>>,
    /// The front, the rail and the metre, on their way.
    way: Option<[Spring; 3]>,
    last: Option<Instant>,
    /// The scale the pictures were asked for in.
    scale: f32,
    travels: bool,
}

/// The train as it stands in the window: its head on the right. Of a train which is pushed or led from its other end, that end is the head.
pub fn facing_right(cars: &[Car], led: usize) -> Vec<Wish> {
    let wish = |car: &Car, ahead: bool| Wish {
        folder: car.folder.clone(),
        model: car.model.clone(),
        skin: car.skin.clone(),
        load: car.load.clone(),
        // the front of a vehicle is on the left of its picture
        turned: car.turned != ahead,
        ..Wish::default()
    };
    if led * 2 >= cars.len().max(1) && led > 0 {
        cars.iter().rev().map(|car| wish(car, false)).collect()
    } else {
        cars.iter().map(|car| wish(car, true)).collect()
    }
}

fn key(wish: &Wish) -> String {
    serde_json::to_string(wish).unwrap_or_default()
}

impl Convoy {
    /// An empty rail.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            known: HashMap::new(),
            waiting: Vec::new(),
            asked: Vec::new(),
            turn: 0,
            busy: 0,
            train: None,
            stand: Rc::default(),
            way: None,
            last: None,
            scale: 0.0,
            travels: false,
        }
    }

    /// Puts another train on the rail. It rolls in when its vehicles are known. The same one stays where it is.
    pub fn bring(&mut self, wishes: Vec<Wish>, cx: &mut Context<Self>) {
        let plain = |train: &Train| {
            let one = train.wishes.iter().map(|wish| Wish {
                scale: 0.0,
                ..wish.clone()
            });
            one.eq(wishes.iter().map(|wish| Wish {
                scale: 0.0,
                ..wish.clone()
            }))
        };
        if self.train.as_ref().is_some_and(plain) {
            return;
        }
        self.train = (!wishes.is_empty()).then_some(Train {
            wishes,
            run: None,
            shown: Vec::new(),
        });
        self.ask_for_all(cx);
        cx.notify();
    }

    /// The game loads: the train goes, with the view beside it; or it stands again.
    pub fn travel(&mut self, travels: bool, cx: &mut Context<Self>) {
        if self.travels == travels {
            return;
        }
        self.travels = travels;
        if let Some(run) = self.train.as_mut().and_then(|train| train.run.as_mut()) {
            if travels {
                run.travel();
            } else {
                run.rest();
            }
        }
        cx.notify();
    }

    /// The game has the train: it leaves the window.
    pub fn leave(&mut self, cx: &mut Context<Self>) {
        self.travels = false;
        if let Some(run) = self.train.as_mut().and_then(|train| train.run.as_mut()) {
            run.leave();
        }
        cx.notify();
    }

    /// Lets the train roll in once more, as after a drive.
    pub fn come_back(&mut self, cx: &mut Context<Self>) {
        if let Some(train) = &mut self.train {
            train.run = None;
        }
        // while a game runs nothing is drawn, and that is no reason to leave a vehicle out for good
        self.known.retain(|_, known| !matches!(known, Known::None));
        self.ask_for_all(cx);
        cx.notify();
    }

    fn ask_for_all(&mut self, cx: &mut Context<Self>) {
        // nobody waits for the vehicles of the train before
        self.waiting.clear();
        self.turn += 1;
        self.asked.drain(..).for_each(|cancel| cancel.cancel());
        if self.known.len() > HELD {
            let wanted: Vec<String> = self
                .train
                .iter()
                .flat_map(|train| &train.wishes)
                .map(key)
                .collect();
            self.known.retain(|key, known| {
                let keep = wanted.contains(key) || matches!(known, Known::Asked);
                if let Known::There(likeness) = known
                    && !keep
                {
                    cx.drop_image(likeness.image.clone(), None);
                }
                keep
            });
        }
        let Some(train) = &mut self.train else {
            return;
        };
        if self.scale == 0.0 {
            return;
        }
        for wish in &mut train.wishes {
            wish.scale = self.scale;
        }
        // the locomotive first
        for wish in train.wishes.iter().rev() {
            if !self.known.contains_key(&key(wish)) && !self.waiting.contains(wish) {
                self.waiting.push(wish.clone());
            }
        }
        self.go_on(cx);
    }

    /// Asks once more for what the train of now needs and the one before had asked for.
    fn ask_again(&mut self, cx: &mut Context<Self>) {
        let wishes = self.train.iter().flat_map(|train| train.wishes.iter().rev());
        let missing: Vec<Wish> = wishes
            .filter(|wish| !self.known.contains_key(&key(wish)) && !self.waiting.contains(wish))
            .cloned()
            .collect();
        self.waiting.extend(missing);
        self.go_on(cx);
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.busy < AT_ONCE {
            let Some(wish) = self.waiting.pop() else {
                return;
            };
            let key = key(&wish);
            self.busy += 1;
            self.known.insert(key.clone(), Known::Asked);
            let turn = self.turn;
            let cancel = job(
                &self.backend.clone(),
                Request::Portrait(wish),
                cx,
                |_, _, _| (),
                move |this, result, cx| {
                    if let Ok(portrait) = answer!(result, Response::Portrait(portrait) => portrait) {
                        this.read(key, portrait, cx);
                        return;
                    }
                    this.busy -= 1;
                    if this.turn == turn {
                        this.known.insert(key, Known::None);
                    } else {
                        // it was given up and not found wanting
                        this.known.remove(&key);
                        this.ask_again(cx);
                    }
                    this.go_on(cx);
                    cx.notify();
                },
            );
            self.asked.push(cancel);
        }
    }

    fn read(&mut self, key: String, portrait: Portrait, cx: &mut Context<Self>) {
        let path: PathBuf = portrait.file.clone();
        let load = ImgResourceLoader::load(Resource::Path(path.into()), cx);
        let load = cx.background_spawn(load);
        cx.spawn(async move |this, cx| {
            let image = load.await.ok();
            let _gone = this.update(cx, |this, cx| {
                this.busy -= 1;
                let known = image.map_or(Known::None, |image| Known::There(Likeness { portrait, image }));
                this.known.insert(key, known);
                this.go_on(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The pictures of the train, when no more are waited for.
    fn likenesses(&self) -> Option<Vec<Likeness>> {
        let train = self.train.as_ref()?;
        let mut all = Vec::with_capacity(train.wishes.len());
        for wish in &train.wishes {
            match self.known.get(&key(wish))? {
                Known::Asked => return None,
                Known::There(likeness) => all.push(likeness.clone()),
                // a vehicle nobody could draw is left out rather than the whole train
                Known::None => {}
            }
        }
        (!all.is_empty()).then_some(all)
    }

    /// Put into a page where the train is to stand: `inset` from the right edge, the rail `rail` over the foot, all in pixels.
    pub fn place(&self, metre: f32, inset: Pixels, rail: Pixels) -> impl IntoElement + use<> {
        let stand = self.stand.clone();
        canvas(
            move |bounds, window, _| {
                stand.set(Some(Stand {
                    front: bounds.right() - inset,
                    rail: bounds.bottom() - rail,
                    metre,
                    room: window.content_mask().bounds,
                }));
            },
            |_, (), _, _| (),
        )
        .size_full()
    }
}

/// Paints the rail and the train.
struct Scene {
    likenesses: Vec<(Likeness, f32)>,
    front: f32,
    rail: f32,
    metre: f32,
    ran: f32,
}

impl Render for Convoy {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // the page says where the train stands while it is laid out, which is after this and before it is painted
        let (stand, this) = (self.stand.clone(), cx.entity());
        stand.set(None);
        div().absolute().inset_0().child(
            canvas(
                move |_, window, cx| {
                    let stand = stand.get()?;
                    let factor = window.scale_factor();
                    this.update(cx, |convoy, cx| convoy.frame(stand, factor, window, cx))
                        .map(|scene| (scene, stand.room))
                },
                |_, scene, window, cx| {
                    if let Some((scene, room)) = scene {
                        scene.paint(room, window, cx);
                    }
                },
            )
            .size_full(),
        )
    }
}

impl Convoy {
    fn frame(
        &mut self,
        stand: Stand,
        factor: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Scene> {
        let scale = (stand.metre * factor).clamp(8.0, 128.0);
        if (self.scale - scale).abs() > 0.01 {
            self.scale = scale;
            self.ask_for_all(cx);
        }
        let step = since(&mut self.last, cx.background_executor().now());
        let still = cx.reduce_motion();
        let goals = [f32::from(stand.front), f32::from(stand.rail), stand.metre];
        let mut way = self.way.unwrap_or(goals.map(Spring::resting));
        let mut moves = false;
        for (spring, goal) in way.iter_mut().zip(goals) {
            spring.go(goal, GLIDE, step);
            if still || spring.is_at(goal, 0.05) {
                *spring = Spring::resting(goal);
            } else {
                moves = true;
            }
        }
        self.way = Some(way);
        let [front, rail, metre] = way.map(|spring| spring.at);
        let likenesses = self.likenesses();
        let travels = self.travels;
        let mut scene = Scene {
            likenesses: Vec::new(),
            front,
            rail,
            metre,
            ran: 0.0,
        };
        if let (Some(train), Some(likenesses)) = (&mut self.train, likenesses) {
            train.shown = likenesses;
        }
        if let Some(train) = self.train.as_mut().filter(|train| !train.shown.is_empty()) {
            let lengths: Vec<f32> = train
                .shown
                .iter()
                .map(|likeness| likeness.portrait.length as f32)
                .collect();
            let run = train.run.get_or_insert_with(|| {
                // from outside of the window on the left
                let far = (front - f32::from(stand.room.left())).max(0.0) / metre + 4.0;
                let mut run = Run::new(lengths, (!still && !travels).then_some(far));
                if travels {
                    run.travel();
                }
                run
            });
            if still && run.phase() == Phase::Arrives {
                run.rest();
            }
            let past = (f32::from(stand.room.right()) - front).max(0.0) / metre + 4.0;
            moves |= run.go_on(step) && !(run.phase() == Phase::Leaves && run.is_past(past)) && !still;
            scene.ran = run.rail();
            scene.likenesses = train
                .shown
                .iter()
                .cloned()
                .zip(run.places().collect::<Vec<_>>())
                .collect();
        }
        if moves {
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        Some(scene)
    }
}

impl Scene {
    fn paint(self, room: Bounds<Pixels>, window: &mut Window, cx: &mut gpui_kit::App) {
        let p = palette(cx);
        let factor = window.scale_factor();
        let whole = |value: f32| px((value * factor).round() / factor);
        let rail = whole(self.rail);
        window.with_content_mask(Some(gpui_kit::ContentMask { bounds: room }), |window| {
            // sleepers every 0.6 metres, which run when the train does
            let gap = (0.6 * self.metre).max(5.0);
            let shift = (self.ran * self.metre).rem_euclid(gap);
            let mut x = f32::from(room.left()) - shift;
            while x < f32::from(room.right()) {
                let sleeper = Bounds::new(point(px(x), rail + px(3.0)), size(px(gap * 0.42), px(2.0)));
                window.paint_quad(fill(sleeper, ink(p.line)));
                x += gap;
            }
            let line = Bounds::new(point(room.left(), rail), size(room.size.width, px(2.0)));
            window.paint_quad(fill(line, ink(p.quiet)));
            for (likeness, at) in &self.likenesses {
                let portrait = &likeness.portrait;
                // a picture of another scale fits for the moment, until its own is there
                let part = self.metre / portrait.scale.max(1.0);
                let (width, height) = (portrait.width as f32 * part, portrait.height as f32 * part);
                let left = self.front + at * self.metre - portrait.to as f32 * part;
                let top = self.rail + portrait.rail as f32 * part - height;
                let bounds = Bounds::new(point(whole(left), whole(top)), size(px(width), px(height)));
                if bounds.right() < room.left() || bounds.left() > room.right() {
                    continue;
                }
                let image = likeness.image.clone();
                // a picture the card can't take leaves a gap
                let _lost = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
            }
            // where the place begins inside of the window the train comes out of the ground, and isn't cut off
            if room.left() > px(0.0) {
                let high = px(self.metre * 5.6);
                let edge = Bounds::new(point(room.left(), rail - high), size(px(64.0), high + px(8.0)));
                let ground = ink(p.ground);
                window.paint_quad(fill(
                    edge,
                    linear_gradient(
                        90.0,
                        linear_color_stop(ground, 0.0),
                        linear_color_stop(ground.opacity(0.0), 1.0),
                    ),
                ));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn car(model: &str, turned: bool) -> Car {
        Car {
            model: model.to_owned(),
            turned,
            ..Car::default()
        }
    }

    #[test]
    fn the_head_of_a_train_is_on_the_right() {
        let names = |wishes: Vec<Wish>| -> Vec<(String, bool)> {
            wishes.into_iter().map(|wish| (wish.model, wish.turned)).collect()
        };
        let pulled = [car("loco", false), car("a", true), car("b", false)];
        let head = |name: &str, turned| (name.to_owned(), turned);
        assert_eq!(
            names(facing_right(&pulled, 0)),
            [head("loco", true), head("a", false), head("b", true)]
        );
        // led from its other end
        let pushed = [car("a", false), car("b", false), car("loco", true)];
        assert_eq!(
            names(facing_right(&pushed, 2)),
            [head("loco", true), head("b", false), head("a", false)]
        );
        assert!(facing_right(&[], 0).is_empty());
        assert_eq!(facing_right(&[car("x", false)], 0).len(), 1);
    }
}
