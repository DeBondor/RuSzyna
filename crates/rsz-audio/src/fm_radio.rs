// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/fmradio.cpp
//! The broadcast receiver of a cab: stations of the internet at frequencies of the FM band, noise between them, and the
//! loudspeaker of the set. Which stations there are is up to the player: none comes with the game, and without any
//! nothing is ever asked of the network.

use rsz_core::VehicleId;
use rsz_core::glam::DVec3;

use crate::dsp::{Speaker, SpeakerFilter};
use crate::live::{LiveFeed, LiveSetup};
use crate::placement::Placement;
use crate::scene::SourceSetup;
use crate::system::{Audio, SourceId};
use crate::voice::Bus;
use crate::webstream::{StreamState, WebStream};

/// The ends of the FM band, MHz.
pub const FM_BAND: (f32, f32) = (87.5, 108.0);

/// Of the sound made here, Hz.
const RATE: u32 = 44_100;
/// Made at once, and the pieces waiting at most: so few that the sound follows the knobs.
const PIECE: usize = RATE as usize / 40;
const PIECES: usize = 6;
/// Seconds of a station gathered before it is let through.
const GATHERED: f32 = 1.0;
/// How far from its frequency a station is heard at all, and undisturbed, MHz.
const CAPTURE: f32 = 0.15;
const CLEAN: f32 = 0.03;
/// Seconds the knob has to stay at a station before its stream is asked for.
const SETTLE: f64 = 0.1;
/// Seconds a stream is kept after the knob left it.
const LINGER: f64 = 8.0;
/// The noise between the stations, and the share of it left under a clear one.
const NOISE: f32 = 0.3;
const CARRIER_NOISE: f32 = 0.02;
/// The crackle when the set locks on a station or loses it: its level, the share of the samples with a spike, and seconds.
const CRACKLE: f32 = 0.25;
const CRACKLE_DENSITY: f32 = 0.12;
const CRACKLE_DECAY: f32 = 0.008;
const CRACKLE_LENGTH: f32 = 0.04;
/// Above this level the peaks are rounded off.
const KNEE: f32 = 0.9;
/// How loud a broadcast is with the knob all the way up: the sounds of a cab are short and loud, it isn't.
const LOUDNESS: f32 = 3.0;
/// The most entries of a list.
const MAX_STATIONS: usize = 1000;

/// A station of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Station {
    /// Its name.
    pub name: String,
    /// The address of its stream.
    pub address: String,
    /// MHz
    pub frequency: f32,
}

impl Station {
    /// Reads a list: a line for each station with its name, the address of its stream (plain http) and its frequency,
    /// separated by semicolons. Lines which begin with `#` or `//` are remarks. What can't be used is left out with a
    /// warning.
    pub fn read_list(text: &str, warnings: &mut Vec<String>) -> Vec<Self> {
        let mut stations = Vec::new();
        for (index, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with("//") {
                continue;
            }
            let number = index + 1;
            if stations.len() == MAX_STATIONS {
                warnings.push(format!(
                    "line {number}: more than {MAX_STATIONS} stations, the rest is left out"
                ));
                break;
            }
            // the address may have semicolons of its own
            let parts = line
                .split_once(';')
                .and_then(|(name, rest)| rest.rsplit_once(';').map(|(address, at)| (name, address, at)));
            let Some((name, address, frequency)) = parts else {
                warnings.push(format!("line {number}: expected \"name; address; frequency\""));
                continue;
            };
            let frequency = frequency.trim().replace(',', ".");
            let frequency = crate::tokens::leading_number(&frequency).unwrap_or(0.0);
            let address = address.trim();
            if address.is_empty() || !(FM_BAND.0..=FM_BAND.1).contains(&frequency) {
                warnings.push(format!(
                    "line {number}: expected an address and a frequency of {} to {} MHz for \"{}\"",
                    FM_BAND.0,
                    FM_BAND.1,
                    name.trim()
                ));
                continue;
            }
            stations.push(Self {
                name: name.trim().to_owned(),
                address: address.to_owned(),
                frequency,
            });
        }
        stations
    }
}

/// How the receiver is set.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FmState {
    /// Switched on, with somebody in the cab.
    pub power: bool,
    /// MHz
    pub frequency: f32,
    /// The knob, 0-1.
    pub volume: f32,
}

/// Where the sound of a station comes from.
trait Broadcast: Send {
    fn rate(&self) -> u32;
    fn available(&self) -> usize;
    fn read(&mut self, out: &mut [f32]) -> usize;
    fn state(&self) -> StreamState;
    fn take_news(&mut self) -> Vec<String>;
}

impl Broadcast for WebStream {
    fn rate(&self) -> u32 {
        WebStream::rate(self)
    }
    fn available(&self) -> usize {
        WebStream::available(self)
    }
    fn read(&mut self, out: &mut [f32]) -> usize {
        WebStream::read(self, out)
    }
    fn state(&self) -> StreamState {
        WebStream::state(self)
    }
    fn take_news(&mut self) -> Vec<String> {
        WebStream::take_news(self)
    }
}

type Opener = Box<dyn FnMut(&str) -> Box<dyn Broadcast> + Send>;

/// The set without its place in the world: the knobs in, samples out.
struct Receiver {
    stations: Vec<Station>,
    open: Opener,
    news: Vec<String>,
    /// The station whose stream is kept, and the one at the knob.
    stream: Option<(usize, Box<dyn Broadcast>)>,
    candidate: Option<usize>,
    /// Seconds the knob has been at the candidate, and away from the station.
    settled: f64,
    away: f64,
    /// The stream is held back until enough of it is there.
    gathering: bool,
    /// How well the station is heard, and how strong its signal is, 0-1.
    reception: f32,
    carrier: f32,
    locked: bool,
    crackle: Option<usize>,
    /// The two samples of the station the place is between.
    phase: f64,
    around: [f32; 2],
    /// None for the clean sound without a loudspeaker.
    speaker: Option<SpeakerFilter>,
    random: u32,
}

impl Receiver {
    fn new(stations: Vec<Station>, speaker: Option<Speaker>, open: Opener) -> Self {
        Self {
            stations,
            open,
            news: Vec::new(),
            stream: None,
            candidate: None,
            settled: 0.0,
            away: 0.0,
            gathering: true,
            reception: 0.0,
            carrier: 0.0,
            locked: false,
            crackle: None,
            phase: 0.0,
            around: [0.0; 2],
            speaker: speaker.map(|speaker| SpeakerFilter::new(speaker, RATE as f32)),
            random: 0x2545_f491,
        }
    }

    fn switch_off(&mut self) {
        self.stream = None;
        self.candidate = None;
        self.reception = 0.0;
        self.carrier = 0.0;
        self.locked = false;
        self.crackle = None;
    }

    /// The station heard at a frequency: the nearest.
    fn station_at(&self, frequency: f32) -> Option<usize> {
        let away = |index: &usize| (self.stations[*index].frequency - frequency).abs();
        (0..self.stations.len())
            .filter(|index| away(index) < CAPTURE)
            .min_by(|a, b| away(a).total_cmp(&away(b)))
    }

    fn tune(&mut self, frequency: f32, dt: f64) {
        let candidate = self.station_at(frequency);
        if candidate == self.candidate {
            self.settled += dt;
        } else {
            self.candidate = candidate;
            self.settled = 0.0;
        }
        let current = self.stream.as_ref().map(|(station, _)| *station);
        // stations passed quickly aren't asked for
        if let Some(index) = candidate
            && candidate != current
            && self.settled >= SETTLE
        {
            let Station { name, address, .. } = &self.stations[index];
            self.news.push(format!("radio receiver: tuned to \"{name}\""));
            self.stream = Some((index, (self.open)(address)));
            self.gathering = true;
            self.phase = 0.0;
            self.around = [0.0; 2];
        }
        if let Some((station, stream)) = &mut self.stream {
            self.news.append(&mut stream.take_news());
            if Some(*station) == candidate {
                self.away = 0.0;
            } else {
                self.away += dt;
                if self.away > LINGER {
                    self.stream = None;
                }
            }
        }
        self.news.truncate(MAX_STATIONS);
    }

    /// The strength of the signal at the knob, which falls off beside the frequency of the station.
    fn signal(&mut self, frequency: f32) -> f32 {
        let carrier = self.candidate.map_or(0.0, |index| {
            let distance = (self.stations[index].frequency - frequency).abs();
            let off = ((distance - CLEAN) / (CAPTURE - CLEAN)).clamp(0.0, 1.0);
            1.0 - off * off * (3.0 - 2.0 * off)
        });
        // the thresholds are apart, so that it doesn't crackle all the time at the edge
        let locked = if self.locked {
            carrier > 0.4
        } else {
            carrier >= 0.6
        };
        if locked != self.locked {
            self.locked = locked;
            self.crackle = Some(0);
        }
        carrier
    }

    /// Fills `out` with the station, if there is one to be heard, and tells how well it is.
    fn station(&mut self, carrier: f32, out: &mut [f32; PIECE]) -> f32 {
        let Some((station, stream)) = &mut self.stream else {
            return 0.0;
        };
        // another one may still be kept
        if Some(*station) != self.candidate {
            return 0.0;
        }
        let rate = stream.rate();
        if self.gathering && rate > 0 && stream.available() >= (rate as f32 * GATHERED) as usize {
            self.gathering = false;
        }
        if self.gathering {
            return 0.0;
        }
        let step = f64::from(rate) / f64::from(RATE);
        let needed = (self.phase + step * PIECE as f64) as usize;
        let mut input = vec![0.0; needed];
        if stream.read(&mut input) < needed {
            // run out: the rest of the piece is silent, and it is held back until the reserve is there again
            self.gathering = true;
        }
        let mut input = input.into_iter();
        for out in out.iter_mut() {
            self.phase += step;
            while self.phase >= 1.0 {
                self.around = [self.around[1], input.next().unwrap_or(0.0)];
                self.phase -= 1.0;
            }
            *out = self.around[0] + (self.around[1] - self.around[0]) * self.phase as f32;
        }
        carrier
    }

    /// The next piece of what the set gives.
    fn piece(&mut self, frequency: f32, clean: bool) -> [f32; PIECE] {
        let mut out = [0.0; PIECE];
        let carrier = self.signal(frequency);
        let reception = self.station(carrier, &mut out);
        let steps = [reception - self.reception, carrier - self.carrier].map(|way| way / PIECE as f32);
        for (index, out) in out.iter_mut().enumerate() {
            let t = (index + 1) as f32;
            let heard = (self.reception + steps[0] * t).clamp(0.0, 1.0);
            let strength = (self.carrier + steps[1] * t).clamp(0.0, 1.0);
            self.random ^= self.random << 13;
            self.random ^= self.random >> 17;
            self.random ^= self.random << 5;
            let noise = self.random as f32 * (2.0 / 4_294_967_296.0) - 1.0;
            if heard < 0.999 {
                // off the frequency the peaks are cut off, the farther the more
                let ceiling = 0.05 + 0.95 * heard;
                *out = (*out * (1.0 + 2.0 * (1.0 - heard))).clamp(-ceiling, ceiling);
            }
            // the signal itself pushes the noise down, whether there is anything to hear on it or not
            let quiet = (1.0 - strength).powi(2).max(CARRIER_NOISE);
            *out = *out * heard.sqrt() + noise * quiet * NOISE;
            if let Some(at) = &mut self.crackle {
                let time = *at as f32 / RATE as f32;
                if noise.abs() > 1.0 - CRACKLE_DENSITY {
                    *out += CRACKLE.copysign(noise) * (-time / CRACKLE_DECAY).exp();
                }
                *at += 1;
                if time >= CRACKLE_LENGTH {
                    self.crackle = None;
                }
            }
        }
        self.reception = reception;
        self.carrier = carrier;
        if let Some(speaker) = self.speaker.as_mut().filter(|_| !clean) {
            speaker.process(&mut out);
        }
        for sample in &mut out {
            let level = sample.abs();
            if level > KNEE {
                let limited = KNEE + (1.0 - KNEE) * ((level - KNEE) / (1.0 - KNEE)).tanh();
                *sample = limited.copysign(*sample);
            }
        }
        out
    }
}

/// The receiver standing in a cab.
pub struct FmRadio {
    receiver: Receiver,
    place: SourceSetup,
    playing: Option<(SourceId, LiveFeed)>,
}

impl FmRadio {
    /// A set at the given place of the vehicle, heard within `range` metres. `speaker` is [`Speaker::Cheap`] or
    /// [`Speaker::Wooden`]; None for the sound of the stations as it is.
    pub fn new(
        stations: Vec<Station>,
        speaker: Option<Speaker>,
        vehicle: VehicleId,
        offset: DVec3,
        range: f32,
    ) -> Self {
        let open: Opener = Box::new(|address| Box::new(WebStream::open(address)));
        Self::with_opener(stations, speaker, vehicle, offset, range, open)
    }

    fn with_opener(
        stations: Vec<Station>,
        speaker: Option<Speaker>,
        vehicle: VehicleId,
        offset: DVec3,
        range: f32,
        open: Opener,
    ) -> Self {
        Self {
            receiver: Receiver::new(stations, speaker, open),
            place: SourceSetup {
                owner: Some(vehicle),
                placement: Placement::Internal,
                range: range.max(1.0),
                offset,
                bus: Some(Bus::Radio),
                ..SourceSetup::default()
            },
            playing: None,
        }
    }

    /// The frequency a set begins at, MHz: the first station of the list, or the middle of the band.
    pub fn first_frequency(&self) -> f32 {
        let stations = &self.receiver.stations;
        stations
            .first()
            .map_or((FM_BAND.0 + FM_BAND.1) / 2.0, |station| station.frequency)
    }

    /// Whether its loudspeaker is among the sources of the sound, with a station or only with noise.
    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// The station being received, and how its stream is doing.
    pub fn station(&self) -> Option<(&Station, StreamState)> {
        let (station, stream) = self.receiver.stream.as_ref()?;
        Some((&self.receiver.stations[*station], stream.state()))
    }

    /// Plays on, by the knobs as they are now. To be called every frame before [`Audio::update`], also with the set
    /// switched off: only then does it end.
    pub fn update(&mut self, audio: &mut Audio, state: &FmState, dt: f64) {
        let here = self
            .place
            .owner
            .is_some_and(|owner| audio.carrier_position(owner).is_some());
        let (enabled, clean) = (audio.receiver().enabled, audio.receiver().clean);
        if !state.power || !enabled || !here || !audio.is_enabled() {
            self.receiver.switch_off();
            if let Some((source, _)) = self.playing.take() {
                audio.remove(source);
            }
            return;
        }
        let frequency = if state.frequency.is_finite() {
            state.frequency.clamp(FM_BAND.0, FM_BAND.1)
        } else {
            FM_BAND.0
        };
        self.receiver.tune(frequency, dt);
        if let Some((source, _)) = self.playing.take_if(|(_, feed)| feed.is_closed()) {
            audio.remove(source);
        }
        let (source, feed) = self.playing.get_or_insert_with(|| {
            let live = LiveSetup {
                rate: RATE,
                reserve: 0.05,
                longest_delay: 1.0,
            };
            audio.add_live(live, self.place.clone())
        });
        // squared, as the knobs of such sets go
        audio.set_gain(*source, state.volume.clamp(0.0, 1.0).powi(2));
        while feed.waiting() < PIECES * PIECE {
            let piece = self
                .receiver
                .piece(frequency, clean)
                .map(|sample| sample * LOUDNESS);
            if feed.push(&piece) < PIECE {
                break;
            }
        }
    }

    /// What happened since the last call, for the log.
    pub fn take_news(&mut self) -> Vec<String> {
        std::mem::take(&mut self.receiver.news)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::tests::MemoryFiles;
    use crate::system::AudioOptions;
    use std::sync::{Arc, Mutex};

    /// A tone of 1 kHz without an end.
    struct Tone(usize, u32);

    impl Broadcast for Tone {
        fn rate(&self) -> u32 {
            self.1
        }
        fn available(&self) -> usize {
            1 << 20
        }
        fn read(&mut self, out: &mut [f32]) -> usize {
            for out in out.iter_mut() {
                *out = (self.0 as f32 / self.1 as f32 * 1000.0 * std::f32::consts::TAU).sin() * 0.5;
                self.0 += 1;
            }
            out.len()
        }
        fn state(&self) -> StreamState {
            StreamState::Receiving
        }
        fn take_news(&mut self) -> Vec<String> {
            Vec::new()
        }
    }

    fn stations() -> Vec<Station> {
        let mut warnings = Vec::new();
        let list = "# mine\n\nOne; http://a/x;1 ; 90,5\r\nTwo;http://b/;101.2 MHz\n";
        let stations = Station::read_list(list, &mut warnings);
        assert_eq!(warnings, Vec::<String>::new());
        stations
    }

    fn rig(speaker: Option<Speaker>) -> (Receiver, Arc<Mutex<Vec<String>>>) {
        let opened = Arc::new(Mutex::new(Vec::new()));
        let log = opened.clone();
        let open: Opener = Box::new(move |address| {
            log.lock().unwrap().push(address.to_owned());
            Box::new(Tone(0, 32_000))
        });
        (Receiver::new(stations(), speaker, open), opened)
    }

    fn level(samples: &[f32], frequency: f32) -> f32 {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, s) in samples.iter().enumerate() {
            let (sin, cos) = (std::f32::consts::TAU * frequency * i as f32 / RATE as f32).sin_cos();
            re += s * cos;
            im += s * sin;
        }
        re.hypot(im) * 2.0 / samples.len() as f32
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    /// Lets the set play at a frequency.
    fn listen(receiver: &mut Receiver, frequency: f32, seconds: f64) -> Vec<f32> {
        let mut out = Vec::new();
        for _ in 0..(seconds * 40.0) as usize {
            receiver.tune(frequency, 0.025);
            out.extend(receiver.piece(frequency, false));
        }
        out
    }

    #[test]
    fn the_list() {
        let stations = stations();
        assert_eq!(
            stations[0],
            Station {
                name: "One".into(),
                address: "http://a/x;1".into(),
                frequency: 90.5
            }
        );
        assert_eq!(stations[1].frequency, 101.2);
        let mut warnings = Vec::new();
        let list = "\u{feff}//\nx\nx;y\nA;;90\nB;http://b;80\nC;http://c;nan\n";
        assert_eq!(Station::read_list(list, &mut warnings), []);
        assert_eq!(warnings.len(), 5, "{warnings:?}");
        assert!(warnings[0].starts_with("line 2") && warnings[4].contains("\"C\""));
    }

    #[test]
    fn noise_between_the_stations_and_the_tone_on_one() {
        let (mut receiver, opened) = rig(None);
        let between = listen(&mut receiver, 95.0, 1.0);
        assert!((rms(&between) - NOISE / 3.0_f32.sqrt()).abs() < 0.01);
        assert!(opened.lock().unwrap().is_empty());
        let on = listen(&mut receiver, 90.5, 1.0);
        assert_eq!(*opened.lock().unwrap(), ["http://a/x;1"]);
        assert!((level(&on[22_050..], 1000.0) - 0.5).abs() < 0.01);
        assert!(rms(&on[22_050..]) < 0.36, "the noise is gone");
        // beside it, the peaks are cut off and the noise comes back
        let beside = listen(&mut receiver, 90.6, 1.0);
        let tone = level(&beside[22_050..], 1000.0);
        assert!(tone > 0.02 && tone < 0.35, "{tone}");
    }

    #[test]
    fn stations_passed_quickly_are_left_alone_and_the_last_one_is_kept() {
        let (mut receiver, opened) = rig(Some(Speaker::Cheap));
        for step in 0..60 {
            let frequency = 90.0 + step as f32 * 0.25;
            receiver.tune(frequency, 0.02);
        }
        assert!(opened.lock().unwrap().is_empty());
        listen(&mut receiver, 101.2, 0.5);
        assert_eq!(opened.lock().unwrap().len(), 1);
        // away for less than eight seconds: the same stream goes on
        listen(&mut receiver, 95.0, 5.0);
        listen(&mut receiver, 101.2, 1.0);
        assert_eq!(opened.lock().unwrap().len(), 1);
        listen(&mut receiver, 95.0, 9.0);
        assert!(receiver.stream.is_none());
        listen(&mut receiver, 101.2, 1.0);
        assert_eq!(opened.lock().unwrap().len(), 2);
    }

    #[test]
    fn the_clean_sound_goes_past_the_loudspeaker() {
        let on_the_tone = |speaker: Option<Speaker>, clean: bool| {
            let (mut receiver, _) = rig(speaker);
            let mut out = Vec::new();
            for _ in 0..40 {
                receiver.tune(90.5, 0.025);
                out.extend(receiver.piece(90.5, clean));
            }
            level(&out[22_050..], 1000.0)
        };
        let [bare, clean, through] = [
            on_the_tone(None, false),
            on_the_tone(Some(Speaker::Wooden), true),
            on_the_tone(Some(Speaker::Wooden), false),
        ];
        assert_eq!(clean, bare);
        assert!((through - bare).abs() > 0.05, "{through} {bare}");
    }

    #[test]
    fn a_set_in_the_cab() {
        let mut audio = Audio::new(
            MemoryFiles::default(),
            AudioOptions {
                threads: false,
                ..AudioOptions::default()
            },
        );
        let vehicle = VehicleId(1);
        let opener: Opener = Box::new(|_| Box::new(Tone(0, 48_000)));
        let mut radio =
            FmRadio::with_opener(stations(), Some(Speaker::Wooden), vehicle, DVec3::Z, 15.0, opener);
        let mut state = FmState {
            power: true,
            frequency: radio.first_frequency(),
            volume: 0.5,
        };
        // without its vehicle there is no set
        radio.update(&mut audio, &state, 0.01);
        assert_eq!(audio.counts().0, 0);
        audio.set_carrier(vehicle, rsz_core::Pose::IDENTITY, Default::default());
        audio.set_listener(crate::Listener {
            vehicle: Some(vehicle),
            place: crate::ListenerPlace::FrontCab,
            ..Default::default()
        });
        let play = |audio: &mut Audio, radio: &mut FmRadio, state: &FmState, frames: usize| {
            let mut peak = 0.0_f32;
            for frame in 0..frames {
                radio.update(audio, state, 0.01);
                audio.update(0.01);
                let mut out = [0.0; 960];
                audio.render(&mut out);
                if frame > frames / 2 {
                    peak = out.iter().fold(peak, |m, s| m.max(s.abs()));
                }
            }
            peak
        };
        let half = play(&mut audio, &mut radio, &state, 100);
        assert_eq!(radio.station().unwrap().0.name, "One");
        assert!(radio.take_news()[0].contains("One"));
        state.volume = 1.0;
        let full = play(&mut audio, &mut radio, &state, 100);
        assert!((full / half - 4.0).abs() < 0.3, "{half} {full}");
        // the player wants no receivers: the stream is let go of as if it were switched off, and comes back with them
        let mut options = AudioOptions::default();
        options.receiver.enabled = false;
        audio.set_options(&options);
        assert_eq!(play(&mut audio, &mut radio, &state, 60), 0.0);
        assert!(radio.station().is_none() && !radio.is_playing());
        audio.set_options(&AudioOptions::default());
        assert!(play(&mut audio, &mut radio, &state, 100) > 0.0);
        state.power = false;
        assert_eq!(play(&mut audio, &mut radio, &state, 60), 0.0);
        assert_eq!(audio.counts(), (0, 0));
        assert!(radio.station().is_none());
    }
}
