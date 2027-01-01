// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/railsinging.cpp
//! The singing of the rails by the listener, looked for along the tracks and played.

use std::thread::JoinHandle;

use rsz_core::glam::DVec3;
use rsz_core::{TrackId, VehicleId};

use super::model::{
    Heard, PARTS, Train, Tuning, Way, cab_share, combine, effective_axles, hear, listener_pitch,
};
use super::synth::make_sound;
use crate::placement::Placement;
use crate::scene::SourceSetup;
use crate::source::Play;
use crate::spatial::{REFERENCE_SHARE, VELOCITY_LIMIT};
use crate::system::{Audio, SourceId};

/// Seconds between two looks at the rails and the trains.
const SCAN_EVERY: f64 = 0.1;
/// Metres from the listener a rail is heard from.
const REACH: f64 = 25.0;
/// Metres along the rails within which the tracks are the same line.
const LINE_SPAN: f64 = 60.0;
/// The most tracks a walk along the rails goes through.
const MAX_STEPS: u32 = 1000;
/// How fast the volume follows what the scan found, 1/s.
const EASING: f64 = 4.0;
/// The range of the sound of a rail, metres.
const RANGE: f32 = 200.0;
/// The lines heard at once.
const LINES: usize = 2;
const SOUND_RATE: u32 = 44_100;
const SOUND_SEED: u32 = 0x5EED_5EED;
const NAMES: [&str; PARTS] = [
    "#railsinging",
    "#railsinging.smacks.near",
    "#railsinging.smacks.far",
    "#railsinging.plums.near",
    "#railsinging.plums.far",
];

/// What surrounds a track; the rail is louder in some of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Surroundings {
    /// Open ground.
    #[default]
    Open,
    /// A tunnel around the track.
    Tunnel,
    /// A bridge under it, the loudest.
    Bridge,
}

impl Surroundings {
    fn factor(self) -> f64 {
        match self {
            Surroundings::Open => 1.0,
            Surroundings::Tunnel => 1.3,
            Surroundings::Bridge => 1.5,
        }
    }
}

/// The point of a track nearest the listener.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailPoint {
    /// The track the point is on.
    pub track: TrackId,
    /// Metres along the track from its first end.
    pub position: f64,
    /// The point in the world, metres.
    pub point: DVec3,
    /// Which way the track runs there, from its first end to the second.
    pub direction: DVec3,
}

/// The rail joints of a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    /// Metres between two of them.
    pub spacing: f64,
}

/// The track which follows another one, as the switches are set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextTrack {
    /// The track which follows.
    pub track: TrackId,
    /// Entered at its first end, to be run through towards the second.
    pub forward: bool,
    /// A switch or a crossing.
    pub switch: bool,
}

/// A vehicle standing or running on a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailVehicle {
    /// Which vehicle it is.
    pub vehicle: VehicleId,
    /// Metres along the track from its first end.
    pub position: f64,
    /// km/h, the sign doesn't matter.
    pub speed: f64,
}

/// A vehicle of a train.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainVehicle {
    /// Which vehicle it is.
    pub vehicle: VehicleId,
    /// Its place in the world, metres.
    pub position: DVec3,
    /// kg, with the load.
    pub mass: f64,
    /// 0 when the data doesn't tell, taken as 4.
    pub axles: u32,
}

/// The tracks and the trains on them, as the effect needs them. The simulation provides it.
pub trait Rails {
    /// Adds the points nearest the listener of the railway tracks (plain ones and switches) which come within `reach`
    /// metres of them.
    fn near(&self, listener: DVec3, reach: f64, found: &mut Vec<RailPoint>);
    /// The point of one track nearest the listener. None when the track is gone.
    fn nearest_on(&self, track: TrackId, listener: DVec3) -> Option<RailPoint>;
    /// The length of the track, metres.
    fn length(&self, track: TrackId) -> f64;
    /// The joints of the rails, None for welded ones.
    fn joints(&self, track: TrackId) -> Option<Joint>;
    /// What surrounds the track.
    fn surroundings(&self, track: TrackId) -> Surroundings;
    /// The track after the second end of this one (`forward`) or before the first.
    fn next(&self, track: TrackId, forward: bool) -> Option<NextTrack>;
    /// Adds the vehicles on the track.
    fn vehicles(&self, track: TrackId, found: &mut Vec<RailVehicle>);
    /// Adds the vehicles of the whole train of the given one, from its first to its last.
    fn train(&self, vehicle: VehicleId, found: &mut Vec<TrainVehicle>);
}

/// A line of rails by the listener and what its trains give, as [`listen`] finds it.
#[derive(Clone, Debug, PartialEq)]
pub struct RailLine {
    track: TrackId,
    ahead: Heard,
    behind: Heard,
    /// How much louder it is for what surrounds it.
    factor: f64,
    /// The tracks of the line near the rail, by which the voice playing it is found again.
    covered: Vec<TrackId>,
}

impl RailLine {
    /// The track nearest the listener.
    pub fn track(&self) -> TrackId {
        self.track
    }

    /// Whether any train makes it sing.
    pub fn sings(&self) -> bool {
        self.ahead.iter().chain(&self.behind).any(|part| *part > 0.0)
    }
}

/// The sound of one of the lines.
#[derive(Default)]
struct Voice {
    /// A source for every part of the sound.
    sources: Option<[SourceId; PARTS]>,
    track: Option<TrackId>,
    target: Heard,
    /// What is played, easing towards the target.
    played: Heard,
    ahead: Heard,
    behind: Heard,
}

/// The singing of the rails nearest the listener.
#[derive(Default)]
pub struct RailSinging {
    tuning: Tuning,
    voices: [Voice; LINES],
    since_scan: f64,
    position: Option<DVec3>,
    /// Of the listener, m/s.
    velocity: DVec3,
    maker: Option<JoinHandle<[Vec<i16>; PARTS]>>,
    failed: bool,
}

/// One way along the rails from a point, by the switches as they are set, up to the first train that sounds.
struct Walk<'a> {
    rails: &'a dyn Rails,
    tuning: &'a Tuning,
    covered: Vec<TrackId>,
    vehicles: Vec<RailVehicle>,
    train: Vec<TrainVehicle>,
}

impl Walk<'_> {
    fn go(&mut self, from: &RailPoint, mut forward: bool) -> Option<(Heard, VehicleId)> {
        let mut way = Way::default();
        let mut track = from.track;
        let mut position = from.position;
        for _ in 0..MAX_STEPS {
            if way.distance > self.tuning.search_distance {
                break;
            }
            if way.distance < LINE_SPAN {
                self.covered.push(track);
            }
            if let Some((ahead, vehicle, speed)) = self.nearest_train(track, position, forward) {
                self.advance(&mut way, track, ahead);
                return Some(self.hear(&way, track, vehicle, speed));
            }
            let length = self.rails.length(track);
            self.advance(
                &mut way,
                track,
                if forward { length - position } else { position },
            );
            let next = self.rails.next(track, forward)?;
            track = next.track;
            forward = next.forward;
            position = if forward { 0.0 } else { self.rails.length(track) };
            way.switches += u32::from(next.switch);
        }
        None
    }

    fn advance(&self, way: &mut Way, track: TrackId, length: f64) {
        let length = length.max(0.0);
        way.distance += length;
        way.joints += length * self.joints_per_metre(track);
    }

    fn joints_per_metre(&self, track: TrackId) -> f64 {
        match self.rails.joints(track) {
            Some(joint) if joint.spacing > 0.0 => 1.0 / joint.spacing,
            _ => 0.0,
        }
    }

    /// The nearest vehicle ahead on the track which runs fast enough to sound: metres to it, itself and its speed.
    fn nearest_train(&mut self, track: TrackId, from: f64, forward: bool) -> Option<(f64, VehicleId, f64)> {
        self.vehicles.clear();
        self.rails.vehicles(track, &mut self.vehicles);
        self.vehicles
            .iter()
            .filter(|v| v.speed.abs() > self.tuning.speed_silent)
            .map(|v| {
                let ahead = v.position - from;
                (if forward { ahead } else { -ahead }, v.vehicle, v.speed)
            })
            .filter(|(ahead, ..)| *ahead >= 0.0)
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// What the rail by the listener gives for the train, and the first vehicle of it.
    fn hear(&mut self, way: &Way, track: TrackId, vehicle: VehicleId, speed: f64) -> (Heard, VehicleId) {
        self.train.clear();
        self.rails.train(vehicle, &mut self.train);
        let loss = self.tuning.decay_welded + self.tuning.loss_joint * self.joints_per_metre(track);
        let axles_of = |v: &TrainVehicle| f64::from(if v.axles > 0 { v.axles } else { 4 });
        let mass: f64 = self.train.iter().map(|v| v.mass).sum();
        let axles: f64 = self.train.iter().map(axles_of).sum();
        let near = self.train.iter().find(|v| v.vehicle == vehicle);
        let origin = near.map_or(DVec3::ZERO, |v| v.position);
        let groups = self
            .train
            .iter()
            .map(|v| (v.position.distance(origin), axles_of(v)));
        let train = Train {
            speed,
            axle_load: if axles > 0.0 { mass * 0.001 / axles } else { 0.0 },
            axles: effective_axles(groups, loss),
        };
        let head = self.train.first().map_or(vehicle, |v| v.vehicle);
        (hear(way, &train, self.tuning), head)
    }
}

/// The lines of rails by the listener, the nearest first, and what their trains give. For [`RailSinging::follow`], where the rails
/// and the sound live on different threads; [`RailSinging::update`] does both.
pub fn listen(rails: &dyn Rails, listener: DVec3, tuning: &Tuning) -> Vec<RailLine> {
    let mut near = Vec::new();
    rails.near(listener, REACH, &mut near);
    near.retain(|r| r.point.distance(listener) <= REACH);
    near.sort_by(|a, b| {
        let [a, b] = [a, b].map(|r| r.point.distance_squared(listener));
        a.total_cmp(&b)
    });
    let mut lines: Vec<RailLine> = Vec::new();
    for rail in near {
        if lines.len() == LINES {
            break;
        }
        if lines.iter().any(|l| l.covered.contains(&rail.track)) {
            // another stretch of a line already heard
            continue;
        }
        let mut walk = Walk {
            rails,
            tuning,
            covered: Vec::new(),
            vehicles: Vec::new(),
            train: Vec::new(),
        };
        let mut ahead = walk.go(&rail, true);
        let mut behind = walk.go(&rail, false);
        if let (Some((_, first)), Some((_, second))) = (&ahead, &behind)
            && first == second
        {
            // both ways find the same train: the listener is beside it, where its noise drowns the singing
            (ahead, behind) = (None, None);
        }
        let sound = |found: Option<(Heard, VehicleId)>| found.map_or(Heard::default(), |f| f.0);
        lines.push(RailLine {
            track: rail.track,
            factor: rails.surroundings(rail.track).factor(),
            ahead: sound(ahead),
            behind: sound(behind),
            covered: walk.covered,
        });
    }
    lines
}

/// Eases the volumes played towards the target, and silences those fading out below hearing.
fn ease(played: &mut Heard, target: &Heard, share: f64, audible: f64) {
    for (played, target) in played.iter_mut().zip(target) {
        *played += (target - *played) * share;
        if *played < audible && *target <= 0.0 {
            *played = 0.0;
        }
    }
}

impl RailSinging {
    /// The effect with the given constants. Its sound begins to be made on a thread of its own; until that's done, for
    /// about a second, the effect is silent.
    pub fn new(tuning: Tuning) -> Self {
        let maker = std::thread::Builder::new()
            .name("rail singing".into())
            .spawn(|| make_sound(SOUND_RATE, SOUND_SEED));
        Self {
            tuning,
            since_scan: SCAN_EVERY,
            failed: maker.is_err(),
            maker: maker.ok(),
            ..Self::default()
        }
    }

    /// Whether the sound is ready to be played.
    pub fn is_ready(&self) -> bool {
        self.voices[0].sources.is_some()
    }

    /// How loud the rails sing now, 0 when they are silent.
    pub fn loudness(&self) -> f64 {
        let parts = self.voices.iter().flat_map(|voice| voice.played);
        parts.fold(0.0, f64::max)
    }

    /// Follows the trains and the listener; to be called every frame before [`Audio::update`].
    pub fn update(&mut self, audio: &mut Audio, rails: &dyn Rails, dt: f64) {
        self.since_scan += dt.max(0.0);
        let looks = self.since_scan >= SCAN_EVERY && self.is_ready();
        let lines = looks.then(|| {
            self.since_scan = 0.0;
            listen(rails, audio.listener().position, &self.tuning)
        });
        self.follow(
            audio,
            lines,
            &|track, listener| rails.nearest_on(track, listener),
            dt,
        );
    }

    /// The same with the rails looked at by somebody else: `lines` are what [`listen`] found since the last call, if it looked
    /// again, and `nearest` is the point of a track nearest to a place. To be called every frame before [`Audio::update`].
    pub fn follow(
        &mut self,
        audio: &mut Audio,
        lines: Option<Vec<RailLine>>,
        nearest: &dyn Fn(TrackId, DVec3) -> Option<RailPoint>,
        dt: f64,
    ) {
        if !audio.has_rail_singing() {
            // once is enough
            if self.voices.iter().any(|voice| voice.track.is_some()) {
                self.stop(audio);
            }
            return;
        }
        self.prepare(audio);
        if let Some(lines) = lines {
            self.assign(lines);
        }
        if !self.is_ready() || dt <= 0.0 {
            return;
        }
        self.move_listener(audio.listener().position, dt);
        for index in 0..LINES {
            self.play(index, audio, nearest, dt);
        }
    }

    /// Silences the singing and lets go of the tracks, for the scenery may change before the next update. After
    /// [`Audio::clear`] the sources are made anew.
    pub fn stop(&mut self, audio: &mut Audio) {
        for voice in &mut self.voices {
            for source in voice.sources.iter().flatten() {
                audio.stop(*source, false);
            }
            *voice = Voice {
                sources: voice.sources,
                ..Voice::default()
            };
        }
        self.since_scan = SCAN_EVERY;
        self.position = None;
    }

    /// Hands the sound, once it's made, to the audio.
    fn prepare(&mut self, audio: &mut Audio) {
        let gone = |voice: &Voice| voice.sources.is_none_or(|sources| audio.is_empty(sources[0]));
        if self.failed || !self.voices.iter().any(gone) {
            return;
        }
        if self.maker.as_ref().is_some_and(|m| !m.is_finished()) {
            return;
        }
        // the bank keeps the samples, so that they're only made once
        let samples: Vec<_> = match self.maker.take().map(JoinHandle::join) {
            Some(Err(_)) => {
                self.failed = true;
                return;
            }
            Some(Ok(loops)) => loops.into_iter().map(Some).collect(),
            None => vec![None; PARTS],
        };
        let mut buffers = Vec::with_capacity(PARTS);
        for (name, samples) in NAMES.into_iter().zip(samples) {
            let samples = samples.unwrap_or_default();
            buffers.push(audio.bank().generated(name, samples, SOUND_RATE));
        }
        for voice in &mut self.voices {
            voice.sources = Some(std::array::from_fn(|part| {
                let setup = SourceSetup {
                    placement: Placement::External,
                    range: RANGE,
                    ..SourceSetup::default()
                };
                audio.add_sample(buffers[part], setup)
            }));
        }
    }

    fn move_listener(&mut self, position: DVec3, dt: f64) {
        if let Some(before) = self.position {
            let velocity = (position - before) / dt;
            // a jump of the camera leaves the speed as it was
            if velocity.length() <= f64::from(VELOCITY_LIMIT) {
                self.velocity = velocity;
            }
        }
        self.position = Some(position);
    }

    fn assign(&mut self, mut lines: Vec<RailLine>) {
        let mut taken = [false; LINES];
        let tracks = self.voices.each_ref().map(|voice| voice.track);
        let voices = &mut self.voices;
        let mut assign = |index: usize, line: &RailLine| {
            let voice = &mut voices[index];
            voice.track = Some(line.track);
            voice.target = combine(&line.ahead, &line.behind).map(|v| v * line.factor);
            voice.ahead = line.ahead;
            voice.behind = line.behind;
        };
        // a voice already playing one of the lines keeps it, so that the sound doesn't jump from rail to rail
        lines.retain(|line| {
            let covers = |track: &Option<TrackId>| track.is_some_and(|t| line.covered.contains(&t));
            match tracks.iter().position(covers) {
                Some(index) if !taken[index] => {
                    taken[index] = true;
                    assign(index, line);
                    false
                }
                _ => true,
            }
        });
        for line in &lines {
            if let Some(vacant) = taken.iter().position(|t| !t) {
                taken[vacant] = true;
                assign(vacant, line);
            }
        }
        for (voice, taken) in self.voices.iter_mut().zip(taken) {
            if !taken {
                // left without a line it fades out where it is
                voice.track = None;
                voice.target = Heard::default();
            }
        }
    }

    fn play(
        &mut self,
        index: usize,
        audio: &mut Audio,
        nearest: &dyn Fn(TrackId, DVec3) -> Option<RailPoint>,
        dt: f64,
    ) {
        let voice = &mut self.voices[index];
        let Some(sources) = voice.sources else {
            return;
        };
        let share = (dt * EASING).clamp(0.0, 1.0);
        ease(&mut voice.played, &voice.target, share, self.tuning.audible);
        let listener = *audio.listener();
        let rail = voice.track.and_then(|track| nearest(track, listener.position));
        let mut pitch = 1.0;
        if let Some(rail) = rail {
            // the sound comes from the rail where it's nearest the listener, moving with them
            for source in sources {
                audio.set_offset(source, rail.point);
            }
            let speed = self.velocity.dot(rail.direction.normalize_or_zero());
            let doppler = f64::from(audio.doppler());
            pitch = listener_pitch(speed, &voice.ahead, &voice.behind, doppler, &self.tuning);
        }
        let mut cab = 1.0;
        if listener.vehicle.is_some() && listener.place.enclosed() {
            let place = audio.position(sources[0]).unwrap_or(listener.position);
            cab = cab_share(
                f64::from(audio.soundproofing(sources[0])),
                place.distance(listener.position),
                f64::from(RANGE * REFERENCE_SHARE),
                &self.tuning,
            );
        }
        for (source, played) in sources.into_iter().zip(voice.played) {
            let gain = played * cab;
            audio.set_pitch(source, pitch as f32);
            if gain < self.tuning.audible {
                audio.stop(source, false);
            } else {
                audio.set_gain(source, gain as f32);
                audio.play(source, Play::LOOPING);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bank::tests::MemoryFiles;
    use crate::placement::ListenerPlace;
    use crate::scene::Listener;
    use crate::system::AudioOptions;

    /// Two parallel tracks of pieces of 100 m along z, 10 m apart, the first from -5 to 5 km; and trains on them.
    #[derive(Default)]
    struct World {
        trains: Vec<Vehicle>,
        joints: f64,
        tunnel: bool,
    }

    struct Vehicle {
        line: u32,
        at: f64,
        speed: f64,
        train: u32,
    }

    const PIECES: u32 = 100;

    impl World {
        fn start(track: TrackId) -> DVec3 {
            let (line, piece) = (track.0 / PIECES, track.0 % PIECES);
            DVec3::new(f64::from(line) * 10.0, 0.0, f64::from(piece) * 100.0 - 5000.0)
        }

        fn with(line: u32, at: f64, speed: f64) -> Self {
            Self {
                trains: vec![Vehicle {
                    line,
                    at,
                    speed,
                    train: 0,
                }],
                ..Self::default()
            }
        }
    }

    impl Rails for World {
        fn near(&self, listener: DVec3, reach: f64, found: &mut Vec<RailPoint>) {
            let rails = (0..PIECES * 2).filter_map(|t| self.nearest_on(TrackId(t), listener));
            found.extend(rails.filter(|r| r.point.distance(listener) <= reach));
        }
        fn nearest_on(&self, track: TrackId, listener: DVec3) -> Option<RailPoint> {
            let start = Self::start(track);
            let position = (listener.z - start.z).clamp(0.0, 100.0);
            Some(RailPoint {
                track,
                position,
                point: start + DVec3::Z * position,
                direction: DVec3::Z,
            })
        }
        fn length(&self, _: TrackId) -> f64 {
            100.0
        }
        fn joints(&self, _: TrackId) -> Option<Joint> {
            Some(Joint { spacing: self.joints })
        }
        fn surroundings(&self, _: TrackId) -> Surroundings {
            if self.tunnel {
                Surroundings::Tunnel
            } else {
                Surroundings::Open
            }
        }
        fn next(&self, track: TrackId, forward: bool) -> Option<NextTrack> {
            let piece = track.0 % PIECES;
            let next = if forward { piece + 1 } else { piece.checked_sub(1)? };
            (next < PIECES).then_some(NextTrack {
                track: TrackId(track.0 - piece + next),
                forward,
                switch: false,
            })
        }
        fn vehicles(&self, track: TrackId, found: &mut Vec<RailVehicle>) {
            let start = Self::start(track).z;
            for (index, vehicle) in self.trains.iter().enumerate() {
                let position = vehicle.at - start;
                if vehicle.line == track.0 / PIECES && (0.0..100.0).contains(&position) {
                    found.push(RailVehicle {
                        vehicle: VehicleId(index as u32),
                        position,
                        speed: vehicle.speed,
                    });
                }
            }
        }
        fn train(&self, vehicle: VehicleId, found: &mut Vec<TrainVehicle>) {
            let train = self.trains[vehicle.index()].train;
            for (index, vehicle) in self.trains.iter().enumerate() {
                if vehicle.train == train {
                    found.push(TrainVehicle {
                        vehicle: VehicleId(index as u32),
                        position: DVec3::Z * vehicle.at,
                        mass: 80_000.0,
                        axles: 0,
                    });
                }
            }
        }
    }

    fn lines(world: &World) -> Vec<RailLine> {
        listen(world, DVec3::new(2.0, 1.5, 30.0), &Tuning::default())
    }

    #[test]
    fn a_train_far_along_the_rails_is_heard_from_its_side() {
        let found = lines(&World::with(0, 530.0, 100.0));
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].track, TrackId(50), "the nearest line first");
        assert!(found[0].ahead[0] > 0.05 && found[0].behind == Heard::default());
        assert_eq!(found[1].ahead, Heard::default());
        let way = Way {
            distance: 500.0,
            ..Way::default()
        };
        let train = Train {
            speed: 100.0,
            axle_load: 20.0,
            axles: 4.0,
        };
        assert_eq!(found[0].ahead, hear(&way, &train, &Tuning::default()));
        let behind = lines(&World::with(0, -470.0, -100.0));
        assert!((behind[0].behind[0] - found[0].ahead[0]).abs() < 1e-12);
        // joints take their part
        let mut jointed = World::with(0, 530.0, 100.0);
        jointed.joints = 25.0;
        assert!(lines(&jointed)[0].ahead[0] < found[0].ahead[0] * 0.5);
        assert_eq!(lines(&World::with(0, 530.0, 40.0))[0].ahead, Heard::default());
    }

    #[test]
    fn beside_a_train_nothing_is_heard() {
        let mut world = World::with(0, 200.0, 100.0);
        world.trains.push(Vehicle {
            line: 0,
            at: -150.0,
            speed: 100.0,
            train: 0,
        });
        let found = lines(&world);
        assert_eq!((found[0].ahead, found[0].behind), Default::default());
        world.trains[1].train = 1;
        assert!(lines(&world)[0].ahead[0] > 0.0 && lines(&world)[0].behind[0] > 0.0);
    }

    #[test]
    fn what_is_heard_on_another_thread_plays_the_same() {
        let options = AudioOptions {
            threads: false,
            ..AudioOptions::default()
        };
        let mut audio = Audio::new(MemoryFiles::default(), options);
        let mut singing = RailSinging::new(Tuning::default());
        let mut world = World::with(0, 530.0, 100.0);
        world.tunnel = true;
        audio.set_listener(Listener {
            position: DVec3::new(2.0, 1.5, 30.0),
            ..Listener::default()
        });
        let found = lines(&world);
        assert!(found[0].sings() && !found[1].sings());
        let nearest = |track, listener| world.nearest_on(track, listener);
        let begun = std::time::Instant::now();
        while !singing.is_ready() {
            singing.follow(&mut audio, None, &nearest, 0.02);
            assert!(begun.elapsed().as_secs() < 50);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        singing.follow(&mut audio, Some(found.clone()), &nearest, 0.02);
        assert!((singing.voices[0].target[0] / found[0].ahead[0] - 1.3).abs() < 1e-9);
        // no news leaves the targets as they are, an empty look ends them
        singing.follow(&mut audio, None, &nearest, 0.02);
        assert!(singing.voices[0].target[0] > 0.0 && singing.loudness() > 0.0);
        singing.follow(&mut audio, Some(Vec::new()), &nearest, 0.02);
        assert_eq!(singing.voices[0].target, Heard::default());
    }

    #[test]
    fn the_effect_plays_eases_and_ends() {
        let options = AudioOptions {
            threads: false,
            ..AudioOptions::default()
        };
        let mut audio = Audio::new(MemoryFiles::default(), options);
        let mut singing = RailSinging::new(Tuning::default());
        let world = World::with(1, 700.0, 120.0);
        let mut listener = Listener {
            position: DVec3::new(9.0, 1.5, 0.0),
            ..Listener::default()
        };
        audio.set_listener(listener);
        let begun = std::time::Instant::now();
        while !singing.is_ready() {
            singing.update(&mut audio, &world, 0.02);
            assert!(begun.elapsed().as_secs() < 50);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut out = vec![0.0; 1920];
        let mut run = |singing: &mut RailSinging, audio: &mut Audio, world: &World, frames: usize| {
            let mut peak = 0.0_f32;
            for _ in 0..frames {
                singing.update(audio, world, 0.02);
                audio.update(0.02);
                audio.render(&mut out);
                peak = out.iter().fold(0.0, |m, s| m.max(s.abs()));
            }
            peak
        };
        assert!(run(&mut singing, &mut audio, &world, 100) > 0.005);
        let voice = singing.voices.iter().position(|v| v.played[0] > 0.0).unwrap();
        let open = singing.voices[voice].played[0];
        let source = singing.voices[voice].sources.unwrap()[0];
        assert!(audio.position(source).unwrap().distance(DVec3::X * 10.0) < 1e-6);
        // in a tunnel it's louder, and in a closed cab ten times quieter than outside
        let tunnel = World {
            tunnel: true,
            ..World::with(1, 700.0, 120.0)
        };
        run(&mut singing, &mut audio, &tunnel, 200);
        assert!((singing.voices[voice].played[0] / open - 1.3).abs() < 0.01);
        let outside = audio.gain(source);
        listener.vehicle = Some(VehicleId(99));
        listener.place = ListenerPlace::FrontCab;
        audio.set_listener(listener);
        run(&mut singing, &mut audio, &tunnel, 1);
        assert!(audio.gain(source) < outside * 0.8);
        // the train stops: the rail falls silent
        let still = World::with(1, 700.0, 0.0);
        run(&mut singing, &mut audio, &still, 300);
        assert!(!audio.is_playing(source));
        // another scenery
        run(&mut singing, &mut audio, &world, 100);
        singing.stop(&mut audio);
        audio.clear();
        listener = Listener {
            position: DVec3::new(9.0, 1.5, 0.0),
            ..Listener::default()
        };
        audio.set_listener(listener);
        assert!(run(&mut singing, &mut audio, &world, 100) > 0.005);
        // the player doesn't want it, and changes their mind
        audio.set_options(&AudioOptions {
            rail_singing: false,
            ..AudioOptions::default()
        });
        assert!(run(&mut singing, &mut audio, &world, 100) < 1e-5);
        assert_eq!(singing.loudness(), 0.0);
        audio.set_options(&AudioOptions::default());
        assert!(run(&mut singing, &mut audio, &world, 100) > 0.005);
    }
}
