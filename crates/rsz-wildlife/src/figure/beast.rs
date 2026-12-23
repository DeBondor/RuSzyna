// SPDX-License-Identifier: MPL-2.0
//! The deer and the boar. The hooves are put where they stand on the ground and the legs are bent to reach them, so in a gallop they
//! go with the ground under them.

use rsz_core::glam::{Quat, Vec3};

use super::Mesh;
use super::build::{Color, Ring, color, ring};
use crate::game::{boar_gait, deer_gait};
use crate::stance::{Clip, LOOKS};

/// What a beast does with its body at a moment.
#[derive(Clone, Copy, Debug, Default)]
struct Pose {
    /// Its head: 0 at the ground .. 1 held high in alarm.
    head: f32,
    /// A nod or a toss of the snout, degrees up.
    toss: f32,
    /// The head turned, degrees to the left.
    look: f32,
    /// The tail swung, -1 .. 1.
    tail: f32,
    /// The part of a stride of its gallop, 0 .. 1.
    stride: f32,
    /// How much of a gallop it is, 0 stands .. 1.
    gallop: f32,
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn wave(turns: f32) -> f32 {
    (turns * std::f32::consts::TAU).sin()
}

/// How high the head of a grazing deer is.
fn grazing(seconds: f32) -> f32 {
    0.85 * (smooth(4.1, 4.9, seconds) - smooth(8.9, 9.7, seconds))
}

fn rooting(seconds: f32) -> f32 {
    0.8 * (smooth(4.4, 5.0, seconds) - smooth(6.1, 6.8, seconds))
}

/// The looks round at a train: turned, held, and back.
fn look(variant: u8, there: [f32; 2], back: [f32; 2], seconds: f32) -> f32 {
    let look = LOOKS[usize::from(variant).min(LOOKS.len() - 1)] as f32;
    look * (smooth(there[0], there[1], seconds) - smooth(back[0], back[1], seconds))
}

/// Between two poses, in the stride of the first one.
fn between(from: Pose, to: Pose, share: f32) -> Pose {
    Pose {
        head: mix(from.head, to.head, share),
        toss: mix(from.toss, to.toss, share),
        look: mix(from.look, to.look, share),
        tail: mix(from.tail, to.tail, share),
        gallop: mix(from.gallop, to.gallop, share),
        stride: from.stride,
    }
}

/// The head held high in alarm.
const ALARMED: Pose = Pose {
    head: 1.0,
    toss: 0.0,
    look: 0.0,
    tail: 0.0,
    stride: 0.0,
    gallop: 0.0,
};

fn deer_pose(clip: Clip, variant: u8, seconds: f32) -> Pose {
    match clip {
        Clip::DeerStartled => {
            let from = deer_pose(Clip::DeerGrazing, 0, f32::from(variant) * 0.75);
            between(from, ALARMED, smooth(0.0, 0.3, seconds))
        }
        Clip::DeerFlight => {
            let (stride, gallop) = deer_gait(f64::from(seconds));
            let flees = Pose {
                head: 1.0,
                toss: 6.0 * wave(stride as f32) * gallop as f32,
                look: look(variant, [0.05, 0.4], [0.7, 1.1], seconds),
                stride: stride as f32,
                gallop: gallop as f32,
                tail: 0.0,
            };
            // it ends as the grazing is after 5.6 s
            between(
                flees,
                deer_pose(Clip::DeerGrazing, 0, 5.6),
                smooth(4.9, 5.4, seconds),
            )
        }
        _ => {
            let head = grazing(seconds);
            Pose {
                head,
                // it tears the grass, and looks about when it has raised its head
                toss: 5.0 * wave(seconds) * (1.0 - head / 0.85),
                look: 25.0
                    * wave((seconds - 4.9) / 4.0)
                    * smooth(4.9, 5.7, seconds)
                    * (1.0 - smooth(8.0, 8.9, seconds)),
                ..Pose::default()
            }
        }
    }
}

fn boar_pose(clip: Clip, variant: u8, seconds: f32) -> Pose {
    const RUNS: f32 = 0.55;
    match clip {
        Clip::BoarStartled => {
            let from = boar_pose(Clip::BoarRooting, 0, f32::from(variant) * 0.5);
            between(from, ALARMED, smooth(0.0, 0.3, seconds))
        }
        Clip::BoarStart => {
            let (stride, gallop) = boar_gait(clip, f64::from(seconds));
            // it treads on the spot while it is turned
            let treads = smooth(0.35, 0.5, seconds) * (1.0 - smooth(0.85, 1.0, seconds));
            Pose {
                head: 1.0 - (1.0 - RUNS) * smooth(0.6, 1.2, seconds),
                look: look(variant, [0.02, 0.25], [0.4, 0.8], seconds),
                stride: stride as f32 + (seconds * 2.0).fract() * f32::from(u8::from(seconds < 0.85)),
                gallop: (gallop as f32).max(treads * 0.3),
                ..Pose::default()
            }
        }
        Clip::BoarGallop => {
            let (stride, gallop) = boar_gait(clip, f64::from(seconds));
            Pose {
                head: RUNS,
                toss: 6.0 * wave(stride as f32),
                stride: stride as f32,
                gallop: gallop as f32,
                ..Pose::default()
            }
        }
        Clip::BoarStop => {
            let (stride, gallop) = boar_gait(clip, f64::from(seconds));
            let stops = Pose {
                head: RUNS,
                toss: 6.0 * wave(stride as f32) * gallop as f32,
                stride: stride as f32,
                gallop: gallop as f32,
                ..Pose::default()
            };
            // it ends as the rooting is after 0.3 s
            between(
                stops,
                boar_pose(Clip::BoarRooting, 0, 0.3),
                smooth(0.9, 1.9, seconds),
            )
        }
        _ => {
            let head = rooting(seconds);
            Pose {
                head,
                tail: wave(seconds),
                // the snout pushed into the ground and tossed
                toss: 14.0 * wave(seconds) * (1.0 - head / 0.8),
                look: 20.0
                    * wave((seconds - 5.0) / 2.0)
                    * smooth(5.0, 5.4, seconds)
                    * (1.0 - smooth(5.8, 6.1, seconds)),
                ..Pose::default()
            }
        }
    }
}

/// The measures of a beast, metres.
struct Build {
    /// Where the forelegs and the hind legs join the body, and how far from its middle.
    fore: Vec3,
    hind: Vec3,
    /// The upper and the lower half of a leg.
    fore_leg: [f32; 2],
    hind_leg: [f32; 2],
    /// Thickness of a leg at the body, at the knee and over the hoof.
    thick: [f32; 3],
    leg: Color,
    hoof: Color,
    /// How far a hoof goes forward and back while it is on the ground, how high it is raised, and the part of a stride it is on the
    /// ground for.
    reach: f32,
    raise: f32,
    grounded: f32,
    /// How high the body goes up in a leap.
    leap: f32,
}

/// The place of a hoof in the frame of the body: under `stand`, or on its way in a stride.
fn hoof(build: &Build, stand: Vec3, pose: &Pose, shift: f32) -> Vec3 {
    let part = (pose.stride + shift).rem_euclid(1.0);
    let (along, up) = if part < build.grounded {
        // it goes back with the ground
        (1.0 - 2.0 * part / build.grounded, 0.0)
    } else {
        let part = (part - build.grounded) / (1.0 - build.grounded);
        let swing = part * part * (3.0 - 2.0 * part);
        (2.0 * swing - 1.0, (part * std::f32::consts::PI).sin())
    };
    let off = Vec3::new(0.0, up * build.raise, along * build.reach);
    Vec3::new(stand.x, 0.0, stand.z) + off * pose.gallop
}

/// A leg from the body to its hoof, bent forwards at the knee or backwards at the hock.
fn leg(build: &Build, top: Vec3, foot: Vec3, halves: [f32; 2], bend: f32, mesh: &mut Mesh) {
    let ankle = foot + Vec3::Y * 0.04;
    let line = ankle - top;
    let length = line.length().max(0.05);
    // the joint at the body gives way a little when the leg is stretched out, so the hoof stays where it stands
    let longer = (length * 1.002 / (halves[0] + halves[1])).max(1.0);
    let halves = halves.map(|half| half * longer);
    let way = line.normalize_or(-Vec3::Y);
    let along = (length * length + halves[0] * halves[0] - halves[1] * halves[1]) / (2.0 * length);
    let aside = (halves[0] * halves[0] - along * along).max(0.0).sqrt();
    let forward = Vec3::X.cross(-way).normalize_or(Vec3::Z);
    let knee = top + way * along - forward * (aside * -bend);
    let end = top + way * length;
    let [thigh, joint, shank] = build.thick;
    mesh.tube(
        &[
            ring(top + Vec3::Y * thigh * 0.6, thigh * 0.55, thigh * 0.8, build.leg),
            ring(top.lerp(knee, 0.35), thigh * 0.6, thigh, build.leg),
            ring(knee, joint, joint * 1.1, build.leg),
            ring(knee.lerp(end, 0.4), shank, shank, build.leg),
            ring(end, shank * 1.05, shank * 1.1, build.leg),
        ],
        Vec3::X,
    );
    mesh.tube(
        &[
            ring(end, shank * 1.1, shank * 1.2, build.hoof),
            ring(
                end - Vec3::Y * 0.035 + Vec3::Z * 0.012,
                shank * 1.3,
                shank * 1.7,
                build.hoof,
            ),
        ],
        Vec3::X,
    );
}

/// The four legs, and how the body is moved by the gallop: up, and its front up (radians).
fn legs(build: &Build, pose: &Pose, mesh: &mut Mesh) -> (f32, Quat) {
    let up = build.leap * pose.gallop * (0.5 - 0.5 * (std::f32::consts::TAU * (pose.stride - 0.35)).cos());
    let lean = 0.09 * pose.gallop * wave(pose.stride + 0.05);
    let turn = Quat::from_rotation_x(-lean);
    // the hind legs nearly together, then the forelegs
    let four = [
        (build.fore, build.fore_leg, 1.0, 0.50, 1.0),
        (build.fore, build.fore_leg, -1.0, 0.62, 1.0),
        (build.hind, build.hind_leg, 1.0, 0.0, -1.0),
        (build.hind, build.hind_leg, -1.0, 0.10, -1.0),
    ];
    for (joint, halves, side, shift, bend) in four {
        let joint = Vec3::new(joint.x * side, joint.y, joint.z);
        let top = turn * joint + Vec3::Y * up;
        let foot = hoof(
            build,
            joint + Vec3::Z * (0.03 * f32::from(u8::from(bend < 0.0))),
            pose,
            -shift,
        );
        leg(build, top, foot, halves, bend, mesh);
    }
    (up, turn)
}

/// Where a neck and a head are and how they are turned.
struct Head {
    /// From the body to the back of the skull.
    neck: [Vec3; 4],
    skull: Vec3,
    turn: Quat,
}

impl Head {
    /// `neck` and `snout` are the angles over the horizon of the neck and the snout, degrees.
    fn new(base: Vec3, length: f32, neck: f32, snout: f32, look: f32, body: &dyn Fn(Vec3) -> Vec3) -> Self {
        // the neck takes a part of the turn, bending on its way
        let turned = |share: f32, angle: f32| {
            Quat::from_rotation_y((look * share).to_radians()) * Quat::from_rotation_x(-angle.to_radians())
        };
        let mut points = [body(base); 4];
        for i in 1..4 {
            let share = 0.18 * i as f32;
            let bow = neck + (2.0 - i as f32) * -14.0;
            points[i] = points[i - 1] + turned(share, bow) * Vec3::Z * (length / 3.0);
        }
        Self {
            skull: points[3],
            neck: points,
            turn: turned(1.0, snout),
        }
    }

    fn at(&self, x: f32, y: f32, z: f32) -> Vec3 {
        self.skull + self.turn * Vec3::new(x, y, z)
    }
}

fn mix(low: f32, high: f32, share: f32) -> f32 {
    low + (high - low) * share
}

/// A thin leaf: an ear, pointing out.
fn ear(
    head: &Head,
    side: f32,
    foot: [f32; 3],
    tip: [f32; 3],
    wide: f32,
    [color, inside]: [Color; 2],
    mesh: &mut Mesh,
) {
    let place = |p: [f32; 3]| head.at(p[0] * side, p[1], p[2]);
    let (foot, tip) = (place(foot), place(tip));
    let across = (tip - foot).cross(head.turn * Vec3::Z).normalize_or(Vec3::Y) * wide;
    let middle = foot.lerp(tip, 0.45);
    let front = head.turn * Vec3::Z * (wide * 0.6);
    mesh.plate(&[
        (foot, inside),
        (middle - across, color),
        (tip, color),
        (middle + across, color),
    ]);
    mesh.plate(&[
        (foot, color),
        (middle - across, color),
        (middle - front, color),
        (middle + across, color),
    ]);
}

fn eye(head: &Head, side: f32, at: [f32; 3], size: f32, mesh: &mut Mesh) {
    const DARK: Color = color(0x0d_0b0a);
    let (a, b) = (
        head.at((at[0] - size) * side, at[1], at[2]),
        head.at(at[0] * side, at[1], at[2]),
    );
    mesh.tube(
        &[ring(a, size, size, DARK), ring(b, size, size, DARK)],
        head.turn * Vec3::Y,
    );
}

pub(super) fn deer(clip: Clip, variant: u8, seconds: f32, mesh: &mut Mesh) {
    const COAT: Color = color(0x9a_6238);
    const BACK: Color = color(0x74_4527);
    const BELLY: Color = color(0xc9_a988);
    const NECK: Color = color(0x8a_5834);
    const MUZZLE: Color = color(0x3a_2a22);
    const RUMP: Color = color(0xe6_d3b4);
    const ANTLER: Color = color(0xb0_9874);
    let build = Build {
        fore: Vec3::new(0.10, 0.80, 0.42),
        hind: Vec3::new(0.11, 0.86, -0.46),
        fore_leg: [0.385, 0.385],
        hind_leg: [0.43, 0.42],
        thick: [0.095, 0.036, 0.024],
        leg: color(0x86_5733),
        hoof: color(0x24_1c18),
        reach: 0.40,
        raise: 0.26,
        grounded: 0.28,
        leap: 0.20,
    };
    let pose = deer_pose(clip, variant, seconds);
    let (up, turn) = legs(&build, &pose, mesh);
    let body = |point: Vec3| turn * point + Vec3::Y * up;
    let part = |z: f32, y: f32, wide: f32, high: f32| Ring {
        at: body(Vec3::new(0.0, y, z)),
        wide,
        high,
        top: BACK,
        bottom: if (-0.35..0.4).contains(&z) { BELLY } else { COAT },
    };
    mesh.tube(
        &[
            Ring {
                top: RUMP,
                bottom: RUMP,
                ..part(-0.70, 0.99, 0.075, 0.11)
            },
            part(-0.60, 0.985, 0.155, 0.185),
            part(-0.40, 0.97, 0.185, 0.215),
            part(-0.12, 0.945, 0.19, 0.205),
            part(0.18, 0.94, 0.19, 0.225),
            part(0.42, 0.97, 0.17, 0.23),
            part(0.58, 1.02, 0.115, 0.17),
        ],
        Vec3::X,
    );
    // the tail, up in the flight
    let tail = body(Vec3::new(0.0, 1.07, -0.70));
    let raised = 0.11 * pose.gallop;
    mesh.tube(
        &[
            ring(tail, 0.035, 0.025, BACK),
            ring(tail + Vec3::new(0.0, -0.06 + raised, -0.05), 0.04, 0.025, COAT),
            ring(
                tail + Vec3::new(0.0, -0.14 + 2.0 * raised, -0.06),
                0.015,
                0.012,
                RUMP,
            ),
        ],
        Vec3::X,
    );
    let neck = mix(-70.0, 62.0, pose.head) - 22.0 * pose.gallop;
    let snout = mix(-72.0, -14.0, pose.head) + pose.toss;
    let head = Head::new(Vec3::new(0.0, 1.06, 0.48), 0.70, neck, snout, pose.look, &body);
    let [n0, n1, n2, n3] = head.neck;
    let side = head.turn * Vec3::X;
    mesh.tube(
        &[
            Ring {
                bottom: COAT,
                ..ring(n0, 0.115, 0.17, NECK)
            },
            Ring {
                bottom: COAT,
                ..ring(n1, 0.088, 0.125, NECK)
            },
            Ring {
                bottom: COAT,
                ..ring(n2, 0.07, 0.095, NECK)
            },
            Ring {
                bottom: BELLY,
                ..ring(n3, 0.06, 0.078, NECK)
            },
        ],
        Vec3::X.lerp(side, 0.4),
    );
    mesh.tube(
        &[
            ring(head.at(0.0, 0.005, -0.07), 0.05, 0.055, NECK),
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, 0.012, 0.03), 0.072, 0.078, BACK)
            },
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, 0.0, 0.13), 0.053, 0.058, BACK)
            },
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, -0.014, 0.24), 0.035, 0.038, NECK)
            },
            ring(head.at(0.0, -0.016, 0.30), 0.031, 0.031, MUZZLE),
        ],
        side,
    );
    for side in [1.0, -1.0] {
        eye(&head, side, [0.068, 0.028, 0.075], 0.013, mesh);
        ear(
            &head,
            side,
            [0.045, 0.055, -0.02],
            [0.19, 0.12, -0.05],
            0.036,
            [NECK, BELLY],
            mesh,
        );
        let tine = |a: [f32; 3], b: [f32; 3], thick: f32| {
            let place = |p: [f32; 3]| head.at(p[0] * side, p[1], p[2]);
            [
                ring(place(a), thick, thick, ANTLER),
                ring(place(b), thick * 0.45, thick * 0.45, ANTLER),
            ]
        };
        // a beam that sweeps back and out, and three tines to the front
        let beam: [[f32; 3]; 5] = [
            [0.03, 0.07, 0.0],
            [0.09, 0.20, -0.06],
            [0.18, 0.34, -0.10],
            [0.22, 0.49, -0.06],
            [0.19, 0.62, 0.0],
        ];
        let rings: [Ring; 5] = std::array::from_fn(|i| {
            let [x, y, z] = beam[i];
            let thick = 0.017 - 0.0028 * i as f32;
            ring(head.at(x * side, y, z), thick, thick, ANTLER)
        });
        mesh.tube(&rings, head.turn * Vec3::Z);
        mesh.tube(&tine([0.045, 0.10, -0.01], [0.08, 0.17, 0.17], 0.011), Vec3::X);
        mesh.tube(&tine([0.18, 0.33, -0.10], [0.21, 0.42, 0.08], 0.010), Vec3::X);
        mesh.tube(&tine([0.22, 0.48, -0.06], [0.30, 0.60, -0.04], 0.009), Vec3::X);
    }
}

pub(super) fn boar(clip: Clip, variant: u8, seconds: f32, mesh: &mut Mesh) {
    const COAT: Color = color(0x4c_4038);
    const BACK: Color = color(0x2c_2420);
    const BELLY: Color = color(0x5a_4b40);
    const SNOUT: Color = color(0x7a_5f55);
    const TUSK: Color = color(0xe8_dfc8);
    let build = Build {
        fore: Vec3::new(0.10, 0.42, 0.30),
        hind: Vec3::new(0.10, 0.44, -0.36),
        fore_leg: [0.195, 0.195],
        hind_leg: [0.21, 0.21],
        thick: [0.085, 0.036, 0.026],
        leg: color(0x30_2824),
        hoof: color(0x18_1412),
        reach: 0.28,
        raise: 0.14,
        grounded: 0.30,
        leap: 0.08,
    };
    let pose = boar_pose(clip, variant, seconds);
    let (up, turn) = legs(&build, &pose, mesh);
    let body = |point: Vec3| turn * point + Vec3::Y * up;
    let part = |z: f32, y: f32, wide: f32, high: f32| Ring {
        at: body(Vec3::new(0.0, y, z)),
        wide,
        high,
        top: BACK,
        bottom: BELLY,
    };
    // high shoulders, a low narrow rump
    mesh.tube(
        &[
            part(-0.60, 0.53, 0.07, 0.10),
            part(-0.50, 0.53, 0.145, 0.18),
            part(-0.28, 0.54, 0.18, 0.215),
            part(0.0, 0.555, 0.195, 0.235),
            part(0.24, 0.585, 0.19, 0.255),
            part(0.42, 0.59, 0.15, 0.215),
        ],
        Vec3::X,
    );
    // the bristles along the back
    let ridge = |z: f32, y: f32| (body(Vec3::new(0.0, y, z)), BACK);
    mesh.plate(&[
        ridge(0.05, 0.74),
        ridge(-0.30, 0.74),
        ridge(-0.05, 0.835),
        ridge(0.18, 0.89),
        ridge(0.36, 0.855),
        ridge(0.44, 0.76),
    ]);
    let tail = body(Vec3::new(0.0, 0.60, -0.62));
    let swing = Vec3::X * 0.03 * pose.tail + Vec3::Y * 0.10 * pose.gallop;
    mesh.tube(
        &[
            ring(tail, 0.014, 0.014, COAT),
            ring(tail + Vec3::new(0.0, -0.10, -0.03) + swing, 0.010, 0.010, COAT),
            ring(
                tail + Vec3::new(0.0, -0.20, -0.02) + swing * 2.0,
                0.020,
                0.020,
                BACK,
            ),
        ],
        Vec3::X,
    );
    let neck = mix(-45.0, 14.0, pose.head);
    let snout = mix(-62.0, -12.0, pose.head) + pose.toss;
    let head = Head::new(Vec3::new(0.0, 0.60, 0.34), 0.24, neck, snout, pose.look, &body);
    let [n0, _, n2, n3] = head.neck;
    let side = head.turn * Vec3::X;
    mesh.tube(
        &[
            Ring {
                bottom: BELLY,
                ..ring(n0, 0.165, 0.225, BACK)
            },
            Ring {
                bottom: BELLY,
                ..ring(n2, 0.145, 0.185, BACK)
            },
            Ring {
                bottom: BELLY,
                ..ring(n3, 0.12, 0.145, BACK)
            },
        ],
        Vec3::X.lerp(side, 0.4),
    );
    // a long wedge down to the disc of the snout
    mesh.tube(
        &[
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, 0.01, -0.06), 0.105, 0.125, BACK)
            },
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, 0.0, 0.06), 0.10, 0.115, COAT)
            },
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, -0.025, 0.20), 0.062, 0.072, COAT)
            },
            Ring {
                bottom: BELLY,
                ..ring(head.at(0.0, -0.045, 0.33), 0.042, 0.045, COAT)
            },
            ring(head.at(0.0, -0.045, 0.36), 0.044, 0.044, SNOUT),
        ],
        side,
    );
    for side in [1.0, -1.0] {
        eye(&head, side, [0.088, 0.035, 0.105], 0.010, mesh);
        ear(
            &head,
            side,
            [0.06, 0.09, -0.02],
            [0.12, 0.235, -0.02],
            0.045,
            [BACK, COAT],
            mesh,
        );
        let tusk = |x: f32, y: f32, z: f32, thick: f32| ring(head.at(x * side, y, z), thick, thick, TUSK);
        mesh.tube(
            &[
                tusk(0.040, -0.075, 0.245, 0.009),
                tusk(0.062, -0.055, 0.262, 0.007),
                tusk(0.066, -0.015, 0.258, 0.002),
            ],
            Vec3::X,
        );
    }
}
