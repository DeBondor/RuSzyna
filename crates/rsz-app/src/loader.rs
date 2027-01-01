// SPDX-License-Identifier: MPL-2.0
//! The loading of a scenery on a thread of its own.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_launcher_core::text::Message;
use rsz_text::Diagnostics;
use rsz_trees::TreeOptions;
use rsz_vfs::Vfs;

use crate::content::{Content, LoadFailure, Progress, Stage, Watch, Wish};
use crate::text::say;
use crate::world::{Made, WorldMaker};

mod stage;

pub use stage::{Photo, Strip};

/// What the player sees while they wait.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// The title of the scenery.
    pub title: String,
    /// The train and when it begins, in one line.
    pub about: String,
    /// The photograph of the kind of train which is driven, or the picture of the scenery.
    pub photo: Option<Photo>,
    /// The train itself.
    pub train: Option<Strip>,
}

/// A scenery with the world made of it.
pub struct Loaded {
    /// What was read.
    pub content: Arc<Content>,
    /// The world.
    pub made: Made,
}

/// Where the files come from. It is asked on the thread of the loading, for listing them takes a while.
pub type Files = Box<dyn FnOnce() -> Result<Vfs, Message> + Send>;

/// A loading which goes on.
pub struct Loader {
    watch: Watch,
    preview: Arc<Mutex<Option<Preview>>>,
    result: Receiver<Result<Loaded, LoadFailure>>,
    /// What is loaded.
    pub scenery: String,
}

impl Loader {
    /// Starts to load.
    pub fn start(files: Files, wish: Wish, maker: Box<dyn WorldMaker>) -> std::io::Result<Self> {
        Self::start_with(files, wish, TreeOptions::default(), maker)
    }

    /// The same with the generated trees as the player wants them.
    pub fn start_with(
        files: Files,
        wish: Wish,
        trees: TreeOptions,
        maker: Box<dyn WorldMaker>,
    ) -> std::io::Result<Self> {
        let watch = Watch::default();
        let preview = Arc::new(Mutex::new(None));
        let (sender, result) = channel();
        let scenery = wish.scenery.clone();
        let (own_watch, own_preview) = (watch.clone(), Arc::clone(&preview));
        // sceneries nest deeply, and the usual stack of a thread is small
        std::thread::Builder::new()
            .name("rsz-loading".into())
            .stack_size(16 << 20)
            .spawn(move || {
                let work = || load(files, &wish, &trees, maker, &own_watch, &own_preview);
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
                let failed = |_| Err(LoadFailure::Failed(say("fault.broken")));
                // nobody waits any more: the player has left
                let _ = sender.send(result.unwrap_or_else(failed));
            })?;
        Ok(Self {
            watch,
            preview,
            result,
            scenery,
        })
    }

    /// How far it is.
    pub fn progress(&self) -> Progress {
        self.watch.progress()
    }

    /// The watch, for whoever goes on with the loading.
    pub fn watch(&self) -> &Watch {
        &self.watch
    }

    /// What there is to read, once it is known. It is given once.
    pub fn take_preview(&self) -> Option<Preview> {
        self.preview.lock().unwrap_or_else(PoisonError::into_inner).take()
    }

    /// The result, once it is there.
    pub fn result(&self) -> Option<Result<Loaded, LoadFailure>> {
        match self.result.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(LoadFailure::Failed(say("fault.broken")))),
        }
    }

    /// Waits for the result.
    pub fn wait(self) -> Result<Loaded, LoadFailure> {
        self.result
            .recv()
            .unwrap_or_else(|_| Err(LoadFailure::Failed(say("fault.broken"))))
    }

    /// Stops it.
    pub fn stop(&self) {
        self.watch.stop();
    }
}

fn load(
    files: Files,
    wish: &Wish,
    trees: &TreeOptions,
    mut maker: Box<dyn WorldMaker>,
    watch: &Watch,
    preview: &Arc<Mutex<Option<Preview>>>,
) -> Result<Loaded, LoadFailure> {
    // which files are needed is known once somebody else has said what they play
    let wish = &maker.prepare(wish.clone(), watch)?;
    watch.at(Stage::Files, 0.0);
    let files = files().map_err(LoadFailure::Failed)?;
    watch.at(Stage::Files, 1.0);
    prepare_preview(&files, wish, preview);
    let content = Arc::new(Content::load_with(files, wish, trees, watch)?);
    watch.at(Stage::World, 0.0);
    let start = std::time::Instant::now();
    let made = maker.make(&content, watch).map_err(LoadFailure::Failed)?;
    if watch.is_stopped() {
        return Err(LoadFailure::Stopped);
    }
    watch.at(Stage::World, 1.0);
    for (stage, seconds) in &content.report.seconds {
        tracing::info!("{stage:?}: {seconds:.2} s");
    }
    tracing::info!("World: {:.2} s", start.elapsed().as_secs_f64());
    Ok(Loaded { content, made })
}

/// Finds the title at once, and the pictures on a thread of their own: nothing waits for them.
fn prepare_preview(files: &Vfs, wish: &Wish, preview: &Arc<Mutex<Option<Preview>>>) {
    let path = format!("scenery/{}", wish.scenery);
    let bytes = files
        .find(&path)
        .and_then(|file| file.read_limited(256 << 20).ok());
    let header = rsz_scenery::read_header(&bytes.unwrap_or_default(), &path, &Diagnostics::default());
    let told = Preview {
        title: header.title_or(&wish.scenery).to_owned(),
        ..Preview::default()
    };
    *preview.lock().unwrap_or_else(PoisonError::into_inner) = Some(told.clone());
    let (files, wish, preview) = (files.clone(), wish.clone(), Arc::clone(preview));
    let work = move || {
        let start = std::time::Instant::now();
        let driven = stage::driven(&files, &wish.scenery, wish.vehicle.as_deref());
        let begins = wish.time.or(header.time.map(|time| (time.hour, time.minute)));
        let parts = [
            driven
                .as_ref()
                .and_then(|driven| Some(driven.name.as_ref()?.to_uppercase())),
            wish.vehicle.as_ref().map(|name| name.to_uppercase()),
            begins.map(|(hour, minute)| format!("{hour}:{minute:02}")),
        ];
        let about: Vec<String> = parts.into_iter().flatten().collect();
        let photo = stage::photo(&files, &wish.scenery, driven.as_ref());
        let shown = Preview {
            about: about.join(" · "),
            photo: photo.or_else(|| stage::picture(&files, header.image.as_deref()?)),
            ..told
        };
        *preview.lock().unwrap_or_else(PoisonError::into_inner) = Some(shown.clone());
        let train = wish
            .kept
            .as_ref()
            .zip(driven.as_ref())
            .and_then(|(cache, driven)| stage::strip(&files, cache, driven));
        tracing::info!(
            photo = shown.photo.is_some(),
            train = train.is_some(),
            "the pictures of the loading took {:.2} s",
            start.elapsed().as_secs_f64()
        );
        if train.is_some() {
            let whole = Preview { train, ..shown };
            *preview.lock().unwrap_or_else(PoisonError::into_inner) = Some(whole);
        }
    };
    // without a thread there are no pictures, and that is no fault of the scenery
    if let Err(error) = std::thread::Builder::new().name("rsz-preview".into()).spawn(work) {
        tracing::warn!(%error, "no thread for the pictures of the loading");
    }
}
