// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/clip.cpp, model/clip.h
//! Animation clips: how submodels move in time.

use rsz_core::glam::{Quat, Vec3};

use super::pose::{Local, Mask, Pose, Trs};
use crate::model::SubmodelId;

/// The keys of a shift or a scale. Between two keys a value goes in a step, straight or along a curve.
#[derive(Clone, Debug, PartialEq)]
pub enum VectorKeys {
    /// It keeps the value of a key until the next one.
    Step(Vec<Vec3>),
    /// It goes straight from one to the next.
    Linear(Vec<Vec3>),
    /// It goes along a spline of Hermite, as in glTF: for each key the slope before it, the value and the slope after it, the
    /// slopes in units a second.
    Cubic(Vec<[Vec3; 3]>),
}

impl VectorKeys {
    fn len(&self) -> usize {
        match self {
            VectorKeys::Step(keys) | VectorKeys::Linear(keys) => keys.len(),
            VectorKeys::Cubic(keys) => keys.len(),
        }
    }
}

/// A shift or a scale in time.
#[derive(Clone, Debug, PartialEq)]
pub struct VectorTrack {
    times: Vec<f32>,
    keys: VectorKeys,
}

/// Turns in time.
#[derive(Clone, Debug, PartialEq)]
pub struct TurnTrack {
    times: Vec<f32>,
    keys: Vec<Quat>,
    steps: bool,
}

/// The key at or before a time, and how much of the way to the next one is behind, if there is any way to go.
struct Span {
    key: usize,
    share: f32,
    seconds: f32,
}

fn span(times: &[f32], time: f32) -> Span {
    let next = times.partition_point(|key| *key <= time);
    let held = |key| Span {
        key,
        share: 0.0,
        seconds: 0.0,
    };
    if next == 0 || next == times.len() {
        return held(next.saturating_sub(1));
    }
    let key = next - 1;
    let seconds = times[next] - times[key];
    Span {
        key,
        share: (time - times[key]) / seconds,
        seconds,
    }
}

fn valid(times: &[f32], keys: usize) -> bool {
    let sound = times.iter().all(|time| time.is_finite() && *time >= 0.0);
    keys > 0 && times.len() == keys && sound && times.is_sorted()
}

impl VectorTrack {
    /// A key for each of the times, which are in seconds from 0 up. `None` if there are none, or not as many of the one as of
    /// the other, or the times aren't in order.
    pub fn new(times: Vec<f32>, keys: VectorKeys) -> Option<Self> {
        valid(&times, keys.len()).then_some(Self { times, keys })
    }

    /// The value at a time. Before the first key and after the last one it is that of the key.
    pub fn at(&self, time: f32) -> Vec3 {
        let Span { key, share, seconds } = span(&self.times, time);
        match &self.keys {
            VectorKeys::Step(keys) => keys[key],
            VectorKeys::Linear(keys) if share > 0.0 => keys[key].lerp(keys[key + 1], share),
            VectorKeys::Linear(keys) => keys[key],
            VectorKeys::Cubic(keys) if share > 0.0 => {
                let ([_, from, leaving], [arriving, to, _]) = (keys[key], keys[key + 1]);
                let (t, t2, t3) = (share, share * share, share * share * share);
                from * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + leaving * (seconds * (t3 - 2.0 * t2 + t))
                    + to * (3.0 * t2 - 2.0 * t3)
                    + arriving * (seconds * (t3 - t2))
            }
            VectorKeys::Cubic(keys) => keys[key][1],
        }
    }
}

impl TurnTrack {
    /// A turn for each of the times. Between two of them it goes evenly the shorter way round, or with `steps` not at all.
    /// `None` as for [`VectorTrack::new`], or if a turn is no turn.
    pub fn new(times: Vec<f32>, mut keys: Vec<Quat>, steps: bool) -> Option<Self> {
        for key in &mut keys {
            *key = key.normalize();
        }
        let valid = valid(&times, keys.len()) && keys.iter().all(|key| key.is_finite());
        valid.then_some(Self { times, keys, steps })
    }

    /// The turn at a time.
    pub fn at(&self, time: f32) -> Quat {
        let Span { key, share, .. } = span(&self.times, time);
        if self.steps || share <= 0.0 {
            return self.keys[key];
        }
        self.keys[key].slerp(self.keys[key + 1], share).normalize()
    }
}

/// How a clip moves one submodel. The parts without a track stay as they are at rest.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipPart {
    /// Which one.
    pub submodel: SubmodelId,
    /// The parts of its transform without a track.
    pub rest: Trs,
    /// Where it is.
    pub translation: Option<VectorTrack>,
    /// How it is turned.
    pub rotation: Option<TurnTrack>,
    /// How large it is.
    pub scale: Option<VectorTrack>,
}

impl ClipPart {
    /// A part which moves nothing yet.
    pub fn new(submodel: SubmodelId, rest: Trs) -> Self {
        Self {
            submodel,
            rest,
            translation: None,
            rotation: None,
            scale: None,
        }
    }

    /// The transform against the parent at a time of the clip.
    pub fn at(&self, time: f32) -> Trs {
        let vector = |track: &Option<VectorTrack>, rest| track.as_ref().map_or(rest, |track| track.at(time));
        let rotation = self.rotation.as_ref();
        Trs {
            translation: vector(&self.translation, self.rest.translation),
            rotation: rotation.map_or(self.rest.rotation, |track| track.at(time)),
            scale: vector(&self.scale, self.rest.scale),
        }
    }
}

/// A moment of a clip with a name: a foot comes down, a hand takes hold of the lever.
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    /// Its name.
    pub name: String,
    /// When, in seconds from the start of the clip.
    pub time: f32,
}

/// What happens as a clip plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClipEvent<'c> {
    /// It came to a [`Marker`].
    Marker(&'c Marker),
    /// It starts over.
    Looped,
    /// It came to its end, and stays there.
    Ended,
}

/// A movement of some submodels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// What the game or an event calls it.
    pub name: String,
    /// How long it is, s.
    pub duration: f32,
    /// It starts over at its end. Otherwise it stays there.
    pub looped: bool,
    /// It plays from the start on its own.
    pub autoplay: bool,
    /// What it moves, each submodel once.
    pub parts: Vec<ClipPart>,
    /// The moments which mean something, in any order.
    pub markers: Vec<Marker>,
}

impl Clip {
    /// After how many rounds of a looped clip the older ones no longer make events: the game stood still for a while, and
    /// nobody wants to hear all the steps at once.
    const ROUNDS: f64 = 4.0;

    /// The time of the clip after so many seconds of playing.
    pub fn time(&self, elapsed: f64) -> f32 {
        if self.duration <= 0.0 || elapsed.is_nan() || elapsed <= 0.0 {
            return 0.0;
        }
        let duration = f64::from(self.duration);
        if self.looped {
            (elapsed % duration) as f32
        } else {
            elapsed.min(duration) as f32
        }
    }

    /// Puts the submodels where the clip has them at a time, or a share of the way there.
    pub fn apply(&self, time: f32, share: f32, mask: Option<&Mask>, pose: &mut Pose, rest: &[Trs]) {
        for part in &self.parts {
            let share = share * mask.map_or(1.0, |mask| mask.share(part.submodel));
            if share > 0.0 {
                let rest = rest.get(part.submodel.index()).unwrap_or(&part.rest);
                pose.blend_one(part.submodel, Local::Parts(part.at(time)), share, rest);
            }
        }
    }

    /// What happens from one moment of playing to a later one, in seconds since the clip began. The first moment is counted and
    /// the last isn't, so that calls one after another tell everything once.
    pub fn events(&self, from: f64, to: f64) -> Vec<ClipEvent<'_>> {
        let mut events = Vec::new();
        let duration = f64::from(self.duration);
        // written so that nothing comes of numbers which aren't any
        if !(from < to && to > 0.0 && to.is_finite() && duration >= 0.0) || (self.looped && duration == 0.0) {
            return events;
        }
        let mut found: Vec<(f64, ClipEvent<'_>)> = Vec::new();
        let within = |time: f64| time >= from && time < to;
        if self.looped {
            let last = (to / duration).floor();
            let mut round = (from.max(0.0) / duration).floor().max(last - Self::ROUNDS);
            while round <= last {
                let start = round * duration;
                if round > 0.0 && within(start) {
                    found.push((start, ClipEvent::Looped));
                }
                for marker in &self.markers {
                    let time = start + f64::from(marker.time);
                    if within(time) && marker.time < self.duration {
                        found.push((time, ClipEvent::Marker(marker)));
                    }
                }
                round += 1.0;
            }
        } else {
            for marker in &self.markers {
                let time = f64::from(marker.time.min(self.duration));
                if within(time) {
                    found.push((time, ClipEvent::Marker(marker)));
                }
            }
            if within(duration) {
                found.push((duration, ClipEvent::Ended));
            }
        }
        found.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        events.extend(found.into_iter().map(|(_, event)| event));
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn about_x(degrees: f32) -> Quat {
        Quat::from_rotation_x(degrees.to_radians())
    }

    fn along_x(values: [f32; 3]) -> [Vec3; 3] {
        values.map(|x| Vec3::new(x, 0.0, 0.0))
    }

    #[test]
    fn vectors_by_step_linear_and_cubic_keys() {
        let keys = vec![Vec3::ZERO, Vec3::new(2.0, 4.0, 0.0)];
        let linear = VectorTrack::new(vec![1.0, 3.0], VectorKeys::Linear(keys.clone())).unwrap();
        assert_eq!(linear.at(2.0), Vec3::new(1.0, 2.0, 0.0));
        // held at the first and the last key outside of them
        assert_eq!((linear.at(0.0).x, linear.at(9.0).y), (0.0, 4.0));
        let step = VectorTrack::new(vec![1.0, 3.0], VectorKeys::Step(keys)).unwrap();
        assert_eq!((step.at(2.9).x, step.at(3.0).x), (0.0, 2.0));
        // cubic with flat slopes eases in and out
        let flat = VectorKeys::Cubic(vec![along_x([0.0; 3]), along_x([0.0, 1.0, 0.0])]);
        let cubic = VectorTrack::new(vec![0.0, 1.0], flat).unwrap();
        let values = [0.5, 0.25, 1.0].map(|time| cubic.at(time).x);
        assert!(close(values[0], 0.5) && close(values[1], 0.15625) && values[2] == 1.0);
        // a slope of 1 a second over a second from 0 to 1 is the straight line, and over two seconds one of 0.5
        for (seconds, slope) in [(1.0, 1.0), (2.0, 0.5)] {
            let straight =
                VectorKeys::Cubic(vec![along_x([slope, 0.0, slope]), along_x([slope, 1.0, slope])]);
            let track = VectorTrack::new(vec![0.0, seconds], straight).unwrap();
            assert!(close(track.at(0.3 * seconds).x, 0.3));
        }
    }

    #[test]
    fn two_keys_at_the_same_time_make_a_jump() {
        let keys = [0.0, 1.0, 5.0, 6.0].map(|x| Vec3::new(x, 0.0, 0.0)).to_vec();
        let track = VectorTrack::new(vec![0.0, 1.0, 1.0, 2.0], VectorKeys::Linear(keys)).unwrap();
        assert!(track.at(0.999).x < 1.0);
        assert_eq!(track.at(1.0).x, 5.0);
    }

    #[test]
    fn tracks_which_make_no_sense_are_refused() {
        let keys = |count| VectorKeys::Linear(vec![Vec3::ZERO; count]);
        assert!(VectorTrack::new(vec![], keys(0)).is_none());
        assert!(VectorTrack::new(vec![0.0, 1.0], keys(1)).is_none());
        assert!(VectorTrack::new(vec![1.0, 0.0], keys(2)).is_none());
        assert!(VectorTrack::new(vec![0.0, f32::NAN], keys(2)).is_none());
        assert!(TurnTrack::new(vec![0.0], vec![Quat::from_xyzw(0.0, 0.0, 0.0, 0.0)], false).is_none());
    }

    #[test]
    fn turns_go_evenly_and_the_time_is_looped_or_held() {
        let track = TurnTrack::new(vec![0.0, 1.0], vec![about_x(0.0), about_x(90.0)], false).unwrap();
        assert!(track.at(0.5).abs_diff_eq(about_x(45.0), 1e-5));
        assert!(track.at(2.0).abs_diff_eq(about_x(90.0), 1e-5));
        let steps = TurnTrack::new(vec![0.0, 1.0], vec![about_x(0.0), about_x(90.0)], true).unwrap();
        assert_eq!(steps.at(0.9), about_x(0.0));
        let mut clip = Clip {
            duration: 2.0,
            looped: true,
            ..Clip::default()
        };
        assert_eq!(clip.time(5.5), 1.5);
        clip.looped = false;
        assert_eq!(
            (clip.time(5.5), clip.time(-1.0), clip.time(f64::NAN)),
            (2.0, 0.0, 0.0)
        );
    }

    #[test]
    fn parts_without_a_track_stay_at_rest() {
        let mut part = ClipPart::new(
            SubmodelId(0),
            Trs {
                translation: Vec3::splat(9.0),
                rotation: about_x(90.0),
                scale: Vec3::ONE,
            },
        );
        let keys = VectorKeys::Linear(vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 4.0)]);
        part.translation = VectorTrack::new(vec![0.0, 1.0], keys);
        let local = part.at(0.5).matrix();
        assert_eq!(local.w_axis.truncate(), Vec3::new(0.0, 0.0, 2.0));
        assert!(close(local.transform_vector3(Vec3::Y).z, 1.0));
    }

    fn told(clip: &Clip, from: f64, to: f64) -> Vec<&str> {
        let name = |event| match event {
            ClipEvent::Marker(marker) => marker.name.as_str(),
            ClipEvent::Looped => "looped",
            ClipEvent::Ended => "ended",
        };
        clip.events(from, to).into_iter().map(name).collect()
    }

    fn walk(looped: bool) -> Clip {
        let marker = |name: &str, time| Marker {
            name: name.into(),
            time,
        };
        Clip {
            duration: 1.0,
            looped,
            markers: vec![marker("right", 0.5), marker("left", 0.0)],
            ..Clip::default()
        }
    }

    #[test]
    fn events_are_told_once_and_in_order() {
        let clip = walk(true);
        assert_eq!(told(&clip, 0.0, 0.5), ["left"]);
        assert_eq!(told(&clip, 0.5, 0.6), ["right"]);
        assert_eq!(
            told(&clip, 0.6, 2.1),
            ["looped", "left", "right", "looped", "left"]
        );
        // whatever the steps are cut into, the events are the same
        let whole = told(&clip, 0.0, 3.7);
        let mut cut = Vec::new();
        for step in 0..37 {
            cut.extend(told(&clip, f64::from(step) / 10.0, f64::from(step + 1) / 10.0));
        }
        assert_eq!(cut, whole);
        let clip = walk(false);
        assert_eq!(told(&clip, -1.0, 0.6), ["left", "right"]);
        assert_eq!(told(&clip, 0.6, 9.0), ["ended"]);
        assert_eq!(told(&clip, 1.5, 9.0), [""; 0]);
    }

    #[test]
    fn long_pause_makes_no_flood_of_events() {
        assert!(told(&walk(true), 0.0, 1e9).len() < 20);
        assert!(told(&walk(true), 0.0, f64::INFINITY).is_empty());
        assert!(told(&walk(true), f64::NAN, 1.0).is_empty());
        let still = Clip {
            duration: 0.0,
            ..walk(true)
        };
        assert!(told(&still, 0.0, 5.0).is_empty());
    }
}
