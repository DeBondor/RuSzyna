// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp (fetch_track_rail_profile), world/RailProfile.cpp
//! The shapes of rails from the files of an installation, `models/tory/railprofile_<name>.txt`. Where such a file has one of the rails
//! made here, that one is taken, for it has rounder edges.

use std::collections::HashMap;

use rsz_scenery::Name;

use super::shape::{RailMeasures, RailShape};
use crate::mesh::RailProfile;

/// Finds the profile of a name. For tracks without one it is asked for `default`.
pub type FindProfile<'a> = dyn Fn(&str) -> Option<RailProfile> + 'a;

/// How far a rail of a file may be off one made here and still be taken for it, metres.
const SAME: f64 = 0.003;

/// The shapes of the rails of some tracks, each once.
pub(super) struct Shapes<'a> {
    find: &'a FindProfile<'a>,
    by_measures: Vec<(RailMeasures, usize)>,
    by_name: HashMap<Option<Name>, usize>,
    pub made: Vec<RailShape>,
}

impl<'a> Shapes<'a> {
    pub fn new(find: &'a FindProfile<'a>) -> Self {
        Self {
            find,
            by_measures: Vec::new(),
            by_name: HashMap::new(),
            made: Vec::new(),
        }
    }

    /// The number of the shape of some measures.
    pub fn measured(&mut self, measures: RailMeasures) -> usize {
        if let Some((_, index)) = self.by_measures.iter().find(|(known, _)| *known == measures) {
            return *index;
        }
        self.made.push(RailShape::new(&measures));
        self.by_measures.push((measures, self.made.len() - 1));
        self.made.len() - 1
    }

    /// The number of the shape of a profile a scenery names: that of the file, else one by the weight in the name.
    pub fn named(&mut self, name: Option<&Name>) -> usize {
        if let Some(index) = self.by_name.get(&name.cloned()) {
            return *index;
        }
        let file = (self.find)(name.map_or("default", |name| name));
        let index = match file.and_then(|file| RailShape::of_file(&file)) {
            Some(shape) => {
                let built = [
                    RailMeasures::named(name.map(|name| &**name)),
                    RailMeasures::E60,
                    RailMeasures::E49,
                    RailMeasures::LIGHT,
                    RailMeasures::R65,
                ];
                let same = built
                    .into_iter()
                    .find(|built| RailShape::new(built).size.is_near(&shape.size, SAME));
                match same {
                    Some(same) => self.measured(same),
                    None => {
                        self.made.push(shape);
                        self.made.len() - 1
                    }
                }
            }
            None => self.measured(RailMeasures::named(name.map(|name| &**name))),
        };
        self.by_name.insert(name.cloned(), index);
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::shape::Fineness;

    /// Half an outline as a file has it: x out from the gauge face, y from the top.
    fn file(points: &[[f32; 4]]) -> RailProfile {
        let line = |[x, y, nx, ny]: &[f32; 4]| format!("{{{{{x}, {y}}}, {{{nx}, {ny}}}, {{0.5}}}},\n");
        let rail: String = points.iter().map(line).collect();
        RailProfile::parse(&format!("// made up\n{{\n{rail}}}\n{{\n{rail}}}")).expect("a profile")
    }

    /// A low rail with a wide head, like none made here.
    const BLOCK: [[f32; 4]; 10] = [
        [0.110, -0.120, 1.0, 0.0],
        [0.110, -0.110, 0.7, 0.7],
        [0.055, -0.100, 0.7, 0.7],
        [0.055, -0.040, 0.7, -0.7],
        [0.090, -0.035, 0.7, -0.7],
        [0.090, 0.000, 0.0, 1.0],
        [0.000, 0.000, 0.0, 1.0],
        [0.000, -0.035, -0.7, -0.7],
        [0.035, -0.040, -0.7, -0.7],
        [0.035, -0.120, -1.0, 0.0],
    ];

    /// The groove on the inner side of the head, with a lip behind it.
    const GROOVED: [[f32; 4]; 12] = [
        [0.097, -0.180, 1.0, 0.0],
        [0.014, -0.164, 0.7, 0.7],
        [0.014, -0.042, 0.7, -0.7],
        [0.047, -0.032, 0.7, -0.7],
        [0.043, -0.001, 0.0, 1.0],
        [0.001, -0.001, 0.0, 1.0],
        [-0.014, -0.043, -0.7, 0.7],
        [-0.038, -0.043, 0.7, 0.7],
        [-0.045, -0.005, 0.0, 1.0],
        [-0.066, -0.010, -0.7, 0.7],
        [0.000, -0.071, -0.7, -0.7],
        [-0.083, -0.180, -1.0, 0.0],
    ];

    #[test]
    fn a_rail_of_a_file_is_that_of_the_file() {
        let find = |name: &str| (name == "block").then(|| file(&BLOCK));
        let mut shapes = Shapes::new(&find);
        let index = shapes.named(Some(&"block".into()));
        let shape = &shapes.made[index];
        assert!((shape.size.height - 0.12).abs() < 1e-6);
        assert!((shape.size.head - 0.09).abs() < 1e-6 && (shape.size.web - 0.045).abs() < 1e-6);
        let outline = shape.outline(Fineness::Fine, false);
        assert_eq!(outline.len(), BLOCK.len());
        assert!(outline.iter().any(|point| point.worn > 0.9));
        assert!(outline.iter().all(|point| point.y > -0.01 || point.worn == 0.0));
        // more points where the polish of the wheels has edges, fewer from farther
        assert!(shape.outline(Fineness::Fine, true).len() > outline.len());
        assert!(shape.outline(Fineness::Coarse, false).len() <= outline.len());
        // each once
        assert_eq!(shapes.named(Some(&"block".into())), index);
        // one which isn't there goes by its name
        let index = shapes.named(Some(&"s60".into()));
        assert_eq!(shapes.made[index].size, RailShape::new(&RailMeasures::E60).size);
    }

    #[test]
    fn a_groove_stays_a_groove() {
        let shape = RailShape::of_file(&file(&GROOVED)).expect("a rail");
        for fineness in [Fineness::Fine, Fineness::Medium, Fineness::Coarse] {
            let outline = shape.outline(fineness, false);
            let deep = |x: std::ops::Range<f64>| {
                (outline.iter().filter(|point| x.contains(&point.x))).any(|point| point.y < -0.04)
            };
            assert!(deep(-0.04..-0.01), "{fineness:?}");
        }
        // the wheels don't roll on the lip
        let outline = shape.outline(Fineness::Fine, true);
        assert!(outline.iter().all(|point| point.x > -0.02 || point.worn == 0.0));
    }

    #[test]
    fn a_rail_made_here_is_taken_for_the_same_one_of_a_file() {
        let made = RailShape::new(&RailMeasures::E60);
        let points: Vec<[f32; 4]> = (made.outline(Fineness::Medium, false).iter())
            .map(|point| [point.x as f32, point.y as f32, point.nx as f32, point.ny as f32])
            .collect();
        let find = |_: &str| Some(file(&points));
        let mut shapes = Shapes::new(&find);
        let fine =
            |shapes: &Shapes<'_>, index: usize| shapes.made[index].outline(Fineness::Fine, false).len();
        let index = shapes.named(None);
        assert_eq!(fine(&shapes, index), made.outline(Fineness::Fine, false).len());
    }

    #[test]
    fn broken_files_make_no_rail() {
        let flat: Vec<[f32; 4]> = (0..6).map(|i| [0.01 * i as f32, 0.0, 0.0, 1.0]).collect();
        let far = BLOCK.map(|[x, y, nx, ny]| [100.0 * x, y, nx, ny]);
        let none = BLOCK.map(|[x, _, nx, ny]| [x, f32::NAN, nx, ny]);
        for points in [&flat[..], &far, &none, &BLOCK[..2]] {
            assert!(RailShape::of_file(&file(points)).is_none(), "{points:?}");
        }
    }

    proptest::proptest! {
        #[test]
        fn any_file_makes_a_rail_or_none(points in proptest::collection::vec(proptest::array::uniform4(-0.3_f32..0.3), 1..40)) {
            if let Some(shape) = RailShape::of_file(&file(&points)) {
                proptest::prop_assert!(shape.size.height.is_finite() && shape.size.web.is_finite());
                for fineness in [Fineness::Fine, Fineness::Medium, Fineness::Coarse] {
                    let sound = shape.outline(fineness, true).iter().all(|p| p.x.is_finite() && p.nx.hypot(p.ny) > 0.5);
                    proptest::prop_assert!(sound);
                }
            }
        }
    }
}
