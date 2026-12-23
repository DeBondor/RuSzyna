// SPDX-License-Identifier: MPL-2.0
//! Layouts of track made in code, by the measures of real ones. +z is ahead, +x to the left, metres.

use rsz_core::glam::DVec3;
use rsz_scenery::{Entry, Item, Name, Node, Path, Stretch, Track, TrackKind, TrackLook, Way};
use rsz_text::{Diagnostics, Location};
use rsz_track::{Network, NoNames, Settings};

/// A place and the direction there: the angle from +z to +x.
#[derive(Clone, Copy, Debug)]
pub struct Pen {
    pub at: DVec3,
    pub angle: f64,
}

impl Pen {
    pub fn new(x: f64, z: f64, angle: f64) -> Self {
        Self {
            at: DVec3::new(x, 0.2, z),
            angle,
        }
    }

    fn way(&self) -> DVec3 {
        DVec3::new(self.angle.sin(), 0.0, self.angle.cos())
    }

    /// Goes straight on.
    pub fn straight(&mut self, length: f64) -> Stretch {
        let start = self.at;
        self.at += self.way() * length;
        Stretch {
            start,
            end: self.at,
            ..Stretch::default()
        }
    }

    /// Goes along an arc, to the left for an angle above zero, as a curve of Bezier.
    pub fn arc(&mut self, radius: f64, turn: f64) -> Stretch {
        let (start, way) = (self.at, self.way());
        let handle = 4.0 / 3.0 * (0.25 * turn.abs()).tan() * radius;
        let left = DVec3::new(way.z, 0.0, -way.x) * turn.signum();
        self.at += way * radius * turn.abs().sin() + left * radius * (1.0 - turn.cos());
        self.angle += turn;
        Stretch {
            start,
            control1: way * handle,
            control2: -self.way() * handle,
            end: self.at,
            radius: radius as f32,
            ..Stretch::default()
        }
    }
}

/// The entries of a scenery.
#[derive(Default)]
pub struct Scene {
    pub entries: Vec<Entry>,
    /// The ballast of what is added next, and the quality of the track.
    pub ballast: &'static str,
    pub rail: &'static str,
}

/// The angle of a switch 1:9.
pub const NINTH: f64 = 0.110_657;

impl Scene {
    pub fn new(ballast: &'static str) -> Self {
        Self {
            entries: Vec::new(),
            ballast,
            rail: "rail_screw_used1",
        }
    }

    pub fn add(&mut self, name: &str, kind: TrackKind, paths: Vec<Vec<Stretch>>) -> &mut Track {
        let path = |stretches: Vec<Stretch>| {
            let whole = match &stretches[..] {
                [one] => *one,
                [first, .., last] => Stretch {
                    end: last.end,
                    control2: last.control2,
                    ..*first
                },
                [] => Stretch::default(),
            };
            Path {
                whole,
                pieces: if stretches.len() > 1 {
                    stretches
                } else {
                    Vec::new()
                },
            }
        };
        let some = |name: &str| (!name.is_empty()).then(|| Name::from(name));
        let track = Track {
            node: Node {
                name: Some(name.into()),
                ..Node::default()
            },
            way: Way::Rail,
            kind,
            width: 1.435,
            friction: 0.15,
            joint_distance: 25.0,
            quality: 20,
            look: Some(TrackLook {
                texture: some(self.rail),
                texture_length: 4.0,
                side_texture: some(if kind == TrackKind::Switch {
                    self.rail
                } else {
                    self.ballast
                }),
                height: 0.35,
                width: 1.0,
                slope: 0.7,
            }),
            paths: paths.into_iter().map(path).collect(),
            ..Track::default()
        };
        self.entries.push(Entry {
            at: Location::new("scene.scm", self.entries.len() as u32 + 1),
            from: Default::default(),
            template: None,
            group: None,
            item: Item::Track(Box::new(track)),
        });
        match self.entries.last_mut().map(|entry| &mut entry.item) {
            Some(Item::Track(track)) => track,
            _ => unreachable!(),
        }
    }

    pub fn plain(&mut self, name: &str, stretch: Stretch) -> &mut Track {
        self.add(name, TrackKind::Plain, vec![vec![stretch]])
    }

    /// A switch 1:9 with a branch of 190 m, 27.138 m long, from a pen. Gives the pens at the ends of its paths. `side`: 1 for a branch to
    /// the left.
    pub fn switch(&mut self, name: &str, from: Pen, side: f64) -> [Pen; 2] {
        let (mut main, mut branch) = (from, from);
        let paths = vec![
            vec![main.straight(27.138)],
            vec![branch.arc(190.0, side * NINTH), branch.straight(6.09)],
        ];
        self.add(name, TrackKind::Switch, paths);
        [main, branch]
    }

    pub fn network(&self) -> Network {
        Network::new(
            &self.entries,
            &NoNames,
            Settings::default(),
            &Diagnostics::default(),
        )
    }
}

/// A straight of two kinds of sleepers, with a buffer stop.
pub fn straight() -> Scene {
    let mut scene = Scene::new("tpb-stone");
    let mut pen = Pen::new(0.0, 0.0, 0.0);
    scene.plain("near", pen.straight(60.0)).buffer_stops[0] = Some("rigid".into());
    scene.ballast = "tpd-stone";
    scene.rail = "rail_screw_unused1";
    scene.plain("far", pen.straight(60.0));
    let mut pen = Pen::new(-4.75, 0.0, 0.0);
    scene.plain("dead", pen.straight(120.0)).buffer_stops[0] = Some("hydraulic".into());
    scene
}

/// A curve of 300 m with a cant of 150 mm and the ramps before and after it.
pub fn curve() -> Scene {
    let mut scene = Scene::new("tpb-stone");
    let mut pen = Pen::new(0.0, 0.0, 0.0);
    // to the left: the right rail is the higher one
    let cant = -5.72;
    let mut ramp = pen.straight(40.0);
    ramp.roll = [0.0, cant];
    scene.plain("ramp", ramp);
    for name in ["first", "second"] {
        let mut arc = pen.arc(300.0, 0.25);
        arc.roll = [cant; 2];
        scene.plain(name, arc);
    }
    scene
}

/// A switch with tracks on all of its ends.
pub fn switch() -> Scene {
    let mut scene = Scene::new("tpd-stone");
    let mut pen = Pen::new(0.0, 0.0, 0.0);
    scene.plain("before", pen.straight(20.0));
    let [mut main, mut branch] = scene.switch("points", pen, 1.0);
    scene.plain("main", main.straight(40.0));
    scene.plain("branch", branch.straight(15.0));
    scene.plain("branch2", branch.arc(190.0, -NINTH));
    scene
}

/// The same with a movable nose.
pub fn movable() -> Scene {
    let mut scene = switch();
    for entry in &mut scene.entries {
        if let Item::Track(track) = &mut entry.item {
            track.switch.movable_nose = track.kind == TrackKind::Switch;
        }
    }
    scene
}

/// Two switches between two parallel tracks.
pub fn crossover() -> Scene {
    let mut scene = Scene::new("tpb-stone");
    let mut pen = Pen::new(0.0, 0.0, 0.0);
    scene.plain("a0", pen.straight(20.0));
    let [mut main, mut branch] = scene.switch("p1", pen, 1.0);
    scene.plain("a1", main.straight(60.0));
    // to where the switch on the other track, 4.75 m to the left, ends
    let mut other = Pen::new(4.75, 200.0, std::f64::consts::PI);
    let mut ends = Scene::new("").switch("", other, 1.0);
    let gap = (ends[1].at.x - branch.at.x) / NINTH.sin();
    other.at.z = branch.at.z + gap * NINTH.cos() + (200.0 - ends[1].at.z);
    scene.plain("middle", branch.straight(gap));
    ends = scene.switch("p2", other, 1.0);
    scene.plain("b1", ends[0].straight(40.0));
    let mut back = other;
    back.angle = 0.0;
    scene.plain("b0", back.straight(30.0));
    scene
}

/// A double slip 1:9: the ends of the diagonals are switches, the middle of it plain tracks.
pub fn double_slip() -> Scene {
    let mut scene = Scene::new("tpd-stone");
    let half = 0.5 * NINTH;
    let tangent = 190.0 * half.tan();
    let start = |angle: f64| {
        let mut pen = Pen::new(0.0, 40.0, angle + std::f64::consts::PI);
        pen.straight(tangent);
        pen.angle = angle;
        pen
    };
    let pi = std::f64::consts::PI;
    // the two lines, 1 and 2, each from both ends
    for (name, angle, turn) in [
        ("a", half, -1.0),
        ("b", -half, 1.0),
        ("c", half + pi, -1.0),
        ("d", -half + pi, 1.0),
    ] {
        // the slip goes over to the other line, half of it from each end; a short straight of the arc is left in the middle
        let pen = start(angle);
        let (mut main, mut slip) = (pen, pen);
        let rest = 0.4 / 190.0;
        let paths = vec![
            vec![main.straight(tangent - 1.0)],
            vec![slip.arc(190.0, turn * (half - rest))],
        ];
        scene.add(&format!("slip_{name}"), TrackKind::Switch, paths);
        if name == "a" || name == "b" {
            scene.plain(&format!("{name}-middle"), main.straight(2.0));
            scene.plain(&format!("{name}-slip"), slip.arc(190.0, turn * 2.0 * rest));
        }
        let mut out = Pen {
            angle: angle + pi,
            ..pen
        };
        scene.plain(&format!("{name}-out"), out.straight(30.0));
    }
    scene
}

/// Two tracks crossing at an angle, degrees.
pub fn crossing(angle: f64) -> Scene {
    let mut scene = Scene::new("tpd-stone");
    for (name, angle) in [("one", -0.5 * angle), ("other", 0.5 * angle)] {
        let way = angle.to_radians();
        let mut pen = Pen::new(0.0, 40.0, way);
        pen.straight(-35.0);
        scene.plain(name, pen.straight(70.0));
    }
    scene
}
