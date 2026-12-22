// SPDX-License-Identifier: MPL-2.0
use crate::coach::*;
use rsz_walk::vehicle::{Access, OpeningKind, Side};

#[test]
fn a_coach_is_understood() {
    let (w, report) = coach_model().build(&coach_hints(), "");
    if std::env::var_os("RSZ_PICTURE").is_some() {
        println!("{}\n{report:#?}\n{:#?}\n{:#?}", picture(&w), w.openings, w.ladders);
    }
    assert_eq!(w.access, Access::Interior);
    let doors = |side| {
        w.openings
            .iter()
            .filter(|o| o.kind == OpeningKind::Side(side))
            .count()
    };
    assert_eq!((doors(Side::Left), doors(Side::Right)), (2, 2));
    assert!(w.gangway(rsz_core::End::Front).is_some() && w.gangway(rsz_core::End::Rear).is_some());
    println!("{:?}", w.openings.iter().map(|o| (&o.name, o.center, o.width)).collect::<Vec<_>>());
    assert_eq!(report.passages, 1, "the shut wall at the rear gets a door");
    assert!(report.reachable > 0.98, "{report:?}");
    assert_eq!(w.seats.len(), 44, "two on each bench");
    for s in &w.seats {
        assert!(s.yaw.abs() < 1e-6 && (s.cushion - 0.45).abs() < 0.02, "{s:?}");
        assert!((s.exit - s.position).length() < 1.2 && s.exit != s.position, "{s:?}");
    }
    assert!(report.filled > 0.2 && report.barriers > 20.0, "{report:?}");
}
