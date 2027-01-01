// SPDX-License-Identifier: MPL-2.0
//! What is heard of the game itself: wind, rain, steps, doors, the interface. The sounds of the world come on top of it, from a
//! [`WorldSound`]. Nothing of it is made in code: it is a recording of the installation, one the game carries ([`recorded`]), or
//! silence.

pub mod cab;
pub(crate) mod ears;
mod fireworks;
pub mod footfalls;
pub mod made_world;
mod rain;
pub mod recorded;
pub mod running;
pub mod scenery;
pub mod trains;
pub mod voice;

use std::collections::{HashMap, HashSet};

use rsz_audio::{
    Audio, AudioOptions, Bus, Output, OutputBackend, OutputMode, OutputNews, Play, ReceiverOptions,
    Resampler, SoundDef, SourceId, SourceSetup, SystemBackend,
};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::Settings;
use rsz_launcher_core::text::Language;
use rsz_vehicle_def::cab::CabSound;
use rsz_vfs::Vfs;
use rsz_walk::WalkEvent;

use crate::camera::Shot;
use crate::content::footing::Floor;
use crate::ui::UiSound;
use crate::world::WorldSound;
use crate::world::scene::Scene;
use footfalls::{Footfalls, Gait, Stand};
use voice::Voice;

/// Doors are heard this far, metres.
const DOOR_RANGE: f32 = 25.0;
/// The wind is at its loudest at this speed, m/s.
const STRONG_WIND: f32 = 18.0;
/// A breeze up to this speed isn't heard, m/s: the original has no sound of the wind at all, and on a usual day a steady noise
/// wherever one goes is only tiring.
const BREEZE: f32 = 4.0;
/// The recordings of an installation: the wind outside and inside, the rain on a roof, each with how loud it is at its strongest. That of
/// the roof is a quiet one.
const WIND: (&str, f32) = ("wind_cold", 0.9);
const WIND_INSIDE: (&str, f32) = ("wind_soft_interior", 0.8);
const ROOF: (&str, f32) = ("rainsound_default", 1.0);
/// A door by hand, opened and shut, the usual one of the vehicles of an installation.
const DOORS: [&str; 2] = ["24150_eu07_drzwi_otwarcie", "24150_eu07_drzwi_zamkniecie"];
/// How loud a button of the interface and a picture taken are.
const PRESS: f32 = 0.13;
const SHUTTER: f32 = 0.45;
/// The sounds follow a change of the weather or of the place in about this many seconds.
const FOLLOW: f32 = 0.4;

/// The sound files of a game.
struct GameFiles(Option<Vfs>);

impl rsz_audio::SoundFiles for GameFiles {
    fn find(&self, path: &str) -> Option<String> {
        let file = self.0.as_ref()?.find(path)?;
        Some(file.path().key().to_owned())
    }

    fn read(&self, path: &str) -> std::io::Result<Vec<u8>> {
        let files = self.0.as_ref().ok_or(std::io::ErrorKind::NotFound)?;
        files.read(path).map_err(std::io::Error::other)
    }
}

/// How loud a wind of this speed is, m/s: nothing up to a breeze, and a storm is the loudest.
fn wind_level(speed: f32) -> f32 {
    ((speed - BREEZE) / (STRONG_WIND - BREEZE))
        .clamp(0.0, 1.0)
        .powf(1.5)
}

/// The recording of a door which opens or shuts by hand, if the installation has it.
pub(crate) fn door(audio: &mut Audio, opens: bool, setup: SourceSetup) -> Option<SourceId> {
    let name = DOORS[usize::from(!opens)];
    recording(audio, name, setup)
}

/// A recording of the installation by its name. Nothing, and no complaint, if it has none.
pub(crate) fn recording(audio: &mut Audio, name: &str, setup: SourceSetup) -> Option<SourceId> {
    audio.bank().find_file(name, None)?;
    Some(audio.add(&SoundDef::single(name), setup))
}

/// The volumes the player set, 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volumes {
    /// Whether there is any sound.
    pub enabled: bool,
    /// Of everything.
    pub master: f32,
    /// By the buses, in their order.
    pub buses: [f32; 6],
}

/// How the player wants the sound to be mixed. All of it changes while it plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mixing {
    /// For which speakers.
    pub output: OutputMode,
    /// The radius of the head of the player \[m\], for headphones.
    pub head_radius: f32,
    /// The most sounds heard at a time.
    pub voices: u32,
}

impl Mixing {
    /// By the settings.
    pub fn of(settings: &Settings) -> Self {
        let sound = &settings.sound;
        let output = OutputMode::from_name(sound.output.word());
        Self {
            output: output.unwrap_or(OutputMode::Auto),
            head_radius: (sound.head_radius / 1000.0) as f32,
            voices: sound.voices,
        }
    }
}

/// What else the player chooses of the sound, as the settings of the original have it. All of it changes while it plays.
#[derive(Clone, Debug, PartialEq)]
pub struct Details {
    /// The language of the texts of what is spoken.
    pub language: Language,
    /// The name of the device it plays on; none for the default one of the system.
    pub device: Option<String>,
    /// The strength of the Doppler effect, 1 as in nature.
    pub doppler: f32,
    /// Whether the walls take the high tones, and not the volume alone.
    pub muffling: bool,
    /// How fast the air takes the high tones, from 0 to 10.
    pub air_absorption: f32,
    /// Whether the peaks are turned down before they come.
    pub limiter: bool,
    /// How a sound is read at another pitch than its own.
    pub resampler: Resampler,
    /// The rate it is mixed at \[Hz\]; 0 for that of the device.
    pub mixing_rate: u32,
    /// The broadcast receivers of the cabs, and the file with their stations.
    pub receiver: ReceiverOptions,
    /// Whether the rails sing before a train.
    pub rail_singing: bool,
}

impl Default for Details {
    fn default() -> Self {
        let own = AudioOptions::default();
        Self {
            language: Language::default(),
            device: None,
            doppler: own.doppler,
            muffling: own.muffling,
            air_absorption: own.air_absorption,
            limiter: own.limiter,
            resampler: own.resampler,
            mixing_rate: own.mixing_rate,
            receiver: own.receiver,
            rail_singing: own.rail_singing,
        }
    }
}

impl Details {
    /// By the settings, for a player who reads this language.
    pub fn of(settings: &Settings, language: Language) -> Self {
        let own = &settings.sound;
        Self {
            language,
            device: Some(own.device.trim().to_owned()).filter(|name| !name.is_empty()),
            doppler: own.doppler as f32,
            muffling: own.muffling,
            air_absorption: own.air_absorption as f32,
            limiter: own.limiter,
            resampler: Resampler::from_name(own.resampler.word()).unwrap_or_default(),
            mixing_rate: own.mixing_rate,
            receiver: ReceiverOptions {
                enabled: own.receiver,
                clean: own.receiver_clean,
                stations: own.receiver_stations.as_str().into(),
            },
            rail_singing: own.rail_singing,
        }
    }
}

/// All sound of the game.
pub struct Sound {
    /// The mixer and its sources.
    pub audio: Audio,
    output: Option<Output>,
    /// The device chosen by its name.
    device: Option<String>,
    options: AudioOptions,
    /// The wind outside, that inside and the rain on a roof, as far as the installation has them.
    around: [Option<SourceId>; 3],
    /// How loud they are now.
    levels: [f32; 3],
    /// The rain of the installation or of the player.
    rain: Option<Voice>,
    falls: Footfalls,
    gait: Gait,
    /// What happened to the player since the last picture.
    walked: Vec<WalkEvent>,
    doors: HashMap<VehicleId, std::sync::Arc<[f32]>>,
    ending: Vec<SourceId>,
    press: Option<SourceId>,
    shutter: Option<SourceId>,
    bangs: fireworks::Bangs,
    silent: bool,
    /// What was wrong is told once.
    told: HashSet<String>,
}

impl Sound {
    /// Finds the recordings. Nothing is heard until [`Sound::open`].
    pub fn new(files: Option<Vfs>) -> Self {
        let options = AudioOptions::default();
        let mut audio = Audio::new(GameFiles(files.clone()), options.clone());
        let rain = files.and_then(|files| rain::rain(&mut audio, &files));
        let around = [WIND, WIND_INSIDE, ROOF].map(|(name, _)| {
            let setup = SourceSetup {
                range: -1.0,
                bus: Some(Bus::Ambient),
                ..SourceSetup::default()
            };
            let source = recording(&mut audio, name, setup)?;
            // they come up from silence at their beginning
            audio.set_start(source, 0.05);
            Some(source)
        });
        let mut of_interface = |set: &str, gain: f32| {
            let sample = *recorded::samples(audio.bank(), set).first()?;
            let source = audio.add_sample(sample, SourceSetup::interface());
            audio.set_gain(source, gain);
            Some(source)
        };
        let (press, shutter) = (of_interface("press", PRESS), of_interface("shutter", SHUTTER));
        let mut falls = Footfalls::default();
        falls.prepare(&mut audio);
        Self {
            audio,
            output: None,
            device: None,
            options,
            around,
            levels: [0.0; 3],
            rain,
            falls,
            gait: Gait::default(),
            walked: Vec::new(),
            doors: HashMap::new(),
            ending: Vec::new(),
            press,
            shutter,
            bangs: fireworks::Bangs::default(),
            silent: false,
            told: HashSet::new(),
        }
    }

    /// Plays on the device of the player, or that of the system, from now on.
    pub fn open(&mut self) {
        self.open_with(SystemBackend::new());
    }

    /// The same on devices given by somebody else.
    pub fn open_with(&mut self, backend: impl OutputBackend) {
        if self.output.is_none() {
            let output = Output::with_backend(backend, self.audio.mixer(), self.device.clone());
            self.output = Some(output);
        }
    }

    /// The devices it can be played on, as they were last listed. Empty until it is open.
    pub fn devices(&self) -> Vec<String> {
        self.output
            .as_ref()
            .map_or_else(Vec::new, |output| output.status().devices)
    }

    /// Lists them anew; they are there a moment later.
    pub fn list_devices(&self) {
        if let Some(output) = &self.output {
            output.list_devices();
        }
    }

    /// Whether a device plays it.
    pub fn is_open(&self) -> bool {
        self.output.is_some()
    }

    /// Mixes it as the player wants it.
    pub fn set_mixing(&mut self, mixing: &Mixing) {
        self.options.output = mixing.output;
        self.options.head_radius = mixing.head_radius;
        self.options.max_voices = mixing.voices;
        self.audio.set_options(&self.options);
    }

    /// Takes over what else the player chose. Another device is gone over to at once.
    pub fn set_details(&mut self, details: &Details) {
        let options = &mut self.options;
        options.doppler = details.doppler;
        options.muffling = details.muffling;
        options.air_absorption = details.air_absorption;
        options.limiter = details.limiter;
        options.resampler = details.resampler;
        options.mixing_rate = details.mixing_rate;
        options.receiver = details.receiver.clone();
        options.rail_singing = details.rail_singing;
        self.audio.set_options(&self.options);
        self.audio.bank().set_language(details.language.code());
        if self.device != details.device {
            self.device.clone_from(&details.device);
            if let Some(output) = &self.output {
                output.choose(self.device.clone());
            }
        }
    }

    /// Takes over the volumes.
    pub fn set_volumes(&mut self, volumes: &Volumes) {
        self.audio.set_enabled(volumes.enabled);
        self.audio.set_master(volumes.master);
        for (bus, volume) in Bus::ALL.into_iter().zip(volumes.buses) {
            self.audio.set_volume(bus, volume);
        }
    }

    /// Nothing is heard while the window is behind others, if the player wants it so.
    pub fn set_silent(&mut self, silent: bool, volumes: &Volumes) {
        if silent != self.silent {
            self.silent = silent;
            self.audio.set_master(if silent { 0.0 } else { volumes.master });
        }
    }

    /// The clicks of the interface: of what is pressed. What is only passed over stays silent.
    pub fn of_ui(&mut self, sounds: &[UiSound]) {
        // many at once are one
        if sounds.contains(&UiSound::Press)
            && let Some(press) = self.press
        {
            self.audio.play(press, Play::ONCE);
        }
    }

    /// Bangs of the fireworks which have come to the ears.
    pub fn of_fireworks(&mut self, heard: &[crate::fireworks::Heard]) {
        self.bangs.play(&mut self.audio, heard);
    }

    /// A picture was taken.
    pub fn of_picture(&mut self) {
        if let Some(shutter) = self.shutter {
            self.audio.play(shutter, Play::ONCE);
        }
    }

    /// Something happened to the player. It is heard with the next [`Sound::update`], which knows where they are.
    pub fn of_walk(&mut self, event: &WalkEvent, _floor: Option<Floor>) {
        self.walked.push(*event);
    }

    /// Goes on with the sounds of a scene heard from a shot. `floor` is what the player stands on, `dt` the time of the world since
    /// the last picture, `seconds` that of the clock on the wall.
    pub fn update(
        &mut self,
        scene: &Scene,
        shot: &Shot,
        floor: Option<Floor>,
        world: Option<&mut Box<dyn WorldSound>>,
        dt: f64,
        seconds: f64,
    ) {
        self.audio.set_listener(ears::listener(scene, shot));
        let weather = &scene.weather;
        let noises = scene.noises.as_ref();
        let enclosed = shot.inside.is_some() && !noises.is_some_and(|noises| noises.open);
        // up in the air it blows harder
        let height = ((shot.position.y - f64::from(weather.ground)) / 60.0).clamp(0.0, 1.0) as f32;
        let wind = wind_level(weather.wind.length() * (1.0 + height));
        let rain = weather.rain.clamp(0.0, 1.0).sqrt();
        // a cab with a recording of the rain on its roof needs no other
        let mut cabs = noises.iter().flat_map(|noises| &noises.cabs);
        let has_roof = cabs.any(|cab| {
            shot.inside == Some(cab.vehicle) && cab.loops.iter().any(|(sound, _)| *sound == CabSound::Rain)
        });
        let of = |is_heard: bool, level: f32| if is_heard { level } else { 0.0 };
        let wanted = [
            of(!enclosed, wind * WIND.1),
            of(enclosed, wind * WIND_INSIDE.1),
            // the original has it in cabs only, not among the passengers
            of(enclosed && !has_roof, rain * ROOF.1),
        ];
        let share = (seconds as f32 / FOLLOW).clamp(0.0, 1.0);
        for ((level, wanted), source) in self.levels.iter_mut().zip(wanted).zip(self.around) {
            *level += (wanted - *level) * share;
            let Some(source) = source else { continue };
            if *level > 0.005 {
                self.audio.set_gain(source, *level);
                self.audio.play(source, Play::LOOPING);
            } else {
                self.audio.stop(source, true);
            }
        }
        if let Some(voice) = &mut self.rain {
            if weather.rain > 0.0 && !enclosed {
                if voice.is_combined {
                    voice.set_pitch(&mut self.audio, f64::from(weather.overcast) - 1.0);
                }
                voice.set_gain(&mut self.audio, voice.gain_at(1.0));
            }
            voice.hold_if(&mut self.audio, weather.rain > 0.0 && !enclosed);
        }
        self.steps_of(scene, floor);
        if scene.noises.is_none() {
            self.doors_of(scene);
        }
        match world {
            // it takes the texts of what began with the picture before
            Some(world) => world.update(&mut self.audio, scene, dt),
            None => drop(self.audio.take_captions()),
        }
        self.audio.update(dt);
        self.tell();
    }

    /// Goes on without a world: in a menu before there is one.
    pub fn idle(&mut self) {
        self.audio.update(0.0);
        self.audio.take_captions();
        self.tell();
    }

    fn steps_of(&mut self, scene: &Scene, floor: Option<Floor>) {
        self.falls.clear(&mut self.audio);
        let walked = std::mem::take(&mut self.walked);
        let Some(player) = &scene.player else { return };
        let stand = Stand::new(scene, player.frame, player.feet, player.yaw, floor);
        let (falls, audio) = (&mut self.falls, &mut self.audio);
        for event in walked {
            match event {
                WalkEvent::Jumped => falls.jump(audio, scene, &stand),
                WalkEvent::Landed { speed } => falls.land(audio, scene, &stand, speed),
                WalkEvent::Climbed => falls.cloth(audio, scene, &stand, 0.4),
                WalkEvent::Sat(_) | WalkEvent::Stood => falls.cloth(audio, scene, &stand, 0.25),
                _ => {}
            }
        }
        if let Some(tread) = self.gait.follow(&player.avatar) {
            falls.tread(audio, scene, &stand, tread);
        }
    }

    fn doors_of(&mut self, scene: &Scene) {
        for source in std::mem::take(&mut self.ending) {
            if self.audio.is_playing(source) {
                self.ending.push(source);
            } else {
                self.audio.remove(source);
            }
        }
        self.doors.retain(|id, _| scene.vehicle(*id).is_some());
        for vehicle in &scene.vehicles {
            let old = self
                .doors
                .insert(vehicle.id, std::sync::Arc::clone(&vehicle.doors));
            let Some(old) = old.filter(|old| !std::sync::Arc::ptr_eq(old, &vehicle.doors)) else {
                continue;
            };
            let mut moved = old.iter().zip(vehicle.doors.iter());
            // it leaves its place now
            let begins = moved.find(|(old, new)| (**old == 0.0 || **old == 1.0) && new != old);
            if let Some((old, new)) = begins {
                let setup = SourceSetup::at(vehicle.motion.pose.position + DVec3::Y * 1.5, DOOR_RANGE);
                if let Some(source) = door(&mut self.audio, new > old, setup) {
                    self.audio.play(source, Play::ONCE);
                    self.ending.push(source);
                }
            }
        }
    }

    fn tell(&mut self) {
        for news in self.output.iter().flat_map(Output::take_news) {
            let news: OutputNews = news;
            tracing::info!("sound: {news:?}");
        }
        for warning in self.audio.bank().take_warnings() {
            // every vehicle of a kind misses the same files
            if self.told.len() < 10_000 && !self.told.contains(&warning) {
                tracing::warn!("sound: {warning}");
                self.told.insert(warning);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::{DQuat, Vec2};

    fn shot(inside: Option<VehicleId>) -> Shot {
        Shot {
            position: DVec3::ZERO,
            rotation: DQuat::IDENTITY,
            inside,
            view: crate::camera::View::Eyes,
            follows: None,
        }
    }

    fn hear(sound: &mut Sound, scene: &Scene, inside: Option<VehicleId>) -> f32 {
        let mut most = 0.0_f32;
        for step in 0..60 {
            sound.update(scene, &shot(inside), None, None, 1.0 / 60.0, 1.0 / 60.0);
            let mut frames = [0.0; 1600];
            sound.audio.render(&mut frames);
            if step > 30 {
                most = frames.iter().fold(most, |most, sample| most.max(sample.abs()));
            }
        }
        most
    }

    fn of_weather(wind: f32, rain: f32) -> Scene {
        let mut scene = Scene::default();
        (scene.weather.wind, scene.weather.rain) = (Vec2::new(wind, 0.0), rain);
        scene
    }

    /// A folder with a hum in place of each of these recordings, so loud.
    fn with_recordings(names: &[(&str, i16)]) -> (tempfile::TempDir, Sound) {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir(folder.path().join("sounds")).expect("a folder");
        for (name, level) in names {
            let hum: Vec<i16> = (0..24_000)
                .map(|at| if at / 40 % 2 == 0 { *level } else { -level })
                .collect();
            let file = rsz_audio::encode_wav(&hum, 1, 24_000);
            std::fs::write(folder.path().join(format!("sounds/{name}.wav")), file).expect("a file");
        }
        let files = crate::content::files::mount(folder.path(), None, None, false).expect("the files");
        let mut sound = Sound::new(Some(files));
        sound.audio.bank().wait();
        (folder, sound)
    }

    #[test]
    fn a_storm_is_louder_than_a_calm_and_a_coach_keeps_it_out() {
        let (_folder, mut sound) = with_recordings(&[
            (WIND.0, 3000),
            (WIND_INSIDE.0, 1500),
            (ROOF.0, 1000),
            ("rain-sound-loop", 3000),
        ]);
        assert_eq!(hear(&mut sound, &of_weather(BREEZE, 0.0), None), 0.0);
        let fresh = hear(&mut sound, &of_weather(8.0, 0.0), None);
        let storm = hear(&mut sound, &of_weather(STRONG_WIND, 0.0), None);
        let inside = hear(&mut sound, &of_weather(STRONG_WIND, 0.0), Some(VehicleId(0)));
        assert!(fresh > 0.0 && storm > 4.0 * fresh, "{fresh} {storm}");
        assert!(inside > 0.0 && storm > 1.5 * inside, "{storm} {inside}");
        for inside in [None, Some(VehicleId(0))] {
            assert!(hear(&mut sound, &of_weather(0.0, 1.0), inside) > 0.0);
        }
    }

    #[test]
    fn without_a_recording_there_is_silence_and_no_complaint() {
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        for inside in [None, Some(VehicleId(0))] {
            assert_eq!(hear(&mut sound, &of_weather(STRONG_WIND, 1.0), inside), 0.0);
        }
        assert!(door(&mut sound.audio, true, SourceSetup::default()).is_none());
        assert!(sound.told.is_empty(), "{:?}", sound.told);
    }

    #[test]
    fn every_output_of_the_settings_is_one_of_the_mixer() {
        use rsz_launcher_core::settings::SoundOutput;
        let mut settings = Settings::default();
        for output in SoundOutput::ALL {
            settings.sound.output = output;
            settings.sound.head_radius = 90.0;
            settings.sound.voices = 48;
            let mixing = Mixing::of(&settings);
            assert_eq!(mixing.output.name(), output.word());
            assert!((mixing.head_radius - 0.09).abs() < 1e-6);
            assert_eq!(mixing.voices, 48);
            Sound::new(None).set_mixing(&mixing);
        }
    }

    /// Two devices which play nothing, and those which were opened.
    #[derive(Clone, Default)]
    struct Devices(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl OutputBackend for Devices {
        fn devices(&mut self) -> Vec<String> {
            ["speakers", "headset"].map(str::to_owned).to_vec()
        }

        fn open(
            &mut self,
            device: Option<&str>,
            link: rsz_audio::StreamLink,
        ) -> Result<rsz_audio::OpenStream, rsz_audio::OutputError> {
            let device = device.unwrap_or("speakers").to_owned();
            link.set_format(48_000, 2, rsz_audio::ChannelOrder::Wave);
            self.0.lock().expect("the list").push(device.clone());
            Ok(rsz_audio::OpenStream {
                device,
                channels: 2,
                headphones: false,
                keep: Box::new(link),
            })
        }
    }

    #[test]
    fn the_sound_goes_to_the_device_of_the_player() {
        let devices = Devices::default();
        let of = |device: Option<&str>| Details {
            device: device.map(str::to_owned),
            ..Details::default()
        };
        let mut sound = Sound::new(None);
        sound.set_details(&of(Some("headset")));
        sound.open_with(devices.clone());
        let wait = |sound: &Sound, device: &str| {
            for _ in 0..500 {
                let status = sound.output.as_ref().map(Output::status).unwrap_or_default();
                if status.device.as_deref() == Some(device) {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            panic!("it never came to the {device}");
        };
        wait(&sound, "headset");
        assert_eq!(*devices.0.lock().expect("the list"), ["headset"]);
        sound.set_details(&of(None));
        wait(&sound, "speakers");
        // other choices leave the device alone
        sound.set_details(&of(None));
        sound.set_mixing(&Mixing::of(&Settings::default()));
        assert_eq!(devices.0.lock().expect("the list").len(), 2);
    }

    #[test]
    fn what_the_player_chooses_reaches_the_mixer_and_stays_there() {
        let mut sound = Sound::new(None);
        let details = Details {
            language: Language::English,
            doppler: 1.0,
            muffling: false,
            air_absorption: 2.0,
            limiter: false,
            resampler: Resampler::Sinc,
            mixing_rate: 96_000,
            receiver: ReceiverOptions {
                enabled: false,
                clean: true,
                stations: "mine.txt".into(),
            },
            rail_singing: false,
            ..Details::default()
        };
        sound.set_details(&details);
        sound.set_mixing(&Mixing::of(&Settings::default()));
        assert_eq!(sound.audio.doppler(), 1.0);
        assert_eq!(&*sound.audio.bank().language(), "en");
        assert_eq!(*sound.audio.receiver(), details.receiver);
        assert!(!sound.audio.has_rail_singing());
        assert_eq!(sound.audio.mixer().lock().expect("the mixer").rate(), 96_000);
        let options = &sound.options;
        assert!(!options.limiter && !options.muffling && options.air_absorption == 2.0);
        assert_eq!(options.resampler, Resampler::Sinc);
        assert_eq!(
            Details::of(&Settings::default(), Language::English).language,
            Language::English
        );
    }

    #[test]
    fn a_step_and_a_landing_are_heard_from_the_feet_and_nothing_in_the_air() {
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        let mut scene = of_weather(0.0, 0.0);
        let mut player = crate::world::walking::Walking::new(DVec3::ZERO, 0.0)
            .show(0.0)
            .expect("the player");
        player.avatar.walk = 1.0;
        let mut counts = Vec::new();
        for phase in [0.1, 0.3, 0.6, 0.9, 1.1] {
            player.avatar.phase = phase;
            scene.player = Some(player);
            sound.steps_of(&scene, Some(Floor::Gravel));
            counts.push(sound.falls.count());
        }
        assert_eq!(counts, [0, 0, 1, 1, 2]);
        player.avatar.air = 1.0;
        player.avatar.phase = 1.6;
        scene.player = Some(player);
        sound.steps_of(&scene, None);
        assert_eq!(sound.falls.count(), 2, "nobody steps in the air");
        // clothes and the ballast under both feet
        sound.of_walk(&WalkEvent::Jumped, None);
        sound.steps_of(&scene, Some(Floor::Gravel));
        assert_eq!(sound.falls.count(), 4);
        for (speed, more) in [(0.5, 0), (3.0, 1)] {
            let before = sound.falls.count();
            sound.of_walk(&WalkEvent::Landed { speed }, None);
            sound.steps_of(&scene, Some(Floor::Gravel));
            assert_eq!(sound.falls.count(), before + more, "at {speed} m/s");
        }
    }
}
