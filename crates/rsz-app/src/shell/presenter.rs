// SPDX-License-Identifier: MPL-2.0
//! Shows the pictures of a window which isn't that of the game, on a thread of its own.
//!
//! A window hands out the next picture to draw into when its monitor has shown another one, and may take a second for it when it is covered.
//! The loop of the game never waits for that: it asks whether a picture is there ([`Presenter::take`]), and without one the window is left out
//! of this frame and keeps what it shows. The drawn picture goes back by [`Presenter::sender`] once the card has its commands.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;

/// Where the pictures of a window come from and go to.
pub trait Pictures: Send + 'static {
    /// One which can be drawn into.
    type Picture: Send + 'static;

    /// The next one. It may take its time. Nothing: there is none now, and it is asked for again.
    fn next(&mut self) -> Result<Option<Self::Picture>, String>;

    /// Shows one which was drawn into.
    fn show(&mut self, picture: Self::Picture);

    /// The window has another size. None of its pictures is out.
    fn resize(&mut self, size: (u32, u32));
}

/// What the thread has to do.
enum Task<P> {
    /// Get a picture.
    Next,
    /// Show this one.
    Show(P),
    /// From the next picture on they are so large.
    Resize((u32, u32)),
    /// It is over, also while pictures are on their way.
    End,
}

/// A way back for a picture, from any thread.
pub struct Back<P>(Sender<Task<P>>);

impl<P> Back<P> {
    /// Shows the picture. Nothing happens when the window is gone.
    pub fn show(self, picture: P) {
        let _ = self.0.send(Task::Show(picture));
    }
}

/// What came of asking for a picture.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken<P> {
    /// It can be drawn into.
    Picture(P),
    /// None is there yet.
    Later,
    /// There will be none any more, and why.
    Lost(String),
}

/// The thread of a window.
pub struct Presenter<P> {
    tasks: Sender<Task<P>>,
    ready: Receiver<Result<Option<P>, String>>,
    asked: bool,
    over: Receiver<()>,
}

fn work<P: Pictures>(
    mut pictures: P,
    tasks: &Receiver<Task<P::Picture>>,
    ready: &Sender<Result<Option<P::Picture>, String>>,
) {
    let (mut is_out, mut is_asked, mut size) = (false, false, None);
    for task in tasks {
        match task {
            // the next one may be asked for before the last one is back, which comes from another thread
            Task::Next => is_asked = true,
            Task::Show(picture) => {
                pictures.show(picture);
                is_out = false;
            }
            Task::Resize(wanted) => size = Some(wanted),
            Task::End => return,
        }
        if is_out {
            continue;
        }
        if let Some(size) = size.take() {
            pictures.resize(size);
        }
        if std::mem::take(&mut is_asked) {
            let next = pictures.next();
            is_out = matches!(next, Ok(Some(_)));
            if ready.send(next).is_err() {
                return;
            }
        }
    }
}

impl<P: Send + 'static> Presenter<P> {
    /// Starts the thread of a window.
    ///
    /// # Errors
    ///
    /// The system has no thread for it.
    pub fn start(pictures: impl Pictures<Picture = P>) -> std::io::Result<Self> {
        let (tasks, inbox) = channel();
        let (tell, ready) = channel();
        let (end, over) = channel::<()>();
        std::thread::Builder::new()
            .name("rsz-window".into())
            .spawn(move || {
                work(pictures, &inbox, &tell);
                drop(end);
            })?;
        Ok(Self {
            tasks,
            ready,
            asked: false,
            over,
        })
    }

    /// A picture to draw into, if one is there. This never waits.
    pub fn take(&mut self) -> Taken<P> {
        let taken = match self.ready.try_recv() {
            Ok(Ok(Some(picture))) => {
                self.asked = false;
                return Taken::Picture(picture);
            }
            Ok(Ok(None)) => {
                self.asked = false;
                Taken::Later
            }
            Ok(Err(why)) => Taken::Lost(why),
            Err(TryRecvError::Empty) => Taken::Later,
            Err(TryRecvError::Disconnected) => Taken::Lost("its thread ended".into()),
        };
        if matches!(taken, Taken::Later) {
            self.ask();
        }
        taken
    }

    fn ask(&mut self) {
        if !std::mem::replace(&mut self.asked, true) {
            let _ = self.tasks.send(Task::Next);
        }
    }

    /// Takes the picture back which was taken. The next one is asked for at once behind it.
    pub fn sender(&mut self) -> Back<P> {
        self.ask();
        Back(self.tasks.clone())
    }

    /// The window has another size.
    pub fn resize(&self, size: (u32, u32)) {
        let _ = self.tasks.send(Task::Resize(size));
    }

    /// Waits until the thread is done, but not for ever: a window of the system can hang.
    pub fn end(&self, at_most: Duration) {
        let _ = self.tasks.send(Task::End);
        let _ = self.over.recv_timeout(at_most);
    }
}

impl<P> Drop for Presenter<P> {
    fn drop(&mut self) {
        // nobody waits for it: it ends after what it does now
        let _ = self.tasks.send(Task::End);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;

    /// A window without one: its pictures are numbers, and come when the test lets them.
    struct Slow {
        number: u32,
        /// Each word lets one picture come: `false` is a window which has none.
        gate: Receiver<bool>,
        log: Arc<Mutex<Vec<String>>>,
    }

    impl Pictures for Slow {
        type Picture = u32;

        fn next(&mut self) -> Result<Option<u32>, String> {
            match self.gate.recv() {
                Ok(true) => {
                    self.number += 1;
                    Ok(Some(self.number))
                }
                Ok(false) => Ok(None),
                Err(_) => Err("unplugged".into()),
            }
        }

        fn show(&mut self, picture: u32) {
            self.log.lock().unwrap().push(format!("shows {picture}"));
        }

        fn resize(&mut self, size: (u32, u32)) {
            self.log.lock().unwrap().push(format!("{}x{}", size.0, size.1));
        }
    }

    type Log = Arc<Mutex<Vec<String>>>;

    fn slow() -> (Presenter<u32>, Sender<bool>, Log) {
        let (open, gate) = channel();
        let log = Log::default();
        let pictures = Slow {
            number: 0,
            gate,
            log: Arc::clone(&log),
        };
        (Presenter::start(pictures).expect("a thread"), open, log)
    }

    /// What comes at last, for the thread needs a moment.
    fn waited(presenter: &mut Presenter<u32>) -> Taken<u32> {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(20) {
            match presenter.take() {
                Taken::Later => std::thread::sleep(Duration::from_millis(1)),
                taken => return taken,
            }
        }
        Taken::Later
    }

    fn until(log: &Log, line: &str) {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(20) {
            if log.lock().unwrap().iter().any(|own| own == line) {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("no \"{line}\" in {:?}", log.lock().unwrap());
    }

    #[test]
    fn the_game_never_waits_for_a_window_which_gives_no_picture() {
        // a monitor which stands still: this thread hangs in it from the first question on
        let (mut presenter, open, log) = slow();
        for _ in 0..100_000 {
            assert_eq!(presenter.take(), Taken::Later);
        }
        // and then one picture comes, and one only
        open.send(true).unwrap();
        assert_eq!(waited(&mut presenter), Taken::Picture(1));
        // it is given back while the thread hangs in nothing, and the next one is asked for at once
        presenter.sender().show(1);
        until(&log, "shows 1");
        assert_eq!(presenter.take(), Taken::Later);
        open.send(true).unwrap();
        assert_eq!(waited(&mut presenter), Taken::Picture(2));
        // it is gone without a wait, too, in the middle of it
        presenter.sender().show(2);
        drop(presenter);
    }

    #[test]
    fn a_picture_asked_for_before_the_last_one_is_back_still_comes() {
        let (mut presenter, open, log) = slow();
        for number in 1..=50 {
            open.send(true).unwrap();
            assert_eq!(waited(&mut presenter), Taken::Picture(number));
            let back = presenter.sender();
            // the next frame has begun, and the card still has the commands of this one
            assert_eq!(presenter.take(), Taken::Later);
            back.show(number);
        }
        until(&log, "shows 50");
    }

    #[test]
    fn a_window_gets_its_size_only_while_none_of_its_pictures_is_out() {
        let (mut presenter, open, log) = slow();
        open.send(true).unwrap();
        assert_eq!(waited(&mut presenter), Taken::Picture(1));
        presenter.resize((800, 600));
        presenter.resize((801, 601));
        presenter.sender().show(1);
        until(&log, "801x601");
        assert_eq!(*log.lock().unwrap(), ["shows 1", "801x601"]);
    }

    #[test]
    fn a_covered_window_is_asked_again_and_a_lost_one_is_told() {
        let (mut presenter, open, _) = slow();
        for _ in 0..3 {
            open.send(false).unwrap();
        }
        open.send(true).unwrap();
        assert_eq!(waited(&mut presenter), Taken::Picture(1));
        presenter.sender().show(1);
        drop(open);
        assert_eq!(waited(&mut presenter), Taken::Lost("unplugged".into()));
        presenter.end(Duration::from_secs(5));
    }
}
