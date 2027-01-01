// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_signalling_templates.cpp
//! Every event of the signal templates against the signal made of the lamps and the kind of its template: the memory cell
//! and the lamps have to come out as the template writes them, but where the list says what differs.
//!
//! The lists are taken from the game and stay with the original: `RSZ_CPP_DIR` tells where its sources are.

use std::path::PathBuf;

use rsz_events::signalling::{
    Head, Intent, PolishSignals, SignalAlias, SignalCell, SignalDefinition, SignalKind, SignalNetwork,
    SpeedLimit,
};

/// A line of a list.
struct TemplateEvent<'a> {
    head: Head,
    event: &'a str,
    /// The speed at the next signal the template takes the aspect from. `-`: it doesn't ask.
    next: &'a str,
    command: &'a str,
    values: [&'a str; 2],
    lights: &'a str,
    template: &'a str,
    /// `same`, `cell`, `lights`, `cell+lights` or `unknown`.
    difference: &'a str,
}

fn read(line: &str) -> Option<TemplateEvent<'_>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let [
        kind,
        lamps,
        stripes,
        arms,
        flags,
        event,
        next,
        command,
        first,
        second,
        lights,
        template,
        _,
        difference,
    ] = words[..]
    else {
        return None;
    };
    let letters = |word: &str| word.trim_matches('-').to_owned();
    let kind = match kind {
        "main" => SignalKind::Main,
        "block" => SignalKind::Block,
        "distant" => SignalKind::Distant,
        "repeater" => SignalKind::Repeater,
        "shunting" => SignalKind::Shunting,
        "crossing" => SignalKind::Crossing,
        "blocking" => SignalKind::Blocking,
        _ => return None,
    };
    let head = Head {
        kind,
        lamps: letters(lamps),
        stripes: letters(stripes),
        arms: arms.parse().ok()?,
        shunting: flags.contains('m'),
        four_aspect_block: flags.contains('4'),
        left_track_indicator: flags.contains('w'),
        last_automatic: flags.contains('l'),
        ..Head::default()
    };
    Some(TemplateEvent {
        head,
        event,
        next,
        command,
        values: [first, second],
        lights,
        template,
        difference,
    })
}

/// The signal after A, which shows the speed the template reads in its cell.
fn add_next(signals: &mut SignalNetwork, speed: i32) {
    let head = Head {
        stripes: "z".to_owned(),
        ..Head::new(SignalKind::Main, "zcpp")
    };
    signals.add(SignalDefinition::new("B", head));
    let intent = match speed {
        0 => Intent::default(),
        // the older templates write S3 as 160 km/h
        1..160 => Intent::proceed(SpeedLimit::Kmh(speed)),
        _ => Intent::proceed(SpeedLimit::Line),
    };
    signals.ask("B", intent.into(), 0.0);
}

fn same_cell(of: &TemplateEvent, cell: Option<&SignalCell>) -> bool {
    // the events which only light the lamps
    if of.command == "-" {
        return true;
    }
    cell.is_some_and(|cell| {
        let mut values = of.values.iter().zip(cell.values);
        cell.command.eq_ignore_ascii_case(of.command)
            && values.all(|(written, value)| *written == "*" || written.parse() == Ok(value))
    })
}

/// A template may leave the last lamps out or write -1 for one: its event doesn't touch them.
fn same_lights(of: &TemplateEvent, lights: &[i32]) -> bool {
    // the lamps of the shaped signals belong to their models
    if of.lights == "-" || of.head.arms > 0 {
        return true;
    }
    let mut written = of.lights.split(',').enumerate();
    written.all(|(index, value)| {
        value == "-1" || value.parse() == Ok(lights.get(index).copied().unwrap_or_default())
    })
}

fn difference(of: &TemplateEvent) -> &'static str {
    let Some(alias) = SignalAlias::read(of.event, &PolishSignals, &of.head) else {
        return "unknown";
    };
    let mut signals = SignalNetwork::new(&PolishSignals);
    let mut own = SignalDefinition::new("A", of.head.clone());
    if let Ok(speed) = of.next.parse() {
        own.refers_to = "B".into();
        add_next(&mut signals, speed);
    }
    signals.add(own);
    signals.ask("A", alias.request, 0.0);
    let cell = same_cell(of, signals.cell("A").as_ref());
    match (cell, same_lights(of, &signals.lights("A"))) {
        (true, true) => "same",
        (true, false) => "lights",
        (false, true) => "cell",
        (false, false) => "cell+lights",
    }
}

#[test]
#[ignore = "needs the sources of the original"]
fn the_events_of_the_templates_give_the_cell_and_the_lamps_the_templates_write() {
    let Some(sources) = std::env::var_os("RSZ_CPP_DIR").map(PathBuf::from) else {
        return;
    };
    for (file, least) in [("templates.txt", 400), ("old_templates.txt", 700)] {
        let path = sources.join("tests/unit/data/signalling").join(file);
        let text = std::fs::read_to_string(path).expect("the list is there");
        let lines = || {
            text.lines()
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
        };
        let events: Vec<TemplateEvent> = lines().filter_map(read).collect();
        assert_eq!(events.len(), lines().count());
        assert!(events.len() >= least);
        let wrong: Vec<String> = (events.iter())
            .filter(|event| difference(event) != event.difference)
            .map(|event| {
                format!(
                    "{} {} {}: {}",
                    event.template,
                    event.event,
                    event.next,
                    difference(event)
                )
            })
            .collect();
        println!("{file}: {} events", events.len());
        assert!(wrong.is_empty(), "{wrong:#?}");
    }
}
