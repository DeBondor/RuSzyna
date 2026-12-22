// SPDX-License-Identifier: MPL-2.0
//! The wires over the tracks and what holds them.

use crate::line::{LENGTH, Line};
use crate::math::{V3, cos, num, nums, rad, sin};
use crate::scene::Scene;
use crate::terrain::{CROSSING, TUNNEL, in_tunnel};
use crate::tracks::{SPACING, TURNOUTS, Turnout, crossover_length, turnout_length};
use crate::trackside::{CARRIER, CONTACT};

/// The name of the source which feeds all wires.
pub const SOURCE: &str = "te_podstacja";
/// How far to the side of the track the wires hang at the masts, so that they wear the pantographs evenly.
const ZIGZAG: f64 = 0.25;
/// How high the carrying wire is over the contact wire in the tunnel.
const CARRIER_LOW: f64 = 0.35;
/// The masts of the stations: near the turnouts there must be one at the points and one at each end of the slanted track.
const STATION_A: [f64; 18] = [
    8.0, 56.0, 105.0, 139.0, 172.0, 220.0, 268.0, 316.0, 364.0, 395.0, 435.0, 480.0, 528.0, 576.0, 628.0,
    661.0, 695.0, 743.0,
];
const STATION_B: [f64; 18] = [
    3056.0, 3105.0, 3139.0, 3172.0, 3220.0, 3268.0, 3316.0, 3364.0, 3412.0, 3460.0, 3508.0, 3556.0, 3604.0,
    3628.0, 3661.0, 3695.0, 3744.0, 3795.0,
];
/// Where the wires of the second tracks begin and end.
const SECOND_A: (f64, f64) = (105.0, 695.0);
const SECOND_B: (f64, f64) = (3105.0, 3695.0);

/// How far a track is to the right of track 1 where it leaves it.
fn aside(turnout: &Turnout, s: f64) -> f64 {
    let sign = if turnout.facing { 1.0 } else { -1.0 };
    let ahead = (s - turnout.s) * sign;
    let (whole, bend) = (crossover_length(), turnout_length());
    let side = crate::tracks::offset(turnout.to).signum();
    // a parabola instead of the arc is right to a centimetre
    let curve = |d: f64| d * d / (2.0 * bend) / 9.0;
    side * match ahead {
        d if d <= 0.0 => 0.0,
        d if d < bend => curve(d),
        d if d > whole => SPACING,
        d if d > whole - bend => SPACING - curve(whole - d),
        d => (d - bend * 0.5) / 9.0,
    }
}

/// How far the second track of a station is to the right of track 1.
pub fn second(s: f64) -> f64 {
    let [first, last] = if s < 2000.0 { [0, 1] } else { [3, 4] };
    let half = if s < 2000.0 { 400.0 } else { 3400.0 };
    aside(&TURNOUTS[if s < half { first } else { last }], s)
}

/// Where the masts stand along the line.
fn supports() -> Vec<f64> {
    let mut out = STATION_A.to_vec();
    let last = TUNNEL.0 - 24.0;
    let run = |from: f64, to: f64, out: &mut Vec<f64>| {
        let mut s = from;
        while to - s > 1.0 {
            // closer together in curves, so that the wire stays over the track
            let line = Line::new();
            let bent = [s, s + 45.0].iter().any(|s| line.at(*s).roll.abs() > 0.5);
            let longest = if bent { 40.0 } else { 55.0 };
            let left = to - s;
            let step = if left <= longest {
                left
            } else if left < 2.0 * longest {
                left * 0.5
            } else {
                longest
            };
            s += step;
            if (s - CROSSING).abs() < 9.0 {
                // not on the road
                s = CROSSING - 12.0;
            }
            out.push(s);
        }
    };
    run(STATION_A[17], last, &mut out);
    let mut s = TUNNEL.0 + 2.0;
    while s < TUNNEL.1 {
        out.push(s);
        s += 19.33;
    }
    out.push(TUNNEL.1 + 24.0);
    run(TUNNEL.1 + 24.0, STATION_B[0], &mut out);
    out.extend(&STATION_B[1..]);
    out.extend([3845.0, LENGTH - 8.0]);
    out
}

/// A place where wires are held.
#[derive(Clone, Copy, Debug)]
struct Hold {
    s: f64,
    /// To the side of the axis of the track, and only for the zigzag.
    zigzag: f64,
    contact: V3,
    carrier: V3,
}

fn hold(line: &Line, s: f64, number: usize, track: f64) -> Hold {
    let place = line.at(s);
    let zigzag = if place.roll.abs() > 0.5 {
        // to the outside of the curve
        -ZIGZAG * place.roll.signum()
    } else if number.is_multiple_of(2) {
        ZIGZAG
    } else {
        -ZIGZAG
    };
    let right = track + zigzag + lean(place.roll);
    let up = CONTACT * cos(rad(place.roll));
    let carrier = up + if in_tunnel(s) { CARRIER_LOW } else { CARRIER };
    Hold {
        s,
        zigzag,
        contact: place.beside(right, up),
        carrier: place.beside(right, carrier),
    }
}

/// How far to the right a vehicle leans at the height of the wire.
fn lean(roll: f64) -> f64 {
    CONTACT * sin(rad(roll))
}

/// The spans of wire between the holds of one track.
fn spans(scene: &mut Scene, name: &str, holds: &[Hold]) {
    for w in holds.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let covered = in_tunnel((a.s + b.s) * 0.5) || in_tunnel(a.s) || in_tunnel(b.s);
        scene.say(&format!(
            "node -1 0 {name}_{:04} traction {SOURCE} 3300 3000 0.01 cu 12 0\n{}\n{}\n{}\n{}\n{} 8 2 0 vis endtraction",
            a.s.round() as i64,
            nums(a.contact, 3),
            nums(b.contact, 3),
            nums(a.carrier, 3),
            nums(b.carrier, 3),
            num(if covered { 0.25 } else { 0.5 }, 2),
        ));
    }
}

/// All wires, masts and gantries.
pub fn write(line: &Line, scene: &mut Scene) {
    let supports = supports();
    scene.note("the substation; every span names it, so none hangs on its neighbours");
    let at = crate::places::substation(line);
    scene.say(&format!(
        "node -1 0 {SOURCE} tractionpowersource {} 3300 0 0.1 3500 5 3 15 end",
        nums(at, 2)
    ));
    let first: Vec<Hold> = supports
        .iter()
        .enumerate()
        .map(|(i, s)| hold(line, *s, i, 0.0))
        .collect();
    scene.note("the wires of track 1");
    spans(scene, "te_siec_1", &first);
    for (name, (from, to)) in [("te_siec_2", SECOND_A), ("te_siec_12", SECOND_B)] {
        scene.note("the wires of the second track of a station");
        let ends = |s: f64| s == from || s == to;
        let holds: Vec<Hold> = supports
            .iter()
            .enumerate()
            .filter(|(_, s)| (from..=to).contains(*s))
            .map(|(i, s)| {
                let mut h = hold(line, *s, i, second(*s));
                if ends(*s) {
                    // over the wire of track 1, which it comes from
                    h.contact.y += 0.25;
                    h.carrier.y += 0.25;
                }
                h
            })
            .collect();
        spans(scene, name, &holds);
    }
    scene.note("what holds the wires");
    for h in &first {
        let place = line.at(h.s);
        let doubled = [SECOND_A, SECOND_B].iter().any(|(a, b)| (*a..=*b).contains(&h.s));
        if doubled {
            gantry(scene, line, h);
        } else if in_tunnel(h.s) {
            let model = if h.zigzag > 0.0 {
                "wspornik_p"
            } else {
                "wspornik_l"
            };
            scene.beside("", model, &place, (0.0, 0.0), 0.0);
        } else {
            let model = if h.zigzag > 0.0 { "slup_p" } else { "slup_l" };
            scene.beside("", model, &place, (lean(place.roll), 0.0), 0.0);
        }
    }
}

fn gantry(scene: &mut Scene, line: &Line, h: &Hold) {
    let place = line.at(h.s);
    // station B is station A the other way round
    let (turn, platform, siding) = if h.s < 2000.0 {
        (0.0, 300.0..=480.0, 200.0..=480.0)
    } else {
        (180.0, 3330.0..=3480.0, 3310.0..=3610.0)
    };
    let model = if platform.contains(&h.s) {
        "bramka_20"
    } else if siding.contains(&h.s) {
        "bramka_15"
    } else {
        "bramka_10"
    };
    scene.beside("", model, &place, (0.0, 0.0), turn);
    for right in [h.zigzag, second(h.s) + h.zigzag] {
        scene.beside("", "wieszak", &place, (right, 0.0), 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_not_too_long() {
        let s = supports();
        assert!(s[0] < 10.0 && s[s.len() - 1] > LENGTH - 10.0);
        for w in s.windows(2) {
            assert!(w[1] > w[0] + 10.0 && w[1] < w[0] + 56.0, "{w:?}");
        }
    }

    #[test]
    fn wires_stay_over_the_track() {
        let line = Line::new();
        let holds: Vec<Hold> = supports()
            .iter()
            .enumerate()
            .map(|(i, s)| hold(&line, *s, i, 0.0))
            .collect();
        for w in holds.windows(2) {
            for k in 0..=10 {
                let t = f64::from(k) / 10.0;
                let wire = w[0].contact + (w[1].contact - w[0].contact) * t;
                let place = line.at(w[0].s + (w[1].s - w[0].s) * t);
                let off = (wire - place.at).dot(place.right) - lean(place.roll);
                assert!(off.abs() < 0.42, "at {}: {off}", w[0].s);
                let up = wire.y - place.at.y;
                assert!((up - CONTACT).abs() < 0.12, "at {}: {up}", w[0].s);
            }
        }
    }

    #[test]
    fn the_second_track_leaves_where_the_turnouts_are() {
        assert_eq!(second(90.0), 0.0);
        assert!((second(133.231) + 1.846).abs() < 0.01);
        assert_eq!(second(300.0), -SPACING);
        assert_eq!(second(710.0), 0.0);
        assert_eq!(second(3400.0), SPACING);
        assert!((second(3700.0 - 78.224) - SPACING).abs() < 1e-6);
    }
}
