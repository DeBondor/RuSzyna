// SPDX-License-Identifier: MPL-2.0
//! Draws the map of a scenery into pictures: all of it, a station, the route ahead of a train, and the schematic view.
//!
//! ```sh
//! cargo run --release -p rsz-map --example map_png -- <installation> <scenery.scn> <folder for the pictures> [station] [light] [ground] [small] [list]
//! ```
//!
//! `ground` reads the triangles as well, for the platforms made of them. `small` makes the schematic view 360 by 120. `list` tells the signals.

use std::path::Path;
use std::time::Instant;

use rsz_core::glam::DVec2;
use rsz_map::{DrawOptions, Language, Rect, Theme, View, legend, plan, route_place};

mod painter;
mod world;

use painter::Painter;
use world::World;

const SIZE: [f32; 2] = [1400.0, 900.0];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [folder, name, out, options @ ..] = &arguments[..] else {
        return Err("expected: <installation> <scenery.scn> <folder for the pictures> [station] [light] [ground] [small] [list]".into());
    };
    let is_given = |word: &str| options.iter().any(|option| option == word);
    let wanted = options
        .iter()
        .find(|option| !["light", "ground", "small", "list"].contains(&option.as_str()));
    let theme = if is_given("light") {
        Theme::Light
    } else {
        Theme::Dark
    };
    let out = Path::new(out);
    std::fs::create_dir_all(out)?;
    let stem = name.trim_end_matches(".scn");

    let world = World::read(&world::files(Path::new(folder))?, name, is_given("ground"))?;
    let map = &world.map;
    let live = world.live();
    println!("{name}: {}", world.summary());
    println!(
        "  {} signals, {} read from a track; {} switches with {} events; {} slip switches; {} controls; {} stations; {} platforms; {} posts",
        map.signals().len(),
        map.signals()
            .iter()
            .filter(|signal| !signal.places.is_empty())
            .count(),
        map.switches().len(),
        map.switches()
            .iter()
            .flat_map(|switch| switch.events)
            .flatten()
            .count(),
        map.cross_switches().len(),
        map.controls().len(),
        map.stations().len(),
        map.platforms().len(),
        map.posts().len(),
    );
    println!("  lines and points by detail: {:?}", map.detail());

    if is_given("list") {
        for signal in map.signals() {
            let events: Vec<_> = signal.events.iter().map(|event| event.name.as_str()).collect();
            let how = if signal.places.is_empty() {
                "unread"
            } else {
                "read"
            };
            println!(
                "    {} {how} {:?} {}",
                signal.name,
                live.aspect(signal),
                events.join(" ")
            );
        }
    }
    let clock = Instant::now();
    let marks = live.marks();
    println!("  marks: {:.2?}", clock.elapsed());
    let options = DrawOptions {
        language: Language::Polish,
        ..DrawOptions::default()
    };
    let draw = |what: &str, view: View| -> Result<(), image::ImageError> {
        let clock = Instant::now();
        let shapes = map.draw(&view, &live, &marks, &options);
        println!("  {what}: {} shapes in {:.2?}", shapes.len(), clock.elapsed());
        let mut painter = Painter::new(SIZE, theme);
        painter.draw(&shapes, [0.0, 0.0]);
        let (shapes, size) = legend(Language::Polish, 16.0);
        painter.draw(&shapes, [8.0, SIZE[1] - size[1]]);
        painter.image.save(out.join(format!("{stem}_{what}.png")))
    };
    draw("all", View::of(map.bounds(), SIZE, 60.0))?;

    let station = match wanted {
        Some(text) => map.find_stations(text).next().ok_or("no such station")?,
        None => map
            .stations()
            .iter()
            .max_by_key(|station| station.stops.len())
            .ok_or("the scenery has no stations")?,
    };
    println!(
        "  station {}: {} stops, {} platforms, standing {:?}",
        station.caption,
        station.stops.len(),
        station.platforms.len(),
        station.standing
    );
    let extent = Rect::about(station.extent.middle(), 250.0).union(station.extent);
    draw("station", View::of(extent, SIZE, 40.0))?;
    draw(
        "near",
        View::new(
            station
                .standing
                .map_or(DVec2::ZERO, |standing| plan(standing.feet)),
            0.25,
            SIZE,
        ),
    )?;

    let at = map
        .stations()
        .iter()
        .position(|other| other.key == station.key)
        .unwrap_or_default();
    let clock = Instant::now();
    match map.schematic(&world.network, at) {
        Some(schematic) => {
            println!(
                "  schematic: {:.1} columns, levels {:?}, {} pieces, {:.2?}",
                schematic.columns,
                schematic.levels,
                schematic.pieces.len(),
                clock.elapsed()
            );
            let size = if is_given("small") {
                [360.0, 120.0]
            } else {
                [1400.0, 420.0]
            };
            let mut painter = Painter::new(size, theme);
            painter.draw(&schematic.draw(map, &live, &marks, size), [0.0, 0.0]);
            painter.image.save(out.join(format!("{stem}_schematic.png")))?;
        }
        None => println!("  schematic: the stops are at no track"),
    }

    for (driver, own) in &world.trains {
        let Some(vehicle) = world.vehicles.get(driver.index()) else {
            continue;
        };
        let Some(place) = route_place(&world.network, vehicle.position, vehicle.front, 5.0) else {
            continue;
        };
        let clock = Instant::now();
        let strip = map.strip(&live, place, 12_000.0, own);
        if strip.length < 1000.0 {
            continue;
        }
        println!(
            "  strip of {}: {:.0} m, {} things, {} gradients, {:.2?}, at kilometre {:?}",
            vehicle.label.as_deref().unwrap_or_default(),
            strip.length,
            strip.items.len(),
            strip.gradients.len(),
            clock.elapsed(),
            map.kilometre_at(&world.network, place),
        );
        let size = [1200.0, 170.0];
        let mut painter = Painter::new(size, theme);
        painter.draw(&strip.draw(map, size, Language::Polish), [0.0, 0.0]);
        painter.image.save(out.join(format!("{stem}_strip.png")))?;
        break;
    }
    Ok(())
}
