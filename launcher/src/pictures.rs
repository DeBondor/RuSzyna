// SPDX-License-Identifier: MPL-2.0
//! The small pictures of vehicles and sceneries. The launcher makes them from the textures of the game and keeps them; here
//! they are asked for as they come into sight, and only as many are held in memory as one can look at.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::{
    App, AppContext as _, Context, Entity, ImageCache, ImageCacheError, RenderImage, Resource,
    RetainAllImageCache, Window,
};
use rsz_launcher_core::launcher::{Request, Response};

use crate::answer;
use crate::ask::ask;
use crate::backend::Backend;

/// So many are made at once: enough for a fast disk, and the window stays quick.
const AT_ONCE: usize = 3;
/// So many wait. Whoever scrolls through thousands doesn't want those which flew by.
const WAITING: usize = 60;

type Key = (String, u32);

/// The pictures which are known, and those which are being made.
pub struct Pictures {
    backend: Arc<dyn Backend>,
    /// Where each is, or nothing if there is none or it isn't there yet.
    known: HashMap<Key, Option<PathBuf>>,
    wanted: Vec<Key>,
    busy: usize,
}

impl Pictures {
    /// Nothing is known yet.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            known: HashMap::new(),
            wanted: Vec::new(),
            busy: 0,
        }
    }

    /// The file of a picture of about this size, if it is there. If not, it is made, and whoever watches is told.
    pub fn get(&mut self, path: &str, side: u32, cx: &mut Context<Self>) -> Option<PathBuf> {
        let key = (path.to_owned(), side);
        if let Some(known) = self.known.get(&key) {
            return known.clone();
        }
        // what was asked for last is in sight now, so it comes first
        self.wanted.retain(|other| *other != key);
        self.wanted.push(key);
        if self.wanted.len() > WAITING {
            self.wanted.remove(0);
        }
        self.go_on(cx);
        None
    }

    /// Forgets all of them, as when the content changes.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.known.clear();
        self.wanted.clear();
        cx.notify();
    }

    fn go_on(&mut self, cx: &mut Context<Self>) {
        while self.busy < AT_ONCE {
            let Some(key) = self.wanted.pop() else {
                return;
            };
            self.busy += 1;
            self.known.insert(key.clone(), None);
            let request = Request::Picture {
                path: key.0.clone(),
                side: Some(key.1),
            };
            ask(&self.backend.clone(), request, cx, move |this, result, cx| {
                this.busy -= 1;
                // a picture which can't be read is no more than one which isn't there: a drawing takes its place
                if let Ok(file) = answer!(result, Response::File(file) => file) {
                    this.known.insert(key, Some(file));
                    cx.notify();
                }
                this.go_on(cx);
            });
        }
    }
}

/// Holds the pictures which are drawn. When there are too many it lets go of all and begins again with those in sight, which
/// come from the disk within a frame or two.
pub struct Album {
    held: Entity<RetainAllImageCache>,
    seen: HashMap<u64, ()>,
}

/// So many small pictures are held.
const HELD: usize = 400;

impl Album {
    /// An empty one.
    pub fn new(cx: &mut App) -> Self {
        Self {
            held: RetainAllImageCache::new(cx),
            seen: HashMap::new(),
        }
    }
}

impl ImageCache for Album {
    fn load(
        &mut self,
        resource: &Resource,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Result<Arc<RenderImage>, ImageCacheError>> {
        let key = gpui_kit::hash(resource);
        if !self.seen.contains_key(&key) && self.seen.len() >= HELD {
            self.held.update(cx, |held, cx| held.clear(window, cx));
            self.seen.clear();
        }
        self.seen.insert(key, ());
        self.held.update(cx, |held, cx| held.load(resource, window, cx))
    }
}

/// A new album as an entity, for `image_cache`.
pub fn album(cx: &mut App) -> Entity<Album> {
    cx.new(|cx| Album::new(cx))
}
