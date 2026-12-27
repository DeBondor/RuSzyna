// SPDX-License-Identifier: MPL-2.0
//! Vehicles from the side as they are, drawn by our own engine: asked for when they come into sight, and held as long as there is room.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::prelude::*;
use gpui_kit::{Asset as _, Bounds, Context, Corners, ImgResourceLoader, RenderImage, Resource, Window};
use gpui_kit::{point, px, size};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::portraits::{Portrait, Wish};
use rsz_launcher_core::train::Car;

use crate::answer;
use crate::ask::ask;
use crate::backend::Backend;

/// The room a vehicle needs over its rail, in metres: up to a raised pantograph.
pub const HEIGHT: f32 = 5.2;
/// So many are asked for at once. The program draws them one after another; those which are there come at once.
const AT_ONCE: usize = 4;
/// So many wait at most. Who scrolls past a hundred vehicles wants to see those where the list stops.
const WAIT: usize = 48;
/// So many pictures are held, each a tenth of a megabyte.
const HELD: usize = 400;

/// A vehicle, and how it was drawn.
#[derive(Clone)]
pub struct Likeness {
    /// Its measures.
    pub portrait: Portrait,
    /// Its picture.
    pub image: Arc<RenderImage>,
}

impl Likeness {
    /// Paints it so that its right buffers are at `right` and its wheels on `rail`, with `metre` pixels for a metre.
    pub fn paint(&self, right: f32, rail: f32, metre: f32, window: &mut Window) {
        let portrait = &self.portrait;
        let factor = window.scale_factor();
        let whole = |value: f32| px((value * factor).round() / factor);
        // a picture of another scale fits for the moment, until its own is there
        let part = metre / portrait.scale.max(1.0);
        let (width, height) = (portrait.width as f32 * part, portrait.height as f32 * part);
        let left = right - portrait.to as f32 * part;
        let top = rail + portrait.rail as f32 * part - height;
        let bounds = Bounds::new(point(whole(left), whole(top)), size(px(width), px(height)));
        if !bounds.intersects(&window.content_mask().bounds) {
            return;
        }
        // a picture the card can't take leaves a gap
        let _lost = window.paint_image(bounds, bounds, Corners::default(), self.image.clone(), 0, false);
    }

    /// Its length over the buffers, metres.
    pub fn length(&self) -> f32 {
        self.portrait.length as f32
    }
}

/// What is known of the picture of a vehicle.
#[derive(Clone)]
pub enum Known {
    /// It is being drawn or read.
    Coming,
    /// Here it is.
    There(Likeness),
    /// Nobody could draw it.
    None,
}

struct Held {
    wish: Wish,
    known: Known,
    /// When it was looked at last.
    seen: u64,
}

/// The pictures of all vehicles which are or were in sight.
pub struct Likenesses {
    backend: Arc<dyn Backend>,
    held: HashMap<String, Held>,
    /// Those which were asked for last go first, and among those of one picture of the window the first.
    waiting: Vec<(u64, Wish)>,
    picture: u64,
    /// The end of this picture of the window is waited for.
    counting: bool,
    busy: usize,
    clock: u64,
}

/// A car as it stands in the window, where the front of a train is on the right.
pub fn wish(car: &Car, front_on_the_right: bool) -> Wish {
    Wish {
        folder: car.folder.clone(),
        model: car.model.clone(),
        skin: car.skin.clone(),
        load: car.load.clone(),
        // the front of a vehicle is on the left of its picture
        turned: car.turned != front_on_the_right,
        ..Wish::default()
    }
}

/// The scale to ask for where a metre has so many pixels of the screen.
pub fn scale_for(metre: f32, factor: f32) -> f32 {
    (metre * factor).clamp(8.0, 128.0)
}

fn key(wish: &Wish) -> String {
    serde_json::to_string(wish).unwrap_or_default()
}

impl Likenesses {
    /// None yet.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            held: HashMap::new(),
            waiting: Vec::new(),
            picture: 0,
            counting: false,
            busy: 0,
            clock: 0,
        }
    }

    /// The picture of a vehicle. One which isn't there yet is asked for, and whoever watches is told when it comes.
    pub fn get(&mut self, wish: &Wish, cx: &mut Context<Self>) -> Known {
        self.clock += 1;
        let key = key(wish);
        if let Some(held) = self.held.get_mut(&key) {
            held.seen = self.clock;
            return held.known.clone();
        }
        self.held.insert(
            key.clone(),
            Held {
                wish: wish.clone(),
                known: Known::Coming,
                seen: self.clock,
            },
        );
        if !self.counting {
            self.counting = true;
            let this = cx.entity().downgrade();
            cx.defer(move |cx| {
                let _gone = this.update(cx, |this, _| {
                    this.counting = false;
                    this.picture += 1;
                });
            });
        }
        self.waiting.push((self.picture, wish.clone()));
        if self.waiting.len() > WAIT {
            // it is asked for again if it is looked at again
            let (_, oldest) = self.waiting.remove(0);
            self.held.remove(&self::key(&oldest));
        }
        self.make_room(cx);
        self.go_on(cx);
        Known::Coming
    }

    /// The picture of a vehicle in any scale, for the moment until its own is there.
    pub fn like(&self, wish: &Wish) -> Option<Likeness> {
        let same = |held: &&Held| {
            let other = &held.wish;
            (&other.model, &other.skin, &other.folder) == (&wish.model, &wish.skin, &wish.folder)
                && (&other.load, other.turned) == (&wish.load, wish.turned)
        };
        let there = self
            .held
            .values()
            .filter(same)
            .filter_map(|held| match &held.known {
                Known::There(likeness) => Some(likeness),
                _ => None,
            });
        there
            .max_by(|one, other| one.portrait.scale.total_cmp(&other.portrait.scale))
            .cloned()
    }

    /// Tries those once more which couldn't be drawn: while a game runs nothing is.
    pub fn try_again(&mut self, cx: &mut Context<Self>) {
        self.held.retain(|_, held| !matches!(held.known, Known::None));
        cx.notify();
    }

    fn make_room(&mut self, cx: &mut Context<Self>) {
        if self.held.len() <= HELD {
            return;
        }
        let oldest = self
            .held
            .iter()
            .filter(|(_, held)| !matches!(held.known, Known::Coming))
            .min_by_key(|(_, held)| held.seen)
            .map(|(key, _)| key.clone());
        if let Some(Held {
            known: Known::There(likeness),
            ..
        }) = oldest.and_then(|key| self.held.remove(&key))
        {
            cx.drop_image(likeness.image, None);
        }
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.busy < AT_ONCE {
            let Some(last) = self.waiting.last().map(|(picture, _)| *picture) else {
                return;
            };
            let first = self.waiting.partition_point(|(picture, _)| *picture < last);
            let (_, wish) = self.waiting.remove(first);
            let key = key(&wish);
            self.busy += 1;
            ask(
                &self.backend.clone(),
                Request::Portrait(wish),
                cx,
                move |this, result, cx| {
                    if let Ok(portrait) = answer!(result, Response::Portrait(portrait) => portrait) {
                        this.read(key, portrait, cx);
                    } else {
                        this.busy -= 1;
                        this.found(&key, Known::None, cx);
                    }
                },
            );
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
                this.found(&key, known, cx);
            });
        })
        .detach();
    }

    fn found(&mut self, key: &str, known: Known, cx: &mut Context<Self>) {
        if let Some(held) = self.held.get_mut(key) {
            held.known = known;
        }
        self.go_on(cx);
        cx.notify();
    }
}
