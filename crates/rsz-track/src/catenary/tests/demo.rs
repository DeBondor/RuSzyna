// SPDX-License-Identifier: MPL-2.0
//! A line made up for the tests: two tracks along `z`, poles outside of them every 60 m, a chain for every 1200 m of each track which
//! overlaps the next one, weights at both ends, a middle anchor, and a common earthing.
use std::fmt::Write;

/// Supports from the beginning of a chain to that of the next one, and those they have in common.
const STEP: usize = 18;
const COMMON: usize = 3;
/// Metres between the supports.
const SPAN: f64 = 60.0;

/// How it is made.
pub struct Demo {
    /// Metres.
    pub length: f64,
    /// The type of the line.
    pub kind: &'static str,
    /// The type of the poles.
    pub pole: &'static str,
    /// 0 new, 2 worn, 1 tarnished.
    pub state: i32,
}

impl Demo {
    /// The text of its catenary file.
    pub fn text(&self) -> String {
        let mut out = String::from("skin demo\n");
        let chains = ((self.length / SPAN) as usize / STEP).max(1);
        for (track, (x, side)) in [(0.0, -1.0), (4.0, 1.0)].into_iter().enumerate() {
            for chain in 0..chains {
                self.chain(&mut out, track, x, side, chain, chains);
            }
            let last = chains * STEP + COMMON - 1;
            let _ = writeln!(
                out,
                "node 1000 0 e{track} earthing wires worn from p{track}_0_0 to p{track}_{}_{last} start anchor end anchor endearthing",
                chains - 1
            );
        }
        for station in 0..=(self.length / 20_000.0) as usize {
            let z = 20_000.0 * station as f64;
            let _ = writeln!(
                out,
                "node -1 0 pt{station} substation at 12 0 {z} outlet a disconnector o{station}_0 trip 4000 outlet b disconnector o{station}_1 trip 4000 endsubstation"
            );
            for track in 0..2 {
                let (chain, support) = self.nearest(z, chains);
                let _ = writeln!(
                    out,
                    "node -1 0 o{station}_{track} disconnector state closed from t{track}_{chain} p{track}_{chain}_{support} to cable - card 0655 enddisconnector"
                );
            }
        }
        out
    }

    fn nearest(&self, z: f64, chains: usize) -> (usize, usize) {
        let support = ((z / SPAN) as usize).min(chains * STEP);
        let chain = (support / STEP).min(chains - 1);
        (chain, support.max(1))
    }

    fn chain(&self, out: &mut String, track: usize, x: f64, side: f64, chain: usize, chains: usize) {
        let first = chain * STEP;
        let last = first + STEP + COMMON - 1;
        let pole = x + 2.75 * side;
        let mut names = String::new();
        for support in first..=last {
            let z = support as f64 * SPAN;
            let _ = write!(names, "p{track}_{chain}_{support} ");
            // in the overlap each chain has its bracket at the pole, one before and one behind it, and the one which goes to its
            // anchor is higher
            let opens = chain > 0 && support < first + COMMON;
            let closes = chain + 1 < chains && support + COMMON > last;
            let shift = if opens {
                0.2
            } else if closes {
                -0.2
            } else {
                0.0
            };
            let ends = (opens && support == first) || (closes && support == last);
            let raised = if ends { 0.5 } else { 0.0 };
            let zigzag = if opens || closes {
                0.0
            } else {
                [0.2, -0.2][support % 2]
            };
            // to the pole or away from it
            let card = if zigzag * side > 0.0 || side * shift > 0.0 {
                1113
            } else {
                1124
            };
            let along = z + 2.0 * shift;
            let _ = write!(
                out,
                "node 1500 0 p{track}_{chain}_{support} suspension scheme {card} 1 at {:.3} {:.3} {along:.3} pole {} {pole} 0 {z}",
                x + zigzag + shift,
                5.6 + raised,
                self.pole,
            );
            if shift != 0.0 {
                let _ = write!(out, " spread {pole} 0 {along:.3}");
            }
            out.push_str(if opens {
                " shared_pole endsuspension\n"
            } else {
                " endsuspension\n"
            });
        }
        for (end, support) in [("a", first.checked_sub(1)), ("b", Some(last + 1))] {
            let z = support.map_or(-SPAN, |support| support as f64 * SPAN);
            let toward = if end == "a" { first } else { last } as f64 * SPAN;
            let _ = writeln!(
                out,
                "node 1500 0 {end}{track}_{chain} anchor device 0461 network {} pole {} {pole} 0 {z} toward {x} 5.6 {toward} color {} guy {} 6.5 0 35 0 0 endanchor",
                self.kind,
                self.pole,
                if track == 0 { "zolty" } else { "szary" },
                if end == "a" { 270 } else { 90 },
            );
        }
        let _ = writeln!(
            out,
            "node -1 0 t{track}_{chain} chain power pt{} voltage 3000 current 2500 state {} type {} anchor_start a{track}_{chain} anchor_end b{track}_{chain} middle p{track}_{chain}_{} suspensions {names} endchain",
            (first as f64 * SPAN / 20_000.0) as usize,
            self.state,
            self.kind,
            first + 10,
        );
    }
}
