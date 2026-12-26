// SPDX-License-Identifier: MPL-2.0
//! What is heard of the game itself: wind, rain, steps, doors, the interface. The sounds of the world come on top of it, from a
//! [`WorldSound`].

pub mod cab;
pub(crate) mod ears;
pub mod made;
pub mod made_world;
mod rain;
pub mod running;
pub mod scenery;
pub mod trains;
pub mod voice;

use std::collections::{HashMap, HashSet};

use rsz_audio::{
    Audio, AudioOptions, BankOptions, Bus, Output, OutputMode, OutputNews, Play, SampleId, SourceId,
    SourceSetup,
};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId};
use rsz_launcher_core::settings::Settings;
use rsz_vehicle_def::cab::CabSound;
use rsz_vfs::Vfs;
use rsz_walk::WalkEvent;

use crate::camera::Shot;
use crate::content::footing::Floor;
use crate::ui::UiSound;
use crate::world::WorldSound;
use crate::world::scene::Scene;
use voice::Voice;

/// Doors are heard this far, metres.
const DOOR_RANGE: f32 = 25.0;
/// The wind is at its loudest at this speed, m/s.
const STRONG_WIND: f32 = 18.0;
/// A breeze up to this speed isn't heard, m/s: the original has no sound of the wind at all, and on a usual day a steady noise
/// wherever one goes is only tiring.
const BREEZE: f32 = 4.0;
/// How loud the strongest rain on a roof is.
const ROOF: f32 = 0.35;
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
fn wind_level(speed: f32, enclosed: bool) -> f32 {
    let strength = ((speed - BREEZE) / (STRONG_WIND - BREEZE)).clamp(0.0, 1.0);
    strength.powf(1.5) * if enclosed { 0.12 } else { 0.6 }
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
        let word = sound.output.word();
        let output = OutputMode::ALL.into_iter().find(|mode| mode.name() == word);
        Self {
            output: output.unwrap_or(OutputMode::Auto),
            head_radius: (sound.head_radius / 1000.0) as f32,
            voices: sound.voices,
        }
    }
}

/// All sound of the game.
pub struct Sound {
    /// The mixer and its sources.
    pub audio: Audio,
    output: Option<Output>,
    wind: SourceId,
    rain: SourceId,
    roof: SourceId,
    /// The rain of the installation or of the player, in place of the game's own.
    recorded_rain: Option<Voice>,
    /// How loud wind, rain and roof are now.
    levels: [f32; 3],
    steps: HashMap<Floor, Vec<SourceId>>,
    turn: usize,
    phase: f64,
    door: SampleId,
    doors: HashMap<VehicleId, std::sync::Arc<[f32]>>,
    ending: Vec<SourceId>,
    press: SourceId,
    tick: SourceId,
    shutter: SourceId,
    silent: bool,
    /// What was wrong is told once.
    told: HashSet<String>,
}

const FLOORS: [Floor; 6] = [
    Floor::Earth,
    Floor::Grass,
    Floor::Gravel,
    Floor::Stone,
    Floor::Wood,
    Floor::Metal,
];

impl Sound {
    /// Makes the sounds. Nothing is heard until [`Sound::open`].
    pub fn new(files: Option<Vfs>) -> Self {
        let options = AudioOptions {
            bank: BankOptions::default(),
            ..AudioOptions::default()
        };
        let mut audio = Audio::new(GameFiles(files.clone()), options);
        let recorded_rain = files.and_then(|files| rain::rain(&mut audio, &files));
        let around = |bus: Bus| SourceSetup {
            range: -1.0,
            bus: Some(bus),
            ..SourceSetup::default()
        };
        let mut make = |name: &str, samples: Vec<i16>, setup: SourceSetup| {
            let sample = audio.bank().generated(name, samples, made::RATE);
            audio.add_sample(sample, setup)
        };
        let wind = make("ruszyna_wind", made::wind(), around(Bus::Ambient));
        let rain = make("ruszyna_rain", made::rain(), around(Bus::Ambient));
        let roof = make("ruszyna_roof", made::rain_on_roof(), around(Bus::Ambient));
        let press = make("ruszyna_press", made::press(), SourceSetup::interface());
        let tick = make("ruszyna_tick", made::tick(), SourceSetup::interface());
        let shutter = make("ruszyna_shutter", made::shutter(), SourceSetup::interface());
        let mut steps = HashMap::new();
        for floor in FLOORS {
            let own = (0..made::STEPS).map(|number| {
                let name = format!("ruszyna_step_{floor:?}_{number}").to_lowercase();
                make(&name, made::step(floor, number), around(Bus::Environment))
            });
            steps.insert(floor, own.collect());
        }
        let door = made::door_sample(audio.bank());
        Self {
            audio,
            output: None,
            wind,
            rain,
            roof,
            recorded_rain,
            levels: [0.0; 3],
            steps,
            turn: 0,
            phase: 0.0,
            door,
            doors: HashMap::new(),
            ending: Vec::new(),
            press,
            tick,
            shutter,
            silent: false,
            told: HashSet::new(),
        }
    }

    /// Plays on the device of the system from now on.
    pub fn open(&mut self) {
        if self.output.is_none() {
            self.output = Some(Output::open(self.audio.mixer(), None));
        }
    }

    /// Whether a device plays it.
    pub fn is_open(&self) -> bool {
        self.output.is_some()
    }

    /// Mixes it as the player wants it.
    pub fn set_mixing(&mut self, mixing: &Mixing) {
        self.audio.set_options(&AudioOptions {
            output: mixing.output,
            head_radius: mixing.head_radius,
            max_voices: mixing.voices,
            ..AudioOptions::default()
        });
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

    /// The clicks of the interface.
    pub fn of_ui(&mut self, sounds: &[UiSound]) {
        // many at once are one
        if sounds.contains(&UiSound::Press) {
            self.audio.play(self.press, Play::ONCE);
        } else if sounds.contains(&UiSound::Move) {
            self.audio.play(self.tick, Play::ONCE);
        }
    }

    /// A picture was taken.
    pub fn of_picture(&mut self) {
        self.audio.play(self.shutter, Play::ONCE);
    }

    /// Something happened to the player.
    pub fn of_walk(&mut self, event: &WalkEvent, floor: Option<Floor>) {
        if let WalkEvent::Landed { speed } = event {
            self.step(floor.unwrap_or_default(), (*speed as f32 / 4.0).clamp(0.4, 1.4));
        }
    }

    fn step(&mut self, floor: Floor, gain: f32) {
        self.turn = self.turn.wrapping_add(1);
        let all = self.steps.get(&floor).or_else(|| self.steps.get(&Floor::Earth));
        if let Some(source) = all.and_then(|all| all.get(self.turn % all.len().max(1))) {
            self.audio.set_gain(*source, gain);
            self.audio.play(*source, Play::ONCE);
        }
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
        let wind = wind_level(weather.wind.length() * (1.0 + height), enclosed);
        let rain = weather.rain.clamp(0.0, 1.0).sqrt();
        // a cab with a recording of the rain on its roof needs no other
        let mut cabs = noises.iter().flat_map(|noises| &noises.cabs);
        let has_roof = cabs.any(|cab| {
            shot.inside == Some(cab.vehicle) && cab.loops.iter().any(|(sound, _)| *sound == CabSound::Rain)
        });
        let recorded = self.recorded_rain.is_some();
        let wanted = [
            wind,
            rain * match (enclosed, recorded) {
                (true, _) => 0.12,
                (false, true) => 0.0,
                (false, false) => 0.8,
            },
            // never louder than the rain outside, that of an installation either. The original has it in cabs only, not among the passengers
            rain * if enclosed && !has_roof { ROOF } else { 0.0 },
        ];
        let share = (seconds as f32 / FOLLOW).clamp(0.0, 1.0);
        for ((level, wanted), source) in self
            .levels
            .iter_mut()
            .zip(wanted)
            .zip([self.wind, self.rain, self.roof])
        {
            *level += (wanted - *level) * share;
            if *level > 0.005 {
                self.audio.set_gain(source, *level);
                self.audio.play(source, Play::LOOPING);
            } else {
                self.audio.stop(source, true);
            }
        }
        if let Some(voice) = &mut self.recorded_rain {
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
        if let Some(world) = world {
            world.update(&mut self.audio, scene, dt);
        }
        self.audio.update(dt);
        self.tell();
    }

    /// Goes on without a world: in a menu before there is one.
    pub fn idle(&mut self) {
        self.audio.update(0.0);
        self.tell();
    }

    fn steps_of(&mut self, scene: &Scene, floor: Option<Floor>) {
        let Some(player) = &scene.player else { return };
        let avatar = &player.avatar;
        let last = std::mem::replace(&mut self.phase, avatar.phase.rem_euclid(1.0));
        let walks = avatar.walk.max(avatar.run) > 0.3 && avatar.air < 0.3 && avatar.sit < 0.3;
        // each foot comes down once in a turn of the phase
        let half = |phase: f64| (phase * 2.0).floor() as i64;
        if walks && half(last) != half(self.phase) {
            let floor = match player.frame {
                Frame::World => floor.unwrap_or_default(),
                // linoleum over planks
                Frame::Vehicle(_) => Floor::Wood,
            };
            let quiet = 1.0 - 0.6 * avatar.bend as f32;
            self.step(floor, (0.35 + 0.45 * avatar.run as f32) * quiet);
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
            let begins = old.iter().zip(vehicle.doors.iter()).any(|(old, new)| {
                // it leaves its place now
                (*old == 0.0 || *old == 1.0) && *new != *old
            });
            if begins {
                let setup = SourceSetup::at(vehicle.motion.pose.position + DVec3::Y * 1.5, DOOR_RANGE);
                let source = self.audio.add_sample(self.door, setup);
                self.audio.play(source, Play::ONCE);
                self.ending.push(source);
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
        // the world tells what is spoken in it, also to who plays without sound
        self.audio.take_captions();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::glam::{DQuat, Vec2};
    use std::sync::Arc;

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

    #[test]
    fn a_storm_is_louder_than_a_calm_and_a_coach_keeps_it_out() {
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        let calm = hear(&mut sound, &of_weather(0.5, 0.0), None);
        let storm = hear(&mut sound, &of_weather(18.0, 0.0), None);
        let inside = hear(&mut sound, &of_weather(18.0, 0.0), Some(VehicleId(0)));
        assert!(
            storm > 3.0 * calm && storm > 2.0 * inside,
            "{calm} {storm} {inside}"
        );
        let rain = hear(&mut sound, &of_weather(0.0, 1.0), None);
        assert!(rain > 2.0 * calm, "{rain} {calm}");
    }

    #[test]
    fn a_usual_day_has_no_noise_of_the_wind() {
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        assert_eq!(hear(&mut sound, &of_weather(BREEZE, 0.0), None), 0.0);
        let fresh = hear(&mut sound, &of_weather(8.0, 0.0), None);
        let storm = hear(&mut sound, &of_weather(STRONG_WIND, 0.0), None);
        assert!(fresh > 0.0 && storm > 5.0 * fresh, "{fresh} {storm}");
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

    #[test]
    fn a_step_is_heard_when_a_foot_comes_down() {
        let mut sound = Sound::new(None);
        sound.audio.bank().wait();
        let mut scene = of_weather(0.0, 0.0);
        let mut player = crate::world::walking::Walking::new(DVec3::ZERO, 0.0)
            .show(0.0)
            .expect("the player");
        player.avatar.walk = 1.0;
        let mut turns = Vec::new();
        for phase in [0.1, 0.3, 0.6, 0.9, 1.1] {
            player.avatar.phase = phase;
            scene.player = Some(player);
            sound.steps_of(&scene, Some(Floor::Gravel));
            turns.push(sound.turn);
        }
        assert_eq!(turns, [0, 0, 1, 1, 2]);
        player.avatar.air = 1.0;
        player.avatar.phase = 1.6;
        scene.player = Some(player);
        sound.steps_of(&scene, None);
        assert_eq!(sound.turn, 2, "nobody steps in the air");
        drop(Arc::new(scene));
    }
}
