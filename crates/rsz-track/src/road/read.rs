// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.cpp
//! Reads a piece of a road:
//!
//! ```text
//! node <max> <min> <name> road <axis, as the path of a track> [<property> <values>]... endroad
//! ```
//!
//! Of the lanes: `lanes <along> <against>`, `lanesto <along> <against>` at the end of the axis, `width`, `velocity`, `taper <start>
//! <end>`, `lane <lane> width|velocity <value>`, `change <lane> <lane> both|none|ab|ba`, `friction`, `environment`, `weight`,
//! `roundabout`. Of the look: `surface`, `surfacetype`, `texlength`, `texangle`, `side`, `kerb`, `kerbs`, `slope`, `markings`,
//! `median`, `medianround`, `bank`, `bankmaterial`, `rough`, `barrier`, `busbay`, `bridge`.

use rsz_core::glam::DVec3;
use rsz_scenery::Surroundings;

use super::barrier::Barrier;
use super::bridge::Bridge;
use super::busbay::BusBay;
use super::definition::{
    Bank, LaneChange, Markings, MedianKind, RoadDefinition, Side, SideKind, SurfaceType,
};
use crate::num::clamp;
use crate::words::{Words, shown};

/// What the paths of the lanes can run through.
pub(super) fn surroundings(words: &mut Words<'_>) -> Surroundings {
    let name = words.word("the environment");
    match name.as_str() {
        "flat" => Surroundings::Flat,
        "mountains" | "mountain" => Surroundings::Mountains,
        "canyon" => Surroundings::Canyon,
        "tunnel" => Surroundings::Tunnel,
        "bridge" => Surroundings::Bridge,
        "bank" => Surroundings::Bank,
        _ => {
            words.problem(format!("unknown environment \"{}\", flat is taken", shown(&name)));
            Surroundings::Flat
        }
    }
}

/// Which of the two sides a property is for.
fn sides(words: &mut Words<'_>, of: &str) -> [bool; 2] {
    let place = words.word("a side");
    match place.as_str() {
        "left" => [true, false],
        "right" => [false, true],
        "both" => [true, true],
        _ => {
            words.problem(format!(
                "expected left, right or both for {of}, found \"{}\"",
                shown(&place)
            ));
            [false; 2]
        }
    }
}

/// `<none|shoulder|sidewalk> <width> <material>`.
pub(super) fn side(words: &mut Words<'_>) -> Side {
    let kind = words.word("a kind of a side");
    let kind = match kind.as_str() {
        "shoulder" => SideKind::Shoulder,
        "sidewalk" => SideKind::Sidewalk,
        "none" => SideKind::None,
        _ => {
            words.problem(format!(
                "expected none, shoulder or sidewalk for a side, found \"{}\"",
                shown(&kind)
            ));
            SideKind::None
        }
    };
    Side {
        kind,
        width: words.float("the width of a side"),
        material: words.file("the material of a side"),
    }
}

pub(super) fn markings(words: &mut Words<'_>) -> Markings {
    let colour = words.word("the colour of the markings");
    Markings::named(&colour).unwrap_or_else(|| {
        words.problem(format!(
            "expected white, orange or none for the markings, found \"{}\"",
            shown(&colour)
        ));
        Markings::None
    })
}

pub(super) fn median(words: &mut Words<'_>) -> MedianKind {
    let kind = words.word("a kind of a median");
    MedianKind::named(&kind).unwrap_or_else(|| {
        words.problem(format!(
            "expected gap, painted or island for a median, found \"{}\"",
            shown(&kind)
        ));
        MedianKind::Painted
    })
}

/// `<width at the start> <drop at the start> <width at the end> <drop at the end>`.
pub(super) fn bank(words: &mut Words<'_>) -> Bank {
    let [first, first_drop, last, last_drop] = [(); 4].map(|()| words.float("a bank"));
    Bank {
        width: [first, last],
        drop: [first_drop, last_drop],
    }
}

/// What is said of single lanes can come before how many there are, so it waits until everything is read.
#[derive(Default)]
struct Later {
    lanes: Vec<(String, String, f32)>,
    changes: Vec<[String; 3]>,
    end: Option<[i32; 2]>,
}

impl RoadDefinition {
    /// Reads what an entry has between `road` and `endroad`, in the world moved by `offset`. The second value says what couldn't be
    /// read; the rest is read anyway.
    pub fn read(words: &[String], offset: DVec3) -> (Self, Vec<String>) {
        let mut words = Words::new(words);
        let road = Self::read_words(&mut words, offset);
        (road, words.finish())
    }

    pub(crate) fn read_words(words: &mut Words<'_>, offset: DVec3) -> Self {
        let mut road = Self {
            axis: words.stretch(offset),
            ..Self::default()
        };
        let mut later = Later::default();
        while let Some(property) = words.next() {
            road.take(&property, words, &mut later);
        }
        road.finish(words, later);
        road
    }

    fn take(&mut self, property: &str, words: &mut Words<'_>, later: &mut Later) {
        match property {
            "lanes" => [self.forward, self.backward] = [(); 2].map(|()| words.whole("the number of lanes")),
            "lanesto" => later.end = Some([(); 2].map(|()| words.whole("the number of lanes"))),
            "width" => self.lane_width = words.float("the width of a lane"),
            "velocity" => self.velocity = words.float("the speed limit"),
            "taper" => self.taper = words.pair("the taper"),
            "lane" => later.lanes.push((
                words.word("the name of a lane"),
                words.word("a property of a lane"),
                words.float("a property of a lane"),
            )),
            "change" => {
                let words = [
                    "the name of a lane",
                    "the name of a lane",
                    "how lanes may be changed",
                ]
                .map(|what| words.word(what));
                later.changes.push(words);
            }
            "surface" => self.surface = words.file("the material of the surface"),
            "surfacetype" => {
                let name = words.word("the type of the surface");
                match SurfaceType::named(&name) {
                    Some(surface) => self.surface_type = surface,
                    None => words.problem(format!(
                        "expected paved or dirt for the surface, found \"{}\"",
                        shown(&name)
                    )),
                }
            }
            "texlength" => self.texture_length = words.float("the length of the texture"),
            "texangle" => self.texture_angle = Some(words.float("the angle of the texture")),
            "side" => {
                let on = sides(words, "a side");
                let side = side(words);
                for (own, _) in self.sides.iter_mut().zip(on).filter(|(_, on)| *on) {
                    own.clone_from(&side);
                }
            }
            "kerb" => self.kerb_height = words.float("the height of the kerb"),
            "slope" => self.slope = words.pair("the slope"),
            "markings" => self.markings = markings(words),
            "friction" => self.friction = words.float("the friction"),
            "environment" => self.surroundings = surroundings(words),
            "weight" => self.weight = words.float("the weight"),
            "median" => {
                self.median.kind = median(words);
                self.median.width = words.pair("the width of the median");
                self.median.material = words.file("the material of the median");
            }
            "medianround" => self.median.round = words.pair("the ends of the median"),
            "kerbs" => {
                self.kerbs = sides(words, "the kerbs");
                self.kerb_width = words.float("the width of the kerbs");
                self.kerb_material = words.file("the material of the kerbs");
            }
            "bank" => {
                let on = sides(words, "a bank");
                let bank = bank(words);
                for (own, _) in self.banks.iter_mut().zip(on).filter(|(_, on)| *on) {
                    *own = Some(bank);
                }
            }
            "bankmaterial" => self.bank_material = words.file("the material of the banks"),
            "roundabout" => self.roundabout = true,
            "rough" => {
                let [rough, wave] = words.pair("how rough it is");
                self.rough = clamp(rough, 0.0, 0.25);
                self.rough_wave = wave.max(0.5);
            }
            "barrier" => {
                let text = words.word("a barrier");
                match Barrier::parse(&text) {
                    Some(mut barrier) => {
                        barrier.material = barrier.material.replace('\\', "/");
                        self.barriers.push(barrier);
                    }
                    None => words.problem(format!("\"{}\" isn't a barrier, it is left out", shown(&text))),
                }
            }
            "busbay" => {
                let text = words.word("a bus bay");
                match BusBay::parse(&text) {
                    Some(bay) => self.busbays.push(bay),
                    None => words.problem(format!("\"{}\" isn't a bus bay, it is left out", shown(&text))),
                }
            }
            "bridge" => {
                let text = words.word("a bridge");
                match Bridge::parse(&text) {
                    Some(mut bridge) => {
                        bridge.material = bridge.material.replace('\\', "/");
                        self.bridges.push(bridge);
                    }
                    None => words.problem(format!("\"{}\" isn't a bridge, it is left out", shown(&text))),
                }
            }
            _ => words.problem(format!("unknown property \"{}\"", shown(property))),
        }
    }

    fn finish(&mut self, words: &mut Words<'_>, later: Later) {
        if i64::from(self.forward) + i64::from(self.backward) <= 0 {
            words.problem("there are no lanes, a single one is taken");
        }
        if let Some(end) = later.end {
            if i64::from(end[0].max(0)) + i64::from(end[1].max(0)) <= 0 {
                words.problem("there are no lanes at the end, a single one is taken");
            }
            self.set_lanes([self.forward, self.backward], end);
            for along in [true, false] {
                // the traffic along the axis comes onto the piece at its start, that against it at its end
                let ends = if along { [0, 1] } else { [1, 0] };
                let [arriving, leaving] = ends.map(|end| self.lanes_at(end, along));
                if arriving > 0 && leaving - arriving > 2 {
                    words.problem(
                        "it gains more than two lanes at once: those past the second can't be got onto",
                    );
                }
                if arriving > 0 && leaving == 0 {
                    words.problem("it has lanes which lead nowhere, as their direction ends within it");
                }
            }
        }
        self.normalize();
        for (name, property, value) in later.lanes {
            let Some(lane) = self.lane_named(&name).and_then(|lane| self.lanes.get_mut(lane)) else {
                words.problem(format!("there is no lane \"{}\"", shown(&name)));
                continue;
            };
            match property.as_str() {
                "width" => lane.width = value.max(1.0),
                "velocity" => lane.velocity = value,
                _ => words.problem(format!(
                    "expected width or velocity of a lane, found \"{}\"",
                    shown(&property)
                )),
            }
        }
        for [first, second, mode] in later.changes {
            let lanes = [&first, &second].map(|name| self.lane_named(name));
            let [Some(one), Some(other)] = lanes else {
                words.problem(format!(
                    "there are no lanes \"{}\" and \"{}\"",
                    shown(&first),
                    shown(&second)
                ));
                continue;
            };
            if one.abs_diff(other) != 1 {
                words.problem(format!("lanes \"{first}\" and \"{second}\" aren't neighbours"));
                continue;
            }
            // kept for the pair from left to right
            let (to_right, to_left) = (one < other, one > other);
            let change = match mode.as_str() {
                "both" => LaneChange::BOTH,
                "none" => LaneChange::NONE,
                "ab" => LaneChange { to_right, to_left },
                "ba" => LaneChange {
                    to_right: to_left,
                    to_left: to_right,
                },
                _ => {
                    words.problem(format!(
                        "expected both, none, ab or ba for lanes, found \"{}\"",
                        shown(&mode)
                    ));
                    continue;
                }
            };
            if let Some(known) = self.changes.get_mut(one.min(other)) {
                *known = change;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::road::barrier::Ending;

    fn read(text: &str) -> (RoadDefinition, usize) {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let (road, problems) = RoadDefinition::read(&words, DVec3::new(100.0, 0.0, 0.0));
        (road, problems.len())
    }

    const AXIS: &str = "0 1 0 0 0 0 0 0 0 0 0 1 200 0 0";

    #[test]
    fn a_road_with_all_its_properties() {
        let (road, problems) = read(&format!(
            "{AXIS} lane f2 velocity 50 lanes 2 1 lanesto 1 1 width 3 velocity 90 taper 1 1.2 change f1 f2 ab lane b1 width 4 \
             surface Road\\Asphalt surfacetype dirt texlength 6 texangle 30 side left shoulder 1.5 grass side both sidewalk 2 slabs \
             kerb 0.1 slope 1 0.3 markings orange friction 0.7 environment bridge weight 50 median island 1 2 grass medianround 2 3 \
             kerbs right 0.2 stone bank left 1 0.5 2 1 bankmaterial earth roundabout rough 0.5 0.1 \
             barrier left:wbeam:1:0:-1:ramp:8:cap:4:none"
        ));
        assert_eq!(problems, 0);
        assert_eq!(
            (road.axis.start.x, road.axis.end),
            (100.0, DVec3::new(100.0, 1.0, 200.0))
        );
        assert_eq!(
            (road.forward, road.backward, road.missing),
            (2, 1, [[0, 0], [1, 0]])
        );
        let lanes: Vec<_> = road
            .lanes
            .iter()
            .map(|lane| (lane.width, lane.velocity))
            .collect();
        assert_eq!(lanes, [(4.0, 90.0), (3.0, 90.0), (3.0, 50.0)]);
        let one_way = LaneChange {
            to_right: true,
            to_left: false,
        };
        assert_eq!(road.changes, [LaneChange::NONE, one_way]);
        assert_eq!(
            (&*road.surface, road.surface_type),
            ("road/asphalt", SurfaceType::Dirt)
        );
        assert_eq!((road.texture_length, road.texture_angle), (6.0, Some(30.0)));
        assert!(
            road.sides
                .iter()
                .all(|side| side.kind == SideKind::Sidewalk && side.material == "slabs")
        );
        assert_eq!(
            (road.markings, road.surroundings),
            (Markings::Orange, Surroundings::Bridge)
        );
        assert_eq!(
            (road.median.kind, road.median.width, road.median.round),
            (MedianKind::Island, [1.0, 2.0], [2.0, 3.0])
        );
        assert_eq!(
            (road.kerbs, road.kerb_width, &*road.kerb_material),
            ([false, true], 0.2, "stone")
        );
        assert_eq!(
            road.banks[0],
            Some(Bank {
                width: [1.0, 2.0],
                drop: [0.5, 1.0]
            })
        );
        assert!(road.banks[1].is_none() && road.roundabout);
        assert_eq!((road.rough, road.rough_wave), (0.25, 0.5));
        assert_eq!(road.barriers[0].endings, [Ending::Ramp, Ending::Cap]);
    }

    #[test]
    fn what_can_not_be_read_is_told() {
        for (text, count) in [
            ("surfacetype cobbles", 1),
            ("lanes 0 0", 1),
            ("lanes 1 1 lanesto 4 0", 1),
            ("lanes 1 0 lanesto 0 1", 2),
            ("lane f9 width 3", 1),
            ("lane f1 colour 3", 1),
            ("change f1 b9 both", 1),
            ("lanes 3 0 change f1 f3 both", 1),
            ("change f1 b1 maybe", 1),
            ("side middle grass 1 x", 2),
            ("barrier right:rope", 1),
            ("busbay right:1:2", 1),
            ("bridge 1:20:arch:1:1:5:5:5:none:none", 1),
            ("environment moon", 1),
            ("banana", 1),
            ("width", 1),
        ] {
            let (road, problems) = read(&format!("{AXIS} {text}"));
            assert_eq!(problems, count, "{text}");
            assert!(!road.lanes.is_empty());
        }
        // the unknown type is taken as its value, and what follows is read
        let (road, _) = read(&format!("{AXIS} surfacetype cobbles texlength 7"));
        assert_eq!(
            (road.surface_type, road.texture_length),
            (SurfaceType::Paved, 7.0)
        );
    }

    proptest! {
        #[test]
        fn garbage_gives_a_road_with_lanes(words in prop::collection::vec(
            "(lanes|lanesto|lane|change|f1|b2|width|velocity|taper|median|gap|bank|both|barrier|busbay|bridge|rough|-?[0-9]{1,12}|1e300|nan|[a-z]{0,4})", 0..60,
        )) {
            let (road, _) = RoadDefinition::read(&words, DVec3::ZERO);
            prop_assert!(!road.lanes.is_empty() && road.changes.len() + 1 == road.lanes.len());
            for lane in 0..road.lanes.len() {
                let _ = road.lane_path(lane, true);
            }
            let _ = road.change_range();
        }
    }
}
