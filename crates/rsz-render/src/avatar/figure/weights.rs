// SPDX-License-Identifier: MPL-2.0
//! How much each corner of a skin follows which bones.
//!
//! A corner near a joint went to a place between those its bones would have taken it to, and that place tells the shares. Where the
//! bones move too much alike to tell them apart, the nearest ones share the corner.

use glam::{DVec3, Vec3};
use rsz_model::rig::VertexWeights;

use super::joints::Bones;
use super::parts::Rigid;
use crate::avatar::skeleton::{ALL, ARMS, BONES, Bone, LEGS};

/// So far off a place is taken as well as a share of the nearest bones which is wrong by a whole, metres.
const TRUST: f64 = 2.5e-3;
/// How often guesses are made like those beside them.
const SMOOTH: usize = 12;
/// Bones a corner follows at most.
const MOST: usize = 4;

/// The shares of all bones in a corner.
pub type Shares = [f64; BONES];

/// The bones beside each other, whose skin can hold together.
fn beside(one: Bone, other: Bone) -> bool {
    use Bone::{Chest, Head, Hips, Spine, ThighLeft, ThighRight};
    let pairs = [
        (Hips, ThighLeft),
        (Hips, ThighRight),
        (ThighLeft, ThighRight),
        (Hips, Spine),
        (Spine, Chest),
        (Chest, Head),
    ];
    one == other
        || one.parent() == Some(other)
        || other.parent() == Some(one)
        || pairs.contains(&(one, other))
        || pairs.contains(&(other, one))
}

/// The line of each bone while the person stands.
fn lines(bones: &Bones) -> [[DVec3; 2]; BONES] {
    let at = |bone: Bone| bones.joints[bone as usize];
    let tall = bones.height;
    let mut lines = ALL.map(|bone| [at(bone); 2]);
    lines[Bone::Hips as usize] = [
        at(Bone::Hips) - DVec3::Y * 0.02 * tall,
        at(Bone::Hips).lerp(at(Bone::Spine), 0.75),
    ];
    lines[Bone::Spine as usize][1] = at(Bone::Chest);
    lines[Bone::Chest as usize][1] = at(Bone::Neck) - DVec3::Y * 0.02 * tall;
    lines[Bone::Neck as usize][1] = at(Bone::Head);
    lines[Bone::Head as usize][1] = at(Bone::Head) + DVec3::Y * 0.08 * tall;
    for [upper, forearm, hand] in ARMS {
        let along = (at(hand) - at(forearm)).normalize_or(DVec3::NEG_Y);
        lines[upper as usize][1] = at(forearm);
        lines[forearm as usize][1] = at(hand);
        lines[hand as usize][1] = at(hand) + along * 0.09 * tall;
    }
    for [thigh, shin, foot, toes] in LEGS {
        lines[thigh as usize][1] = at(shin);
        lines[shin as usize][1] = at(foot);
        lines[foot as usize][1] = at(toes);
    }
    lines
}

fn distance(line: &[DVec3; 2], point: DVec3) -> f64 {
    let along = line[1] - line[0];
    let share = (point - line[0]).dot(along) / along.length_squared().max(1e-12);
    (line[0] + along * share.clamp(0.0, 1.0)).distance(point)
}

/// Shares by nothing but where the bones are.
fn near(lines: &[[DVec3; 2]; BONES], point: DVec3) -> Shares {
    let far = lines.each_ref().map(|line| distance(line, point).max(1e-3));
    let nearest = far.into_iter().fold(f64::MAX, f64::min);
    let best = far.iter().position(|&far| far == nearest).unwrap_or(0);
    let mut shares = [0.0; BONES];
    for (index, share) in shares.iter_mut().enumerate() {
        let toes = ALL[index] == Bone::ToesLeft || ALL[index] == Bone::ToesRight;
        if !toes && beside(ALL[best], ALL[index]) {
            *share = (nearest / far[index]).powi(6);
        }
    }
    normalised(shares)
}

fn normalised(mut shares: Shares) -> Shares {
    // only the largest ones stay
    let mut order: Vec<usize> = (0..BONES).collect();
    order.sort_by(|&one, &other| shares[other].total_cmp(&shares[one]));
    let least = 0.02 * shares[order[0]];
    for (place, &index) in order.iter().enumerate() {
        if place >= MOST || shares[index] < least {
            shares[index] = 0.0;
        }
    }
    let sum: f64 = shares.iter().sum();
    if sum > 0.0 {
        shares.map(|share| share / sum)
    } else {
        let mut whole = [0.0; BONES];
        whole[0] = 1.0;
        whole
    }
}

/// The shares nearest to some numbers which are none below nothing and make a whole together.
fn whole(values: &mut [f64]) {
    let mut sorted = values.to_vec();
    sorted.sort_by(|one, other| other.total_cmp(one));
    let (mut sum, mut off) = (0.0, 0.0);
    for (index, value) in sorted.iter().enumerate() {
        sum += value;
        let now = (sum - 1.0) / (index + 1) as f64;
        if value - now > 0.0 {
            off = now;
        }
    }
    for value in values {
        *value = (*value - off).max(0.0);
    }
}

/// The shares which bring a corner to where it is when the person sits, or else are like those of `near`.
/// Says as well how much of a guess they are, 0 to 1.
fn solve(moves: &[Rigid; BONES], standing: DVec3, sitting: DVec3, near: &Shares) -> (Shares, f64) {
    let off: [DVec3; BONES] = moves.each_ref().map(|moves| moves.apply(standing) - sitting);
    // the two bones beside each other which do it best
    let mut best = (f64::MAX, 0, 0);
    for one in 0..BONES - 2 {
        for other in one..BONES - 2 {
            if !beside(ALL[one], ALL[other]) || near[one] == 0.0 || near[other] == 0.0 {
                continue;
            }
            let way = off[other] - off[one];
            let share = (-off[one].dot(way) / way.length_squared().max(1e-12)).clamp(0.0, 1.0);
            let wrong = (off[one] + way * share).length_squared();
            let unlike = 2.0 - near[one] - if other == one { 0.0 } else { near[other] };
            let cost = wrong + TRUST * TRUST * unlike;
            if cost < best.0 {
                best = (cost, one, other);
            }
        }
    }
    let (_, one, other) = best;
    let some: Vec<usize> = (0..BONES - 2)
        .filter(|&index| {
            index == one
                || index == other
                || near[index] > 0.0 && (beside(ALL[index], ALL[one]) || beside(ALL[index], ALL[other]))
        })
        .collect();
    let mut shares: Vec<f64> = some.iter().map(|&index| near[index]).collect();
    whole(&mut shares);
    // down the slope of what is wrong with them; the steepest way over it is as steep as all the squares together
    let steep: f64 = some.iter().map(|&index| off[index].length_squared()).sum::<f64>() + TRUST * TRUST;
    for _ in 0..400 {
        let wrong: DVec3 = some
            .iter()
            .zip(&shares)
            .map(|(&index, share)| off[index] * *share)
            .sum();
        for (&index, share) in some.iter().zip(&mut shares) {
            let slope = off[index].dot(wrong) + TRUST * TRUST * (*share - near[index]);
            *share -= slope / steep;
        }
        whole(&mut shares);
    }
    // where no shares bring it there, another bone was at work, as that of the collar: then what is near is the better guess
    let wrong: DVec3 = some
        .iter()
        .zip(&shares)
        .map(|(&index, share)| off[index] * *share)
        .sum();
    let guess = ((wrong.length() - 0.005) / 0.010).clamp(0.0, 1.0);
    let mut all = near.map(|share| share * guess);
    for (&index, share) in some.iter().zip(shares) {
        all[index] += share * (1.0 - guess);
    }
    (normalised(all), guess)
}

/// The bone near each corner which brings it the nearest to where it is when the person sits, and how far it is off then, metres.
pub fn likeliest(bones: &Bones) -> Vec<(usize, f64)> {
    let lines = lines(bones);
    let of = |corner: &super::parts::Corner| {
        let near = near(&lines, corner.standing);
        (0..BONES - 2)
            .filter(|&bone| near[bone] > 0.0 && ALL[bone] != Bone::Neck)
            .map(|bone| (bone, bones.moves[bone].off(corner)))
            .min_by(|one, other| one.1.total_cmp(&other.1))
            .unwrap_or((0, f64::MAX))
    };
    bones.skin.corners.iter().map(of).collect()
}

/// The corners which go exactly where one of the nearest bones takes them, for each bone.
pub fn cores(bones: &Bones) -> [Vec<usize>; BONES] {
    const EXACT: f64 = 8e-4;
    let mut cores: [Vec<usize>; BONES] = std::array::from_fn(|_| Vec::new());
    for (corner, (bone, off)) in likeliest(bones).into_iter().enumerate() {
        if off < EXACT {
            cores[bone].push(corner);
        }
    }
    cores
}

/// How far from what follows one bone alone its skin goes on, metres along it: far down the trunk, but a sleeve doesn't move the
/// middle of the back.
fn reach(bone: Bone) -> f64 {
    match bone {
        Bone::Chest => 0.30,
        Bone::Hips | Bone::Spine | Bone::ThighLeft | Bone::ThighRight => 0.20,
        _ => 0.12,
    }
}

/// The shares a corner has by its way along the skin to what follows one bone alone. Nothing where no such way leads.
fn along(ways: &[Vec<f64>; BONES], corner: usize) -> Option<Shares> {
    const LEAST: f64 = 0.006;
    let mut shares = [0.0; BONES];
    for (index, share) in shares.iter_mut().enumerate() {
        let (far, most) = (ways[index].get(corner).copied(), reach(ALL[index]));
        if let Some(far) = far.filter(|far| *far < most) {
            *share = (1.0 - far / most) * (LEAST / (far + LEAST)).powi(2);
        }
    }
    let sum: f64 = shares.iter().sum();
    (sum > 0.0).then(|| shares.map(|share| share / sum))
}

/// The shares of every corner of the skin.
pub fn of_skin(bones: &Bones) -> Vec<Shares> {
    let lines = lines(bones);
    let ways = bones.cores.each_ref().map(|core| {
        if core.is_empty() {
            Vec::new()
        } else {
            bones.skin.along(core)
        }
    });
    let (mut all, guesses): (Vec<Shares>, Vec<f64>) = bones
        .skin
        .corners
        .iter()
        .enumerate()
        .map(|(number, corner)| {
            if let Some(hand) = bones.hands[number] {
                let mut whole = [0.0; BONES];
                whole[hand as usize] = 1.0;
                return (whole, 0.0);
            }
            let near = along(&ways, number).unwrap_or_else(|| near(&lines, corner.standing));
            solve(&bones.moves, corner.standing, corner.sitting, &near)
        })
        .unzip();
    // guesses of corners beside each other shouldn't differ much, or the skin would be folded there
    for _ in 0..SMOOTH {
        let before = all.clone();
        for (corner, guess) in guesses.iter().enumerate().filter(|(_, guess)| **guess > 0.0) {
            let beside = bones.skin.beside(corner);
            let count = beside.len().max(1) as f64;
            for (bone, share) in all[corner].iter_mut().enumerate() {
                let mean = beside.iter().map(|&other| before[other][bone]).sum::<f64>() / count;
                *share += (mean - *share) * 0.7 * guess;
            }
        }
    }
    for shares in &mut all {
        *shares = normalised(*shares);
    }
    for (shares, corner) in all.iter_mut().zip(&bones.skin.corners) {
        toes(bones, shares, corner.standing);
        neck(shares);
    }
    all
}

/// The hand each corner past a wrist belongs to. It follows that one alone: the fingers have bones of their own in the model, but none
/// here.
pub fn hands(bones: &Bones) -> Vec<Option<Bone>> {
    let mut hands = vec![None; bones.skin.corners.len()];
    for [_, forearm, hand] in ARMS {
        let (elbow, wrist) = (bones.joints[forearm as usize], bones.joints[hand as usize]);
        let down = (wrist - elbow).normalize_or(DVec3::NEG_Y);
        let cores: Vec<usize> = [forearm, hand]
            .iter()
            .flat_map(|&bone| bones.cores[bone as usize].iter().copied())
            .collect();
        let ways = bones.skin.along(&cores);
        for ((own, way), corner) in hands.iter_mut().zip(ways).zip(&bones.skin.corners) {
            let past = (corner.standing - wrist).dot(down);
            if past > 0.008 * bones.height
                && way < 0.13 * bones.height
                && corner.standing.distance(wrist) < 0.14 * bones.height
            {
                *own = Some(hand);
            }
        }
    }
    hands
}

/// Gives the toes what is ahead of their joint: no pose of the game bends them, so their share can only be told by the place.
fn toes(bones: &Bones, shares: &mut Shares, place: DVec3) {
    for [_, _, foot, toes] in LEGS {
        let (ankle, ball) = (bones.joints[foot as usize], bones.joints[toes as usize]);
        let ahead = ((ball - ankle) * DVec3::new(1.0, 0.0, 1.0)).normalize_or(DVec3::Z);
        let share = ((place - ball).dot(ahead) / (0.02 * bones.height) + 0.5).clamp(0.0, 1.0);
        let share = share * share * (3.0 - 2.0 * share);
        let both = shares[foot as usize];
        shares[toes as usize] = both * share;
        shares[foot as usize] = both - shares[toes as usize];
    }
}

/// What lies between the chest and the head follows the neck: it takes a half of the turn between them.
fn neck(shares: &mut Shares) {
    let [chest, neck, head] = [Bone::Chest, Bone::Neck, Bone::Head].map(|bone| bone as usize);
    let both = shares[chest].min(shares[head]);
    shares[chest] -= both;
    shares[head] -= both;
    shares[neck] += 2.0 * both;
}

/// How far the skin is off where the model has it when the person sits, bent by its shares: the root of the mean square and
/// the most of nineteen corners of twenty, metres. The hands don't count, whose fingers have no bones here.
pub fn wrong(bones: &Bones, shares: &[Shares]) -> [f64; 2] {
    let mut off: Vec<f64> = bones
        .skin
        .corners
        .iter()
        .zip(shares)
        .filter(|(_, shares)| ARMS.iter().all(|[_, _, hand]| shares[*hand as usize] == 0.0))
        .map(|(corner, shares)| {
            let place: DVec3 = (0..BONES)
                .map(|bone| bones.moves[bone].apply(corner.standing) * shares[bone])
                .sum();
            place.distance(corner.sitting)
        })
        .collect();
    if off.is_empty() {
        return [f64::MAX; 2];
    }
    off.sort_by(f64::total_cmp);
    let mean = off.iter().map(|off| off * off).sum::<f64>() / off.len() as f64;
    [mean.sqrt(), off[off.len() * 19 / 20]]
}

/// As a model has them.
pub fn packed(shares: &Shares) -> VertexWeights {
    let mut order: Vec<usize> = (0..BONES).collect();
    order.sort_by(|&one, &other| shares[other].total_cmp(&shares[one]));
    let largest = [order[0], order[1], order[2], order[3]];
    VertexWeights::new(
        largest.map(|bone| bone as u32),
        largest.map(|bone| shares[bone] as f32),
    )
}

/// The corners of a skin with their shares and the way they look, for others which are worn over it or stand for it far away.
pub struct Known<'a> {
    /// The places.
    pub places: Vec<Vec3>,
    /// The ways out of the skin.
    pub normals: Vec<Vec3>,
    /// The shares.
    pub shares: &'a [Shares],
}

impl Known<'_> {
    /// The shares of a corner of another mesh: those of the nearest corners which look the same way.
    pub fn at(&self, place: Vec3, normal: Vec3) -> Shares {
        const NEAR: usize = 5;
        let mut nearest = [(f32::MAX, 0_usize); NEAR];
        for (index, (other, looks)) in self.places.iter().zip(&self.normals).enumerate() {
            // whoever looks the other way is on the other side of a sleeve or a leg
            let turned = (1.0 - normal.dot(*looks)).max(0.0);
            let far = place.distance_squared(*other) * (1.0 + 3.0 * turned) + 2e-4 * turned;
            if far < nearest[NEAR - 1].0 {
                let at = nearest
                    .iter()
                    .position(|(than, _)| far < *than)
                    .unwrap_or(NEAR - 1);
                nearest[at..].rotate_right(1);
                nearest[at] = (far, index);
            }
        }
        let mut sum = [0.0; BONES];
        for (far, index) in nearest {
            if far < f32::MAX {
                let share = 1.0 / (f64::from(far) + 1e-6);
                for (sum, own) in sum.iter_mut().zip(&self.shares[index]) {
                    *sum += own * share;
                }
            }
        }
        normalised(sum)
    }
}
