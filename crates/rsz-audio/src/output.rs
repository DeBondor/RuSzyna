// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/audiorenderer.cpp (follow_output)
//! The output the mixer is played on, kept on a device which works.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::follow::{Action, OutputFollower, event};
use crate::layout::ChannelOrder;
use crate::mixer::MixerHandle;

/// How often the output is looked after.
const TICK: Duration = Duration::from_millis(100);
/// How often the devices are listed while the chosen one is missing.
const LIST_EVERY: Duration = Duration::from_secs(5);
/// The most messages kept for the log.
const MAX_NEWS: usize = 1000;

/// What the library of the original puts before the name of a device, in its settings too (`bare_output_name`).
const PREFIX: &str = "OpenAL Soft on ";

/// Why an output can't be opened.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum OutputError {
    /// The system has no output device.
    #[error("no such output device")]
    NoDevice,
    /// The device refused, in the words of the system.
    #[error("the output device can't be used: {0}")]
    Device(String),
}

/// The line between a stream and the one who opened it: the stream takes the sound from here and reports its troubles.
#[derive(Clone)]
pub struct StreamLink {
    mixer: MixerHandle,
    state: Arc<StreamState>,
}

#[derive(Default)]
struct StreamState {
    lost: AtomicBool,
    /// Buffers filled so far.
    beats: AtomicU32,
}

impl StreamLink {
    fn new(mixer: MixerHandle) -> Self {
        Self {
            mixer,
            state: Arc::default(),
        }
    }

    /// Sets the sampling rate the device plays at, and how many channels it has in which order. To be called while the
    /// stream is being opened.
    pub fn set_format(&self, rate: u32, channels: usize, order: ChannelOrder) {
        let mut mixer = lock(&self.mixer);
        mixer.set_rate(rate);
        mixer.set_channels(channels, order);
    }

    /// Fills the next buffer, the channels interleaved. It waits for nobody: should the mixer be taken, which only
    /// happens while the output changes, the buffer is silent.
    pub fn fill(&self, out: &mut [f32]) {
        self.state.beats.fetch_add(1, Relaxed);
        match self.mixer.try_lock() {
            Ok(mut mixer) => mixer.render(out),
            Err(TryLockError::Poisoned(mixer)) => mixer.into_inner().render(out),
            Err(TryLockError::WouldBlock) => out.fill(0.0),
        }
    }

    /// The stream is over: the device is gone, or its configuration is.
    pub fn report_lost(&self) {
        self.state.lost.store(true, Release);
    }
}

/// An open stream; it plays until dropped.
pub struct OpenStream {
    /// The name of the device.
    pub device: String,
    /// How many channels it has.
    pub channels: usize,
    /// The system says it is worn on the head.
    pub headphones: bool,
    /// Whatever has to be kept for the stream to go on.
    pub keep: Box<dyn std::any::Any>,
}

/// The devices of a system. Everything is called from one thread, which the backend is moved to first.
pub trait OutputBackend: Send + 'static {
    /// The names of the output devices.
    fn devices(&mut self) -> Vec<String>;
    /// Opens a device, or the default one, and starts to take the sound from the link.
    fn open(&mut self, device: Option<&str>, link: StreamLink) -> Result<OpenStream, OutputError>;
}

/// Something worth a line in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputNews {
    /// Playing again, or on another device.
    Playing {
        /// The name of the device.
        device: String,
        /// Whether it is the default one in place of the one chosen.
        stands_in: bool,
    },
    /// The output is lost and none can be opened; it's tried again until one works.
    Lost(OutputError),
    /// The chosen device is listed again, but doesn't play.
    ChosenRefused {
        /// The name of the device.
        device: String,
        /// Why it doesn't play.
        error: OutputError,
    },
}

/// The state of an output.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OutputStatus {
    /// The device being played on, if there is one.
    pub device: Option<String>,
    /// The default device plays in place of the one chosen, which is missing.
    pub stands_in: bool,
    /// How many channels the device has; 0 without one.
    pub channels: usize,
    /// The system says that the device is a pair of headphones or a headset, so that [`crate::OutputMode::Headphones`] is
    /// worth offering. Not every system knows, and none knows what is plugged into the socket of a loudspeaker.
    pub headphones: bool,
    /// The devices, as last listed; see [`Output::list_devices`].
    pub devices: Vec<String>,
}

#[derive(Default)]
struct Board {
    status: OutputStatus,
    news: Vec<OutputNews>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Keeps the mixer on an output that works. The time is given from outside, so that the tests can run it.
struct Keeper<B> {
    backend: B,
    mixer: MixerHandle,
    chosen: Option<String>,
    follower: OutputFollower,
    stream: Option<(OpenStream, StreamLink)>,
    /// Buffers filled by the last check.
    beats: u32,
    listed: Duration,
    /// Whether the chosen device was among those last listed.
    present: bool,
    now: Duration,
    board: Arc<Mutex<Board>>,
}

impl<B: OutputBackend> Keeper<B> {
    fn new(backend: B, mixer: MixerHandle, board: Arc<Mutex<Board>>) -> Self {
        Self {
            backend,
            mixer,
            chosen: None,
            follower: OutputFollower::default(),
            stream: None,
            beats: 0,
            listed: Duration::ZERO,
            present: false,
            now: Duration::ZERO,
            board,
        }
    }

    fn tell(&self, news: OutputNews) {
        let mut board = lock(&self.board);
        if board.news.len() < MAX_NEWS {
            board.news.push(news);
        }
    }

    fn show(&self) {
        let mut board = lock(&self.board);
        board.status.device = self.stream.as_ref().map(|(s, _)| s.device.clone());
        board.status.channels = self.stream.as_ref().map_or(0, |(s, _)| s.channels);
        board.status.headphones = self.stream.as_ref().is_some_and(|(s, _)| s.headphones);
        board.status.stands_in = self.follower.is_fallback() && self.stream.is_some();
    }

    fn list(&mut self) {
        let devices = self.backend.devices();
        self.present = self.chosen.as_ref().is_some_and(|c| devices.contains(c));
        self.listed = self.now;
        lock(&self.board).status.devices = devices;
    }

    /// Takes the player's choice of the device, None for the default one of the system.
    fn choose(&mut self, device: Option<String>) {
        let bare = |device: String| match device.strip_prefix(PREFIX) {
            Some(name) => name.to_owned(),
            None => device,
        };
        self.chosen = device.map(bare).filter(|d| !d.is_empty());
        self.follower.start(self.chosen.is_some(), false, self.now);
        self.reopen();
    }

    fn open(&mut self, device: Option<&str>) -> Result<(), OutputError> {
        // the device may be the same one, and two streams would share one mixer
        self.stream = None;
        let link = StreamLink::new(self.mixer.clone());
        let stream = self.backend.open(device, link.clone())?;
        self.beats = 0;
        self.stream = Some((stream, link));
        Ok(())
    }

    fn playing(&mut self, stands_in: bool) {
        self.follower.succeeded(stands_in, self.now);
        if let Some((stream, _)) = &self.stream {
            self.tell(OutputNews::Playing {
                device: stream.device.clone(),
                stands_in,
            });
        }
        self.show();
    }

    /// The chosen device if there is one and it works, the default one otherwise.
    fn reopen(&mut self) {
        if let Some(chosen) = self.chosen.clone()
            && self.open(Some(&chosen)).is_ok()
        {
            self.playing(false);
            return;
        }
        self.reopen_default();
    }

    fn reopen_default(&mut self) {
        match self.open(None) {
            Ok(()) => {
                self.playing(self.chosen.is_some());
                if self.follower.is_fallback() {
                    self.list();
                }
            }
            Err(error) => {
                if self.follower.failed(self.now) {
                    self.tell(OutputNews::Lost(error));
                }
                self.show();
            }
        }
    }

    /// Back from the default device to the chosen one, if it's there. Nothing is tried if it isn't: that would break
    /// the sound for a moment.
    fn restore(&mut self) {
        self.list();
        let Some(chosen) = self.chosen.clone().filter(|_| self.present) else {
            self.follower.restore_failed(self.now);
            return;
        };
        match self.open(Some(&chosen)) {
            Ok(()) => self.playing(false),
            Err(error) => {
                let device = chosen;
                self.tell(OutputNews::ChosenRefused { device, error });
                self.reopen_default();
                self.follower.restore_failed(self.now);
            }
        }
    }

    fn step(&mut self, now: Duration) {
        let elapsed = now.saturating_sub(self.now);
        self.now = now;
        let mut events = 0;
        if let Some((_, link)) = &self.stream
            && link.state.lost.load(Acquire)
        {
            events |= event::DEVICE_REMOVED;
        }
        let is_silent = self.stream.is_none();
        if (is_silent || self.follower.is_fallback()) && now.saturating_sub(self.listed) >= LIST_EVERY {
            let before = self.present;
            let known = lock(&self.board).status.devices.clone();
            self.list();
            // without any sound every device which comes is worth a try, not only the chosen one
            let has_new = |known: &[String]| {
                let devices = &lock(&self.board).status.devices;
                devices.iter().any(|device| !known.contains(device))
            };
            if (self.present && !before) || (is_silent && has_new(&known)) {
                events |= event::DEVICE_ADDED;
            }
        }
        let (stream, beats) = (&self.stream, &mut self.beats);
        let action = self.follower.update(events, now, || {
            stream.as_ref().is_some_and(|(_, link)| {
                // a device which asks for nothing more is as good as gone, whatever the system says
                let count = link.state.beats.load(Relaxed);
                let alive = count != *beats && !link.state.lost.load(Acquire);
                *beats = count;
                alive
            })
        });
        match action {
            Action::None => {}
            Action::Reopen => self.reopen(),
            Action::RestorePreferred => self.restore(),
        }
        if self.stream.is_none() {
            // the sounds go on in silence, and end when they should
            let mut mixer = lock(&self.mixer);
            let frames = elapsed.as_secs_f64().min(1.0) * f64::from(mixer.rate());
            mixer.skip(frames as usize);
        }
    }
}

enum Order {
    Choose(Option<String>),
    List,
}

/// Plays a mixer on the output of the system, on threads of its own: it follows the default device as it changes,
/// or keeps to the one chosen, with the default one standing in while that is missing. Dropping it ends the sound.
pub struct Output {
    orders: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
    board: Arc<Mutex<Board>>,
}

impl Output {
    /// Plays the mixer on the given device, or on the default one, by the given backend.
    pub fn with_backend(backend: impl OutputBackend, mixer: MixerHandle, device: Option<String>) -> Self {
        let board = Arc::new(Mutex::new(Board::default()));
        let (orders, received) = channel();
        let shown = board.clone();
        let thread = std::thread::Builder::new()
            .name("sound output".into())
            .spawn(move || run(Keeper::new(backend, mixer, shown), device, &received));
        if let Err(error) = &thread {
            let error = OutputError::Device(error.to_string());
            lock(&board).news.push(OutputNews::Lost(error));
        }
        Self {
            orders: Some(orders),
            thread: thread.ok(),
            board,
        }
    }

    /// Moves the sound to the device of this name, or to the default one of the system.
    pub fn choose(&self, device: Option<String>) {
        self.order(Order::Choose(device));
    }

    /// Lists the devices again; they appear in the status a moment later.
    pub fn list_devices(&self) {
        self.order(Order::List);
    }

    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            // nobody takes it only when the thread couldn't be started, which was told already
            let _ = orders.send(order);
        }
    }

    /// Where the sound goes now.
    pub fn status(&self) -> OutputStatus {
        lock(&self.board).status.clone()
    }

    /// What happened since the last call, for the log.
    pub fn take_news(&self) -> Vec<OutputNews> {
        std::mem::take(&mut lock(&self.board).news)
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn run(mut keeper: Keeper<impl OutputBackend>, device: Option<String>, orders: &Receiver<Order>) {
    let started = Instant::now();
    keeper.choose(device);
    keeper.list();
    loop {
        match orders.recv_timeout(TICK) {
            Ok(Order::Choose(device)) => keeper.choose(device),
            Ok(Order::List) => keeper.list(),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        keeper.step(started.elapsed());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::decode::Pcm;
    use crate::mixer::Mixer;
    use crate::voice::{Bus, Input, Voice, VoiceControl, VoiceStart};

    /// A link to a mixer which plays a constant: `level` on the left, half of it on the right.
    pub(crate) fn link(level: f32) -> StreamLink {
        let (mixer, port) = Mixer::new(48_000);
        let control = Arc::new(VoiceControl::default());
        control.left.set(1.0);
        control.right.set(0.5);
        let samples = vec![(level * 32_768.0) as i16; 48_000];
        let start = VoiceStart {
            control,
            inputs: vec![Input::Pcm(Arc::new(Pcm::new(samples, 48_000)))],
            looping: true,
            start: 0,
            bus: Bus::Interface,
            loudness: level,
            speaker: None,
        };
        assert!(port.start(Voice::new(start, 48_000.0)));
        let link = StreamLink::new(Arc::new(Mutex::new(mixer)));
        link.fill(&mut [0.0; 9600]);
        link
    }

    /// Devices which exist, and those of them which refuse to open. The streams opened are played by the tests.
    #[derive(Default)]
    struct World {
        devices: Vec<&'static str>,
        broken: Vec<&'static str>,
        stream: Option<(String, StreamLink)>,
        opened: Vec<String>,
    }

    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<World>>);

    impl OutputBackend for Fake {
        fn devices(&mut self) -> Vec<String> {
            lock(&self.0).devices.iter().map(|d| (*d).to_owned()).collect()
        }
        fn open(&mut self, device: Option<&str>, link: StreamLink) -> Result<OpenStream, OutputError> {
            let mut world = lock(&self.0);
            let name = match device {
                Some(name) => *world
                    .devices
                    .iter()
                    .find(|d| **d == name)
                    .ok_or(OutputError::NoDevice)?,
                None => *world.devices.first().ok_or(OutputError::NoDevice)?,
            };
            if world.broken.contains(&name) {
                return Err(OutputError::Device("in use".into()));
            }
            link.set_format(44_100, 6, ChannelOrder::Wave);
            world.opened.push(name.to_owned());
            world.stream = Some((name.to_owned(), link));
            Ok(OpenStream {
                device: name.to_owned(),
                channels: 6,
                headphones: name.starts_with("head"),
                keep: Box::new(()),
            })
        }
    }

    struct Rig {
        fake: Fake,
        keeper: Keeper<Fake>,
        now: Duration,
        beating: bool,
    }

    impl Rig {
        fn new(devices: &[&'static str], chosen: Option<&str>) -> Self {
            let fake = Fake::default();
            lock(&fake.0).devices = devices.to_vec();
            let (mixer, _) = Mixer::new(48_000);
            let mut keeper = Keeper::new(fake.clone(), Arc::new(Mutex::new(mixer)), Arc::default());
            keeper.choose(chosen.map(str::to_owned));
            Self {
                fake,
                keeper,
                now: Duration::ZERO,
                beating: true,
            }
        }

        fn run(&mut self, seconds: f32) {
            for _ in 0..(seconds * 10.0) as u32 {
                self.now += TICK;
                let stream = lock(&self.fake.0).stream.clone();
                if let Some((_, link)) = stream
                    && self.beating
                {
                    link.fill(&mut [0.0; 64]);
                }
                self.keeper.step(self.now);
            }
        }

        fn lose(&mut self, devices: &[&'static str]) {
            let mut world = lock(&self.fake.0);
            world.devices = devices.to_vec();
            world.stream.take().unwrap().1.report_lost();
        }

        fn status(&self) -> (Option<String>, bool) {
            let status = &lock(&self.keeper.board).status;
            (status.device.clone(), status.stands_in)
        }

        fn opened(&self) -> Vec<String> {
            std::mem::take(&mut lock(&self.fake.0).opened)
        }

        fn news(&self) -> Vec<OutputNews> {
            std::mem::take(&mut lock(&self.keeper.board).news)
        }
    }

    fn on(device: &str, stands_in: bool) -> (Option<String>, bool) {
        (Some(device.to_owned()), stands_in)
    }

    #[test]
    fn the_default_device_is_followed_and_one_stream_kept() {
        let mut rig = Rig::new(&["speakers"], None);
        assert_eq!(rig.status(), on("speakers", false));
        assert_eq!(lock(&rig.keeper.mixer).rate(), 44_100);
        rig.run(10.0);
        assert_eq!(rig.opened(), ["speakers"]);
        // headphones plugged in: the stream of the old default is over
        rig.lose(&["headphones", "speakers"]);
        rig.run(0.1);
        assert_eq!(rig.status(), on("headphones", false));
        assert_eq!(rig.opened(), ["headphones"]);
        let status = lock(&rig.keeper.board).status.clone();
        assert!(status.headphones && status.channels == 6);
    }

    #[test]
    fn a_silent_death_is_noticed() {
        let mut rig = Rig::new(&["speakers"], None);
        rig.run(2.0);
        rig.opened();
        rig.beating = false;
        rig.run(2.1);
        assert!(!rig.opened().is_empty());
    }

    #[test]
    fn without_any_device_the_time_of_the_sounds_goes_on() {
        let mut rig = Rig::new(&[], None);
        assert_eq!(rig.status(), (None, false));
        assert_eq!(rig.news(), [OutputNews::Lost(OutputError::NoDevice)]);
        rig.run(30.0);
        assert_eq!(rig.news(), [], "told once");
        lock(&rig.fake.0).devices = vec!["speakers"];
        rig.run(4.1);
        assert_eq!(rig.status(), on("speakers", false));
    }

    #[test]
    fn the_only_device_is_heard_soon_after_it_comes_back() {
        // the attempts have thinned out to one in 30 s by then: wherever between two of them it comes
        for later in [0.0, 5.0, 10.0, 15.0, 20.0, 25.0] {
            let mut rig = Rig::new(&["speakers"], None);
            rig.run(2.0);
            rig.lose(&[]);
            rig.run(180.0 + later);
            assert_eq!(rig.status(), (None, false));
            lock(&rig.fake.0).devices = vec!["speakers"];
            rig.run(5.5);
            assert_eq!(rig.status(), on("speakers", false), "{later}");
        }
    }

    #[test]
    fn the_chosen_device_is_come_back_to() {
        let mut rig = Rig::new(&["speakers", "headset"], Some("headset"));
        assert_eq!(rig.status(), on("headset", false));
        rig.run(2.0);
        rig.opened();
        rig.lose(&["speakers"]);
        rig.run(12.0);
        assert_eq!(rig.status(), on("speakers", true));
        assert_eq!(
            rig.opened(),
            ["speakers"],
            "the sound isn't broken while it's away"
        );
        // back, but not ready at first
        let mut world = lock(&rig.fake.0);
        world.devices.push("headset");
        world.broken.push("headset");
        drop(world);
        rig.run(5.5);
        assert_eq!(rig.status(), on("speakers", true));
        assert!(
            rig.news()
                .iter()
                .any(|n| matches!(n, OutputNews::ChosenRefused { .. }))
        );
        lock(&rig.fake.0).broken.clear();
        rig.run(3.0);
        assert_eq!(rig.status(), on("headset", false));
        rig.opened();
        rig.run(20.0);
        assert!(rig.opened().is_empty());
    }

    #[test]
    fn the_choice_is_taken_while_it_plays() {
        let fake = Fake::default();
        lock(&fake.0).devices = vec!["speakers", "headset"];
        let (mixer, _port) = Mixer::new(48_000);
        let output = Output::with_backend(fake, Arc::new(Mutex::new(mixer)), None);
        let wait = |done: &dyn Fn(&OutputStatus) -> bool| {
            for _ in 0..500 {
                if done(&output.status()) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("{:?}", output.status());
        };
        wait(&|s| s.device.as_deref() == Some("speakers") && s.devices.len() == 2);
        // as the settings of the original have it
        output.choose(Some("OpenAL Soft on headset".into()));
        wait(&|s| s.device.as_deref() == Some("headset"));
        output.list_devices();
        assert!(!output.take_news().is_empty());
    }
}
