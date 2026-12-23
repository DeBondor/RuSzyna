// SPDX-License-Identifier: MPL-2.0
//! Makes the maps of real sceneries, one after another, and looks at them at every scale. Run with
//! `cargo test --release -p rsz-map --test installation -- --ignored --nocapture --test-threads 1`.
//! `RSZ_SCENERY` names the sceneries, with commas between them. The ground is only read with
//! `RSZ_GROUND=1`: with it the platforms made of triangles are found.

use std::path::PathBuf;
use std::time::Instant;

use rsz_core::glam::DVec2;
use rsz_map::{Aspect, DrawOptions, Found, Shape, View, plan, route_place};
use rsz_net::roles::Role;

#[path = "../examples/map_png/world.rs"]
mod world;

use world::World;

const USUAL: &str = "td.scn,zwierzyniec_sm42.scn,l053_poranek.scn,calkowo_v2_cementa.scn,baltyk_skm1.scn,Galicja_poludnie.scn";
const SIZE: [f32; 2] = [1280.0, 800.0];

fn check(shapes: &[Shape]) {
    for shape in shapes {
        let sound = match shape {
            Shape::Line { points, .. } | Shape::Area { points, .. } => {
                points.iter().flatten().all(|part| part.is_finite())
            }
            Shape::Text { at, size, .. } => at.iter().all(|part| part.is_finite()) && *size > 0.0,
        };
        assert!(sound, "{shape:?}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn maps_of_real_sceneries() {
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let files = world::files(&folder).expect("the installation can be read");
    let names = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| USUAL.to_owned());
    let ground = std::env::var_os("RSZ_GROUND").is_some();
    for name in names.split(',') {
        let world = World::read(&files, name, ground).expect("the scenery is there");
        look_at(name, &world);
    }
}

fn look_at(name: &str, world: &World) {
    let (map, live) = (&world.map, world.live());
    println!("{name}: {}", world.summary());
    let clock = Instant::now();
    let marks = live.marks();
    println!("  marks {:.2?}", clock.elapsed());
    let bounds = map.bounds();
    let centre = map
        .stations()
        .iter()
        .max_by_key(|station| station.stops.len())
        .map_or(bounds.middle(), |station| plan(station.middle()));
    for scale in [0.2, 1.0, 5.0, 25.0, 125.0] {
        let clock = Instant::now();
        let shapes = map.draw(
            &View::new(centre, scale, SIZE),
            &live,
            &marks,
            &DrawOptions::default(),
        );
        println!(
            "  {scale} m a pixel: {} shapes in {:.2?}",
            shapes.len(),
            clock.elapsed()
        );
        check(&shapes);
    }

    // every signal says what it shows, and is found where it is with orders a dispatcher may give
    let known = map
        .signals()
        .iter()
        .filter(|signal| live.aspect(signal) != Aspect::Unknown)
        .count();
    let read = map
        .signals()
        .iter()
        .filter(|signal| !signal.places.is_empty())
        .count();
    let worked = map
        .signals()
        .iter()
        .filter(|signal| !signal.events.is_empty())
        .count();
    let shown = map.signals().iter().flat_map(|signal| &signal.events);
    let told = shown.clone().filter(|event| event.shows.is_some()).count();
    println!(
        "  {} signals: {known} with an aspect, {read} read from a track, {worked} with orders; {told} of {} orders tell what they set",
        map.signals().len(),
        shown.count(),
    );
    let stands = map
        .signals()
        .iter()
        .filter(|signal| signal.stands.is_some())
        .count();
    println!("  {stands} which no track reads stand at one");
    let clock = Instant::now();
    let mut asked = 0;
    for signal in map
        .signals()
        .iter()
        .step_by(map.signals().len().div_ceil(2000).max(1))
    {
        let found: Vec<Found> = map.under(plan(signal.position), 5.0, &live);
        let orders = found.iter().flat_map(|found| &found.orders);
        assert!(
            orders
                .clone()
                .all(|order| order.is_allowed(Role::Dispatcher.permissions()))
        );
        assert!(
            orders
                .clone()
                .all(|order| !order.is_allowed(Role::Driver.permissions()))
        );
        assert!(found.iter().any(|found| found.away < 1e-6));
        asked += 1;
    }
    println!("  {asked} times what is under a point: {:.2?}", clock.elapsed());

    let clock = Instant::now();
    let (mut standing, mut sure, mut drawn, mut widest, mut most) = (0, 0, 0, 0.0_f32, 0.0_f32);
    for (at, station) in map.stations().iter().enumerate() {
        assert_eq!(
            map.find_stations(&station.caption).next().map(|found| &found.key),
            Some(&station.key)
        );
        if let Some(place) = station.standing {
            standing += 1;
            sure += usize::from(place.sure);
            assert!((place.facing.length() - 1.0).abs() < 1e-6 && place.feet.is_finite());
        }
        if let Some(schematic) = map.schematic(&world.network, at) {
            drawn += 1;
            widest = widest.max(schematic.columns);
            most = most.max(schematic.levels[1] - schematic.levels[0]);
            for size in [[360.0, 120.0], [1400.0, 420.0]] {
                check(&schematic.draw(map, &live, &marks, size));
            }
        }
    }
    println!(
        "  {} stations, {standing} with a place to stand, {sure} on a platform which is there; {drawn} schematic views in {:.2?}, up to {widest:.0} columns and {most} levels",
        map.stations().len(),
        clock.elapsed(),
    );

    let clock = Instant::now();
    let (mut strips, mut things) = (0, 0);
    for (driver, own) in &world.trains {
        let vehicle = &world.vehicles[driver.index()];
        let Some(place) = route_place(&world.network, vehicle.position, vehicle.front, 5.0) else {
            continue;
        };
        let strip = map.strip(&live, place, 10_000.0, own);
        assert!(
            strip
                .items
                .iter()
                .all(|item| (0.0..=strip.length + 1e-6).contains(&item.at))
        );
        assert!(strip.items.is_sorted_by(|a, b| a.at <= b.at));
        check(&strip.draw(map, [1200.0, 160.0], rsz_map::Language::Polish));
        strips += 1;
        things += strip.items.len();
    }
    println!(
        "  {strips} strips of trains with {things} things in {:.2?}",
        clock.elapsed()
    );
    println!(
        "  {} posts, {} platforms, {} switches",
        map.posts().len(),
        map.platforms().len(),
        map.switches().len()
    );
    assert!(map.under(DVec2::splat(9e6), 10.0, &live).is_empty());
}
