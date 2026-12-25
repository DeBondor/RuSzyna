// SPDX-License-Identifier: MPL-2.0
//! The loading of a scenery on a thread of its own.

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};

use rsz_launcher_core::text::Message;
use rsz_text::Diagnostics;
use rsz_texture::Image;
use rsz_vfs::Vfs;

use crate::content::{Content, LoadFailure, Progress, Stage, Watch, Wish};
use crate::text::say;
use crate::world::{Made, WorldMaker};

/// The longer side of the picture on the loading screen, pixels.
const PICTURE: u32 = 1600;

/// What the player reads while they wait.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    /// The title of the scenery.
    pub title: String,
    /// What it is about, in the languages it has.
    pub description: Vec<String>,
    /// Its picture.
    pub picture: Option<Arc<Image>>,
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
                let work = || load(files, &wish, maker, &own_watch, &own_preview);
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
    mut maker: Box<dyn WorldMaker>,
    watch: &Watch,
    preview: &Mutex<Option<Preview>>,
) -> Result<Loaded, LoadFailure> {
    // which files are needed is known once somebody else has said what they play
    let wish = &maker.prepare(wish.clone(), watch)?;
    watch.at(Stage::Files, 0.0);
    let files = files().map_err(LoadFailure::Failed)?;
    watch.at(Stage::Files, 1.0);
    let shown = preview_of(&files, &wish.scenery);
    *preview.lock().unwrap_or_else(PoisonError::into_inner) = Some(shown);
    let content = Arc::new(Content::load(files, wish, watch)?);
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

fn preview_of(files: &Vfs, scenery: &str) -> Preview {
    let path = format!("scenery/{scenery}");
    let bytes = files
        .find(&path)
        .and_then(|file| file.read_limited(256 << 20).ok());
    let header = rsz_scenery::read_header(&bytes.unwrap_or_default(), &path, &Diagnostics::default());
    let picture = header.image.as_ref().and_then(|name| {
        let file = files.find(&format!("scenery/images/{name}"))?;
        rsz_texture::thumbnail_file(&file.disk_path(), PICTURE, &rsz_texture::Options::default()).ok()
    });
    Preview {
        title: header.title_or(scenery).to_owned(),
        description: header.description.clone(),
        picture: picture.map(Arc::new),
    }
}
