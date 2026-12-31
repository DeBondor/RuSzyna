// SPDX-License-Identifier: MPL-2.0
use rsz_core::glam::{DVec3, Vec2, Vec3, Vec4};
use rsz_text::{Diagnostics, MemoryFiles};

use super::scene::{build, supports, whole_line};
use crate::catenary::dust::{Dust, FILE};

fn read(text: &str) -> (Dust, Vec<String>) {
    let mut files = MemoryFiles::default();
    files.insert(FILE, text);
    let diagnostics = Diagnostics::default();
    let dust = Dust::read(&files, &diagnostics);
    let told = diagnostics.list().iter().map(ToString::to_string).collect();
    (dust, told)
}

/// `dust_amount` and `snow_amount` of `shaders/vk14/dust.glsl`, compiled as C++ with the settings as usual.
#[test]
fn the_amounts_are_those_of_the_shader() {
    let dust = Dust::default();
    // place, normal, rails, `param_dust`, distance, bend; dust, snow
    #[rustfmt::skip]
    let points = [
        ([12.3, 0.4, 45.6], [0.0, 1.0, 0.0], Some(0.0), 0.0, 10.0, 0.0, 0.711_574, 1.0),
        ([12.3, 1.7, 45.6], [1.0, 0.0, 0.0], Some(0.0), 0.0, 10.0, 0.0, 0.187_777, 0.016_715),
        ([-812.25, 6.1, 2431.9], [0.6, 0.8, 0.0], Some(0.2), 0.0, 30.0, 0.0, 0.229_977, 1.0),
        ([5000.7, 3.3, -77.1], [0.0, -1.0, 0.0], Some(0.5), 0.0, 120.0, 0.0, 0.028_492, 0.0),
        ([300.1, 8.9, 900.4], [0.0, 0.0, 1.0], Some(1.0), 0.5, 200.0, 20.0, 0.111_730, 0.0),
        ([33.3, 2.2, 44.4], [0.0, 1.0, 0.0], None, 0.8, 5.0, 0.0, 0.347_607, 0.8),
        ([33.3, 2.2, 44.4], [0.0, 1.0, 0.0], None, 0.0, 5.0, 0.0, 0.0, 0.0),
        ([71.9, 5.8, -1204.5], [-0.5, 0.5, 0.7], Some(0.0), 0.0, 60.0, 12.0, 0.474_473, 0.163_176),
    ];
    for (at, normal, rail, scale, range, bend, wanted, snowy) in points {
        let (at, normal) = (DVec3::from(at), Vec3::from(normal));
        let amount = dust.amount(at, normal, rail, scale, range);
        assert!((amount - wanted).abs() < 2e-4, "{at}: {amount}, not {wanted}");
        let snow = dust.snow(at, normal, rail, scale, range, bend);
        assert!((snow - snowy).abs() < 1e-3, "{at}: snow {snow}, not {snowy}");
    }
    assert_eq!(dust.amount(DVec3::Y, Vec3::Y, Some(0.0), -1.0, 5.0), 0.0);
}

#[test]
fn the_file_says_what_is_to_be_otherwise() {
    let (dust, told) = read(
        "// dust\nstrength 0.5 // half\ncolor #6B4A36\nsnow_color 1 0.5 2\nprofile 0 1 2 0.5\n\nsnow_region 10\n",
    );
    assert_eq!(told, [""; 0]);
    assert_eq!((dust.strength, dust.side), (0.5, 0.45));
    // the usual colour is that one made linear
    assert!(
        dust.colour.distance(Dust::default().colour) < 1e-3,
        "{}",
        dust.colour
    );
    assert_eq!((dust.snow_colour.x, dust.snow_colour.z), (1.0, 1.0));
    assert!((dust.snow_colour.y - 0.217_6).abs() < 1e-3);
    assert_eq!(dust.profile[1..], [Vec2::new(2.0, 0.5); 7]);
    assert_eq!(
        [-1.0, 1.0, 9.0].map(|height| dust.at_height(height)),
        [1.0, 0.75, 0.5]
    );

    let (dust, told) =
        read("streng 1\nside\nbottom x\ncolor #12\nprofile 0 1\nprofile 2 1 1 1\nprofile 0 1 2\ngloss nan\n");
    assert_eq!(told.len(), 8, "{told:?}");
    assert!(told[0].contains(FILE), "{told:?}");
    assert_eq!(dust, Dust::default());
    assert_eq!(
        Dust::read(&MemoryFiles::default(), &Diagnostics::default()),
        Dust::default()
    );
}

#[test]
fn what_a_frame_is_drawn_with() {
    let dust = Dust::default();
    let frame = dust.frame(DVec3::new(-1.0, 5.0, 4100.0), false);
    assert_eq!(frame.origin, Vec4::new(4095.0, 5.0, 4.0, 1.0));
    assert_eq!(frame.colour, Vec4::new(0.148, 0.066, 0.033, 1.0));
    assert_eq!(frame.params, Vec4::new(0.45, 0.08, 0.7, 2.0));
    assert_eq!(frame.params2, Vec4::new(0.6, 0.9, 0.8, 0.0));
    assert_eq!(frame.profile[2], Vec4::new(4.0, 0.3, 5.5, 0.5));
    assert_eq!(frame.snow_colour.w, 0.0, "no winter, or nobody wants it");
    assert_eq!(dust.frame(DVec3::ZERO, true).snow_colour.w, 1.0);
    // without dust the snow is still laid
    let (clean, _) = read("strength 0\nsnow_region 10");
    assert_eq!(clean.frame(DVec3::ZERO, false).origin.w, 0.0);
    let frame = clean.frame(DVec3::ZERO, true);
    assert_eq!((frame.origin.w, frame.snow_params2.w), (1.0, 50.0));
}

#[test]
fn every_part_knows_the_rails_of_its_pole() {
    let mut text = whole_line(9);
    // a second track, 0.6 m higher
    let mut other = String::new();
    supports(&mut other, "t", 4, 30.0, 0.0);
    text += &other
        .replace(" 0 ", " 0.6 ")
        .replace("node -1 0.6 ", "node -1 0 ");
    text += "node 500 0 g gantry beam E124 mast 3033-2 -4 0 90 mast 3033-2 9 0.2 90 endgantry
        node 500 0 h suspension scheme 1241 3 at -1 5.6 90 pole 4840-5 1.5 7.4 90 endsuspension";
    let (line, _) = build(&text, 10.0);
    let poles = line.poles();
    let rails = line.dust_rails(&poles);
    assert_eq!(rails.poles.len(), poles.instances.len());
    for (instance, rail) in poles.instances.iter().zip(&rails.poles) {
        // the drop hangs at 7.4 m, its rails are between the legs of the portal
        let wanted = if instance.at.y > 5.0 { 0.1 } else { instance.at.y };
        assert!(
            rail.is_some_and(|rail| (rail - wanted).abs() < 1e-9),
            "{instance:?}: {rail:?}"
        );
    }
    assert!(rails.poles.contains(&Some(0.6)), "the second track is higher");
    // each leg has its own, and the beam that of the leg it starts at
    assert_eq!(rails.gantries, [[Some(0.0), Some(0.2), Some(0.0)]]);
    assert_eq!(rails.brackets.len(), line.suspensions.len());
    assert_eq!((rails.brackets[0], rails.brackets[9]), (Some(0.0), Some(0.6)));
    assert_eq!(rails.brackets.last(), Some(&Some(0.1)));
    assert_eq!(rails.anchors, [Some(0.0); 2]);
    // over the middle of a span there is no pole, at both of its ends there is one
    assert_eq!(rails.spans[1], [Some(0.0); 2]);
}
