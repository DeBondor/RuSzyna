// SPDX-License-Identifier: MPL-2.0
//! Which part of a skin follows which bone, and where the joints between them are.
//!
//! The parts come without names, from a person who faces anywhere. What they are follows from where they are on a body, how they turn
//! as it sits down, and from joints: two bones which meet in one don't slide along the axis they turn about.

use glam::{DMat3, DQuat, DVec3, Quat, Vec3};

use super::NoFigure;
use super::parts::{Corner, Hinge, Part, Rigid, Skin};
use crate::avatar::pose::Pose;
use crate::avatar::skeleton::{ALL, ARMS, BONES, Bone, Build, LEGS};

/// How far a corner may be off the movement of its part, metres: some models were rounded or bent a little more than others.
const OFF: [f64; 3] = [4e-4, 1e-3, 2e-3];
/// The fewest corners of a limb.
const LIMB: usize = 16;

/// The skeleton of somebody, found in their skin.
#[derive(Clone, Debug)]
pub struct Bones {
    /// The skin in the frame of the person, who faces ahead in both poses.
    pub skin: Skin,
    /// From the frame of the model to that of the person, standing and sitting.
    pub upright: Rigid,
    /// The same for the sitting model.
    pub seated: Rigid,
    /// How each bone goes from standing to sitting.
    pub moves: [Rigid; BONES],
    /// Corners which follow a bone and no other one.
    pub cores: [Vec<usize>; BONES],
    /// The hand each corner belongs to.
    pub hands: Vec<Option<Bone>>,
    /// Where the joints are while they stand.
    pub joints: [DVec3; BONES],
    /// The measures.
    pub build: Build,
    /// How tall they are, metres.
    pub height: f64,
}

/// A part with where it is.
#[derive(Clone, Copy, Debug)]
struct Piece {
    /// Its number among the parts.
    part: usize,
    count: usize,
    moves: Rigid,
    low: DVec3,
    high: DVec3,
    centre: DVec3,
    /// The middles of its upper and its lower end.
    top: DVec3,
    foot: DVec3,
}

impl Piece {
    fn new(skin: &Skin, number: usize, part: &Part) -> Self {
        let points = || part.corners.iter().map(|&corner| skin.corners[corner].standing);
        let low = points().fold(DVec3::MAX, DVec3::min);
        let high = points().fold(DVec3::MIN, DVec3::max);
        let mean = |of: &dyn Fn(f64) -> bool| {
            let (sum, count) = points()
                .filter(|point| of((point.y - low.y) / (high.y - low.y).max(1e-6)))
                .fold((DVec3::ZERO, 0), |(sum, count), point| (sum + point, count + 1));
            sum / f64::from(count.max(1))
        };
        Self {
            part: number,
            count: part.corners.len(),
            moves: part.moves,
            low,
            high,
            centre: mean(&|_| true),
            top: mean(&|share| share >= 0.7),
            foot: mean(&|share| share <= 0.3),
        }
    }

    fn tall(&self) -> f64 {
        self.high.y - self.low.y
    }

    fn wide(&self) -> f64 {
        let size = self.high - self.low;
        size.x.max(size.z)
    }
}

/// The largest of some pieces.
fn largest(pieces: &[Piece], fits: impl Fn(&Piece) -> bool) -> Option<&Piece> {
    pieces
        .iter()
        .filter(|piece| fits(piece))
        .max_by_key(|piece| piece.count)
}

/// The point of a hinge which is the nearest to a line.
fn meets(hinge: &Hinge, from: DVec3, along: DVec3) -> DVec3 {
    let along = along.normalize_or(DVec3::NEG_Y);
    let between = from - hinge.through;
    let dot = hinge.axis.dot(along);
    let across = (1.0 - dot * dot).max(1e-3);
    hinge.through + hinge.axis * ((between.dot(hinge.axis) - dot * between.dot(along)) / across)
}

/// A turn whose `y` is against `down` and whose `x` is about `hinge`: how a limb lies which hangs straight down when it is unturned.
fn lies(hinge: DVec3, down: DVec3) -> DQuat {
    let up = -down.normalize_or(DVec3::NEG_Y);
    let axis = (hinge - up * hinge.dot(up)).normalize_or(up.any_orthonormal_vector());
    DQuat::from_mat3(&DMat3::from_cols(axis, up, axis.cross(up)))
}

/// What everything is measured by.
struct Find {
    skin: Skin,
    parts: Vec<Part>,
    pieces: Vec<Piece>,
    height: f64,
}

/// A leg.
struct Leg {
    joints: [DVec3; 4],
    turns: [DQuat; 4],
    moves: [Rigid; 4],
    /// The numbers of the parts of the thigh, the shin and the foot.
    parts: [Option<usize>; 3],
    heel: f64,
    tips: f64,
}

/// An arm.
struct Arm {
    joints: [DVec3; 3],
    turns: [DQuat; 3],
    moves: [Rigid; 3],
    parts: [Option<usize>; 3],
}

impl Find {
    fn pelvis(&self) -> Option<&Piece> {
        let tall = self.height;
        largest(&self.pieces, |piece| {
            piece.low.y > 0.36 * tall
                && piece.high.y < 0.74 * tall
                && (0.44..0.64).contains(&(piece.centre.y / tall))
                && piece.wide() > 0.12 * tall
        })
    }

    fn thighs(&self, pelvis: &Piece) -> Option<[Piece; 2]> {
        let tall = self.height;
        let is_one = |piece: &Piece| {
            let hinge = Hinge::between(&pelvis.moves, &piece.moves);
            piece.count >= LIMB
                && (0.18..0.40).contains(&(piece.low.y / tall))
                && (0.33..0.56).contains(&(piece.high.y / tall))
                && piece.tall() > 0.08 * tall
                && hinge.is_some_and(|hinge| (0.8..2.6).contains(&hinge.angle) && hinge.slides.abs() < 0.012)
        };
        let first = largest(&self.pieces, is_one)?;
        let second = largest(&self.pieces, |piece| {
            is_one(piece) && (piece.centre - first.centre).length() > 0.045 * tall
        })?;
        Some([*first, *second])
    }

    /// Turns the person to face ahead in both poses, and puts them over the origin.
    fn face(&mut self) -> Result<[Rigid; 2], NoFigure> {
        let pelvis = *self.pelvis().ok_or(NoFigure::Lacks("hips"))?;
        let thighs = self.thighs(&pelvis).ok_or(NoFigure::Lacks("thighs"))?;
        let flat = |way: DVec3| (way * DVec3::new(1.0, 0.0, 1.0)).normalize_or_zero();
        // whoever sits down puts the thighs ahead
        let ahead = flat(
            thighs
                .iter()
                .map(|thigh| pelvis.moves.inverse().after(&thigh.moves).turn * DVec3::NEG_Y)
                .sum(),
        );
        let joints = thighs.map(|thigh| {
            let hinge = Hinge::between(&pelvis.moves, &thigh.moves);
            hinge.map_or(thigh.top, |hinge| {
                meets(&hinge, thigh.top, thigh.top - thigh.foot)
            })
        });
        let mut left = flat(joints[0] - joints[1]);
        if left.dot(DVec3::Y.cross(ahead)) < 0.0 {
            left = -left;
        }
        if left.dot(DVec3::Y.cross(ahead)) < 0.7 {
            return Err(NoFigure::Lacks("two legs side by side"));
        }
        let ahead = left.cross(DVec3::Y);
        let to_person = |left: DVec3, over: DVec3| {
            let turn = DQuat::from_mat3(&DMat3::from_cols(left, DVec3::Y, left.cross(DVec3::Y))).inverse();
            Rigid {
                turn,
                shift: turn * -(over * DVec3::new(1.0, 0.0, 1.0)),
            }
        };
        let middle = 0.5 * (joints[0] + joints[1]);
        let upright = to_person(left, middle);
        let seated = to_person(
            DVec3::Y.cross(flat(pelvis.moves.turn * ahead)),
            pelvis.moves.apply(middle),
        );
        for corner in &mut self.skin.corners {
            *corner = Corner {
                standing: upright.apply(corner.standing),
                sitting: seated.apply(corner.sitting),
            };
        }
        Ok([upright, seated])
    }

    /// How the middle of the trunk or the head moves between two heights, in shares of the whole.
    fn core(&self, from: f64, to: f64) -> Option<(Rigid, Vec<usize>)> {
        let tall = self.height;
        let mut some: Vec<usize> = (0..self.skin.corners.len())
            .filter(|&corner| {
                let place = self.skin.corners[corner].standing;
                (from * tall..to * tall).contains(&place.y) && place.x.abs() < 0.08 * tall
            })
            .collect();
        let mut moves = self.skin.fit(&some)?.0;
        // hands or hair which move otherwise are left out
        for _ in 0..3 {
            let mut off: Vec<f64> = some
                .iter()
                .map(|&corner| moves.off(&self.skin.corners[corner]))
                .collect();
            off.sort_by(f64::total_cmp);
            let most = (2.0 * off[off.len() / 2]).max(1e-3);
            some.retain(|&corner| moves.off(&self.skin.corners[corner]) <= most);
            moves = self.skin.fit(&some)?.0;
        }
        some.retain(|&corner| moves.off(&self.skin.corners[corner]) <= 2e-3);
        Some((moves, some))
    }

    /// A joint in the middle of the body: on the hinge if there is one near where people have it.
    fn middle(&self, below: &Rigid, above: &Rigid, height: f64, behind: f64) -> DVec3 {
        let tall = self.height;
        let usual = DVec3::new(0.0, height * tall, -behind * tall);
        let hinge = Hinge::between(below, above).filter(|hinge| hinge.angle > 0.03);
        hinge
            .map(|hinge| hinge.nearest(usual) * DVec3::new(0.0, 1.0, 1.0))
            .filter(|joint| {
                (joint.y - usual.y).abs() < 0.045 * tall && (joint.z - usual.z).abs() < 0.045 * tall
            })
            .unwrap_or(usual)
    }

    fn leg(&self, pelvis: &Piece, thigh: &Piece) -> Result<Leg, NoFigure> {
        let tall = self.height;
        let hip = Hinge::between(&pelvis.moves, &thigh.moves).ok_or(NoFigure::Lacks("a hip"))?;
        let hip = meets(&hip, thigh.top, thigh.top - thigh.foot);
        let joins = |one: &Piece, other: &Piece, least: f64| {
            Hinge::between(&one.moves, &other.moves)
                .filter(|hinge| hinge.angle > least && hinge.slides.abs() < 0.008)
        };
        let shin = largest(&self.pieces, |piece| {
            piece.count >= LIMB
                && (0.07..0.27).contains(&(piece.centre.y / tall))
                && piece.high.y < 0.36 * tall
                && piece.tall() > 0.07 * tall
                && joins(thigh, piece, 0.5).is_some()
                && (piece.top - thigh.foot).length() < 0.12 * tall
        })
        .ok_or(NoFigure::Lacks("a shin"))?;
        let bends = joins(thigh, shin, 0.5).ok_or(NoFigure::Lacks("a knee"))?;
        let knee = bends.nearest(0.5 * (thigh.foot + shin.top));
        let axis = if bends.axis.x < 0.0 {
            -bends.axis
        } else {
            bends.axis
        };

        // the shin goes on down to the ankle
        let along = (shin.foot - knee).normalize_or(DVec3::NEG_Y);
        let usual = shin.foot + along * ((shin.foot.y - 0.052 * tall) / (-along.y).max(0.2));
        let foot = largest(&self.pieces, |piece| {
            piece.high.y < 0.10 * tall
                && (piece.centre.x - usual.x).abs() < 0.03 * tall
                && (piece.centre.z - usual.z).abs() < 0.10 * tall
        });
        let ankle = foot
            .and_then(|foot| Hinge::between(&shin.moves, &foot.moves))
            .filter(|hinge| hinge.angle > 0.05)
            .map(|hinge| hinge.nearest(usual))
            .filter(|joint| joint.distance(usual) < 0.03 * tall)
            .unwrap_or(usual);
        let on_foot = foot.map_or(shin.moves, |foot| foot.moves);

        // the way the foot points: the longer way of what is around the ankle on the floor
        let points: Vec<DVec3> = self
            .skin
            .corners
            .iter()
            .map(|corner| corner.standing)
            .filter(|place| {
                place.y < 0.045 * tall
                    && (place.x - ankle.x).abs() < 0.07 * tall
                    && (place.z - ankle.z).abs() < 0.15 * tall
            })
            .collect();
        if points.len() < FEET {
            return Err(NoFigure::Lacks("a foot"));
        }
        let centre = points.iter().sum::<DVec3>() / points.len() as f64;
        let (xx, zz, xz) = points.iter().fold((0.0, 0.0, 0.0), |(xx, zz, xz), point| {
            let off = *point - centre;
            (xx + off.x * off.x, zz + off.z * off.z, xz + off.x * off.z)
        });
        let yaw = 0.5 * (2.0 * xz).atan2(zz - xx);
        let turn = DQuat::from_rotation_y(yaw.clamp(-0.9, 0.9));
        let own: Vec<DVec3> = points
            .iter()
            .map(|point| turn.inverse() * (*point - ankle))
            .collect();
        let back = own.iter().map(|point| point.z).fold(f64::MAX, f64::min);
        let front = own.iter().map(|point| point.z).fold(f64::MIN, f64::max);
        let ball = back + 0.70 * (front - back);
        let (aside, count) = own
            .iter()
            .filter(|point| (point.z - ball).abs() < 0.03 * tall)
            .fold((0.0, 0), |(sum, count), point| (sum + point.x, count + 1));
        let low = DVec3::new(aside / f64::from(count.max(1)), 0.012 * tall - ankle.y, ball);
        Ok(Leg {
            joints: [hip, knee, ankle, ankle + turn * low],
            turns: [lies(axis, knee - hip), lies(axis, ankle - knee), turn, turn],
            moves: [thigh.moves, shin.moves, on_foot, on_foot],
            parts: [Some(thigh.part), Some(shin.part), foot.map(|foot| foot.part)],
            // shoes are round at both ends
            heel: (-back - 0.012).max(0.01),
            tips: (front - ball - 0.010).max(0.01),
        })
    }

    /// The pieces of an arm: its upper half, its lower one, and the hand if it is one.
    fn pieces_of_arm(&self, side: f64) -> Result<(&Piece, &Piece, Option<&Piece>), NoFigure> {
        let tall = self.height;
        let upper = largest(&self.pieces, |piece| {
            piece.count >= LIMB
                && piece.centre.x * side > 0.06 * tall
                && piece.low.y > 0.57 * tall
                && piece.high.y < 0.84 * tall
                && (0.62..0.79).contains(&(piece.centre.y / tall))
                && piece.tall() > 0.045 * tall
        })
        .ok_or(NoFigure::Lacks("an upper arm"))?;
        let forearm = largest(&self.pieces, |piece| {
            piece.count >= LIMB
                && piece.centre.x * side > 0.04 * tall
                && (0.44..0.70).contains(&(piece.centre.y / tall))
                && piece.high.y < 0.72 * tall
                && piece.centre.y < upper.centre.y - 0.05 * tall
                && piece.tall() > 0.045 * tall
                && (piece.top - upper.foot).length() < 0.10 * tall
                && Hinge::between(&upper.moves, &piece.moves).is_none_or(|hinge| hinge.slides.abs() < 0.012)
        })
        .ok_or(NoFigure::Lacks("a forearm"))?;
        // the hand is what comes after the forearm; of its many parts the largest one stands for all
        let along = (forearm.foot - upper.foot).normalize_or(DVec3::NEG_Y);
        let hand = largest(&self.pieces, |piece| {
            let past = piece.centre - forearm.foot;
            past.dot(along) > 0.0
                && past.length() < 0.10 * tall
                && piece.wide().max(piece.tall()) < 0.12 * tall
        });
        Ok((upper, forearm, hand))
    }

    /// Where the joint of the left shoulder is; the right one is on the other side of the same place.
    fn shoulder(&self, chest: &Rigid) -> Result<DVec3, NoFigure> {
        let tall = self.height;
        let usual = DVec3::new(0.113 * tall, 0.812 * tall, -0.012 * tall);
        let mut found = Vec::new();
        for side in [1.0, -1.0] {
            let mirror = DVec3::new(side, 1.0, 1.0);
            let (upper, ..) = self.pieces_of_arm(side)?;
            // the shoulder goes along with an arm which is lifted, so its hinge is only near the joint. Of an arm which hardly moved it tells nothing
            let hinge = Hinge::between(chest, &upper.moves)
                .filter(|hinge| hinge.angle > 0.35)
                .map(|hinge| hinge.nearest(usual * mirror) * mirror);
            let line = upper.top + (upper.top - upper.foot).normalize_or(DVec3::Y) * (0.055 * tall);
            let is_near = |joint: &DVec3| joint.distance(usual) < 0.03 * tall;
            found.extend(hinge.or(Some(line * mirror)).filter(is_near));
        }
        let count = found.len() as f64;
        Ok(if found.is_empty() {
            usual
        } else {
            found.into_iter().sum::<DVec3>() / count
        })
    }

    fn arm(&self, side: f64, shoulder: DVec3) -> Result<Arm, NoFigure> {
        let tall = self.height;
        let (upper, forearm, hand) = self.pieces_of_arm(side)?;
        let between = 0.5 * (upper.foot + forearm.top);
        let bends = Hinge::between(&upper.moves, &forearm.moves).filter(|hinge| hinge.angle > 0.07);
        let elbow = bends
            .map(|hinge| hinge.nearest(between))
            .filter(|joint| joint.distance(between) < 0.03 * tall)
            .unwrap_or(between);
        let along = (forearm.foot - elbow).normalize_or(DVec3::NEG_Y);
        let usual = elbow + along * (0.144 * tall);
        let wrist = hand
            .and_then(|hand| Hinge::between(&forearm.moves, &hand.moves))
            .filter(|hinge| hinge.angle > 0.10)
            .map(|hinge| hinge.nearest(usual))
            .filter(|joint| joint.distance(usual) < 0.025 * tall)
            .unwrap_or(usual);
        let (above, below) = (elbow - shoulder, wrist - elbow);
        let hinge = -above.normalize().cross(below.normalize());
        // an arm which is almost straight doesn't tell which way it bends
        let straight = 1.0 - (hinge.length() / 0.17).min(1.0);
        let hinge = hinge.normalize_or_zero() + DVec3::X * 2.0 * straight;
        let one = lies(hinge, above);
        let core = [Some(forearm), hand].into_iter().flatten();
        let core: Vec<usize> = core
            .flat_map(|piece| self.parts[piece.part].corners.iter().copied())
            .collect();
        let palm = self.palm(&core, wrist, below, side);
        // the forearm is as twisted as the hand by a half, as the two bones in it are
        let own = lies(hinge, below);
        let two = palm.map_or(own, |palm| {
            let across = palm * DVec3::X;
            let half = own * DVec3::X + across - below * (across.dot(below) / below.length_squared());
            lies(half, below)
        });
        Ok(Arm {
            joints: [shoulder, elbow, wrist],
            turns: [one, two, palm.unwrap_or(two)],
            moves: [
                upper.moves,
                forearm.moves,
                hand.map_or(forearm.moves, |hand| hand.moves),
            ],
            parts: [Some(upper.part), Some(forearm.part), hand.map(|hand| hand.part)],
        })
    }

    /// How a hand lies: it is as long as the fingers and as thin as the palm. Unturned it hangs down with the palm to the thigh.
    fn palm(&self, core: &[usize], wrist: DVec3, forearm: DVec3, side: f64) -> Option<DQuat> {
        let tall = self.height;
        let down = forearm.normalize_or(DVec3::NEG_Y);
        let ways = self.skin.along(core);
        let points: Vec<DVec3> = self
            .skin
            .corners
            .iter()
            .zip(ways)
            .filter(|(_, way)| *way < 0.13 * tall)
            .map(|(corner, _)| corner.standing - wrist)
            .filter(|off| off.dot(down) > 0.008 * tall && off.length() < 0.13 * tall)
            .collect();
        if points.len() < FEET {
            return None;
        }
        let centre = points.iter().sum::<DVec3>() / points.len() as f64;
        let mut spread = DMat3::ZERO;
        for point in &points {
            let off = *point - centre;
            spread += DMat3::from_cols(off * off.x, off * off.y, off * off.z);
        }
        let mut fingers = centre;
        for _ in 0..60 {
            fingers = (spread * fingers).normalize_or(down);
        }
        if fingers.dot(centre) < 0.0 {
            fingers = -fingers;
        }
        // the thinnest way across them, of two at right angles
        let one = fingers.any_orthonormal_vector();
        let two = fingers.cross(one);
        let (a, b, c) = (
            one.dot(spread * one),
            two.dot(spread * two),
            one.dot(spread * two),
        );
        let angle = 0.5 * (2.0 * c).atan2(a - b) + std::f64::consts::FRAC_PI_2;
        let thin = one * angle.cos() + two * angle.sin();
        // the fingers and the thumb are bent to the side of the palm, so both ends of the hand lie nearer to it than its middle
        let long = fingers.dot(spread * fingers) / points.len() as f64;
        let bent: f64 = points
            .iter()
            .map(|point| *point - centre)
            .map(|off| (off.dot(fingers).powi(2) / long.max(1e-9) - 1.0) * off.dot(thin))
            .sum();
        let palm = thin * bent.signum();
        Some(lies(palm * -side, fingers))
    }
}

/// The fewest corners of a foot.
const FEET: usize = 12;

impl Bones {
    /// Finds the bones of somebody in their skin.
    pub fn find(skin: &Skin) -> Result<Self, NoFigure> {
        let mut failure = NoFigure::Empty;
        for off in OFF {
            match Self::found(skin.clone(), off) {
                Ok(bones) => return Ok(bones),
                Err(other) => failure = other,
            }
        }
        Err(failure)
    }

    fn found(mut skin: Skin, off: f64) -> Result<Self, NoFigure> {
        let (low, high) = skin
            .corners
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), corner| {
                (low.min(corner.standing.y), high.max(corner.standing.y))
            });
        let height = high - low;
        if !(1.0..2.5).contains(&height) {
            return Err(NoFigure::Lacks("the height of a person"));
        }
        for corner in &mut skin.corners {
            corner.standing.y -= low;
        }
        let parts = skin.parts(off);
        let pieces = |skin: &Skin, parts: &[Part]| {
            let numbered = parts.iter().enumerate();
            numbered
                .map(|(number, part)| Piece::new(skin, number, part))
                .collect()
        };
        let mut find = Find {
            pieces: pieces(&skin, &parts),
            skin,
            parts,
            height,
        };
        let [mut upright, seated] = find.face()?;
        upright.shift.y -= low;
        // the same corners make the same parts, seen from the front now
        for part in &mut find.parts {
            if let Some((moves, _)) = find.skin.fit(&part.corners) {
                part.moves = moves;
            }
        }
        find.pieces = pieces(&find.skin, &find.parts);
        find.bones(upright, seated)
    }
}

impl Find {
    fn bones(self, upright: Rigid, seated: Rigid) -> Result<Bones, NoFigure> {
        let tall = self.height;
        let pelvis = *self.pelvis().ok_or(NoFigure::Lacks("hips"))?;
        let mut thighs = self.thighs(&pelvis).ok_or(NoFigure::Lacks("thighs"))?;
        thighs.sort_by(|one, other| other.centre.x.total_cmp(&one.centre.x));
        let [left, right] = thighs.map(|thigh| self.leg(&pelvis, &thigh));
        let legs = [left?, right?];
        let trunk = |from, to| self.core(from, to).ok_or(NoFigure::Lacks("a trunk"));
        let mut cores: [Vec<usize>; BONES] = std::array::from_fn(|_| Vec::new());
        cores[Bone::Hips as usize] = self.parts[pelvis.part].corners.clone();
        let mut core = |bone: Bone, from: f64, to: f64| -> Result<Rigid, NoFigure> {
            let (moves, corners) = trunk(from, to)?;
            cores[bone as usize] = corners;
            Ok(moves)
        };
        let waist = core(Bone::Spine, 0.65, 0.69)?;
        let chest = core(Bone::Chest, 0.76, 0.82)?;
        let head = core(Bone::Head, 0.90, 1.01)?;

        let shoulder = self.shoulder(&chest)?;
        let arms = [
            self.arm(1.0, shoulder)?,
            self.arm(-1.0, shoulder * DVec3::new(-1.0, 1.0, 1.0))?,
        ];

        let mut joints = [DVec3::ZERO; BONES];
        let mut turns = [DQuat::IDENTITY; BONES];
        let mut moves = [pelvis.moves; BONES];
        let hips = 0.5 * (legs[0].joints[0] + legs[1].joints[0]);
        joints[Bone::Hips as usize] = DVec3::new(0.0, hips.y + 0.015 * tall, hips.z);
        joints[Bone::Spine as usize] = self.middle(&pelvis.moves, &waist, 0.638, 0.014);
        joints[Bone::Chest as usize] = self.middle(&waist, &chest, 0.722, 0.015);
        let neck = DVec3::new(0.0, 0.845 * tall, -0.012 * tall);
        joints[Bone::Neck as usize] = neck;
        joints[Bone::Head as usize] = DVec3::new(0.0, 0.875 * tall, -0.004 * tall);
        moves[Bone::Spine as usize] = waist;
        moves[Bone::Chest as usize] = chest;
        // the neck takes a half of the turn of the head
        let half = chest.turn.slerp(head.turn, 0.5);
        moves[Bone::Neck as usize] = Rigid {
            turn: half,
            shift: chest.apply(neck) - half * neck,
        };
        moves[Bone::Head as usize] = head;
        for (leg, bones) in legs.iter().zip(LEGS) {
            for (index, bone) in bones.into_iter().enumerate() {
                joints[bone as usize] = leg.joints[index];
                turns[bone as usize] = leg.turns[index];
                moves[bone as usize] = leg.moves[index];
                if let Some(&Some(part)) = leg.parts.get(index) {
                    cores[bone as usize] = self.parts[part].corners.clone();
                }
            }
        }
        for (arm, bones) in arms.iter().zip(ARMS) {
            for (index, bone) in bones.into_iter().enumerate() {
                joints[bone as usize] = arm.joints[index];
                turns[bone as usize] = arm.turns[index];
                moves[bone as usize] = arm.moves[index];
                if let Some(&Some(part)) = arm.parts.get(index) {
                    cores[bone as usize] = self.parts[part].corners.clone();
                }
            }
        }
        let mut build = straight(&joints, &turns, &moves);
        build.heel = (0.5 * (legs[0].heel + legs[1].heel)) as f32;
        build.tips = (0.5 * (legs[0].tips + legs[1].tips)) as f32;
        build.over_seat = self.over_seat(&joints, &moves) as f32;
        let mut bones = Bones {
            skin: self.skin,
            upright,
            seated,
            moves,
            cores,
            hands: Vec::new(),
            joints,
            build,
            height: tall,
        };
        bones.hands = super::weights::hands(&bones);
        Ok(bones)
    }

    /// How high the hips are over the lowest point of who sits, metres.
    fn over_seat(&self, joints: &[DVec3; BONES], moves: &[Rigid; BONES]) -> f64 {
        let tall = self.height;
        let hips = moves[0].apply(joints[0]);
        let lowest = self
            .skin
            .corners
            .iter()
            .filter(|corner| {
                let off = corner.sitting - hips;
                (0.36 * tall..0.58 * tall).contains(&corner.standing.y)
                    && off.x.abs() < 0.10 * tall
                    && off.z.abs() < 0.12 * tall
            })
            .map(|corner| corner.sitting.y)
            .fold(f64::MAX, f64::min);
        (hips.y - lowest).clamp(0.02 * tall, 0.12 * tall)
    }
}

/// The measures of a person whose limbs were laid straight down, with how they stand and sit.
fn straight(joints: &[DVec3; BONES], turns: &[DQuat; BONES], moves: &[Rigid; BONES]) -> Build {
    let mut laid = [DVec3::ZERO; BONES];
    let mut build = Build::default();
    let (mut stand, mut sit) = (Pose::default(), Pose::default());
    let sits = |bone: Bone| moves[bone as usize].turn * turns[bone as usize];
    for bone in ALL {
        let index = bone as usize;
        let (above, seated) = match bone.parent() {
            None => {
                laid[index] = joints[index];
                (DQuat::IDENTITY, DQuat::IDENTITY)
            }
            Some(parent) => {
                let turn = turns[parent as usize].inverse();
                laid[index] = laid[parent as usize] + turn * (joints[index] - joints[parent as usize]);
                (turns[parent as usize], sits(parent))
            }
        };
        let own = |above: DQuat, turn: DQuat| -> Quat { (above.inverse() * turn).normalize().as_quat() };
        stand.turns[index] = own(above, turns[index]);
        sit.turns[index] = own(seated, sits(bone));
    }
    // straight legs are longer than those of who stands at ease: the hips go up, and the soles stay on the floor
    let ankle = |of: &[DVec3; BONES]| 0.5 * (of[LEGS[0][2] as usize].y + of[LEGS[1][2] as usize].y);
    let up = ankle(joints) - ankle(&laid);
    build.joints = laid.map(|joint| (joint + DVec3::Y * up).as_vec3());
    stand.hips = Vec3::new(0.0, -up as f32, 0.0);
    build.stand = stand;
    build.sit = sit;
    build
}
