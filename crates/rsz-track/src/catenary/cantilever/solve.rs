// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.cpp
//! Runs the assembly of a card, with the brace and the signs of an entry, for the lift of the tube which fits best.

use std::collections::BTreeMap;

use rsz_core::math::hypot;

use super::build::Builder;
use super::catalog::{Catalogue, Scheme};
use super::plane::Flat;
use super::{Placed, Solved};

/// What the entry of a suspension puts in place of the parts of its card, and the corrections (`#...`) seen in the field.
pub type Overrides = BTreeMap<String, String>;

/// A single suspension, in the plane of its bracket.
#[derive(Clone, Debug)]
pub struct Input<'a> {
    /// Where the insulator of the stay is held.
    pub stay_mount: Flat,
    /// That of the strut.
    pub strut_mount: Flat,
    /// That of the registration tube, on the cards which have one.
    pub steady_mount: Flat,
    /// The axis of the messenger.
    pub messenger: Flat,
    /// Parts by the role.
    pub overrides: &'a Overrides,
    /// More points the assembly may use.
    pub points: Vec<(&'static str, Flat)>,
}

/// The assembly once, with everything where the input says. `false` for what can't be put together.
pub(super) fn solve_once(catalogue: &Catalogue, scheme: &Scheme, input: &Input<'_>) -> (bool, Solved) {
    let refuse = |what: &str, name: &str| {
        let (card, execution) = (scheme.card, scheme.execution);
        let warnings = vec![format!(
            "cantilever {card}-{execution}: unknown {what} \"{name}\""
        )];
        (
            false,
            Solved {
                warnings,
                ..Solved::default()
            },
        )
    };
    let Some(assembly) = catalogue.assemblies.get(&scheme.assembly) else {
        return refuse("assembly", &scheme.assembly);
    };
    let registration = catalogue.registrations.get(&scheme.registration);
    if !scheme.registration.is_empty() && registration.is_none() {
        return refuse("registration", &scheme.registration);
    }
    let mut builder = Builder::new(catalogue, scheme, input, registration);
    if builder.run(assembly).is_err() {
        return (false, builder.out);
    }
    if builder.has_role("link") && builder.out.find("link").is_none() {
        add_brace(&mut builder);
    }
    if input.overrides.contains_key("#sign") || input.overrides.contains_key("#sign2") {
        builder.add_signs();
    }
    (true, builder.out)
}

/// The brace 6506 on brackets whose card doesn't have it. Without it where it doesn't fit.
fn add_brace(builder: &mut Builder<'_>) {
    if !builder.lines.contains_key("strut") || !builder.lines.contains_key("steady") {
        return builder
            .warn("the brace 6506 needs a strut and a steady arm, this cantilever has none; left out");
    }
    let Some(steps) = builder.catalogue.assemblies.get("brace") else {
        return builder
            .warn("the brace 6506 needs the assembly \"brace\" in traction_cantilevers.txt; left out");
    };
    let (parts, warnings) = (builder.out.parts.clone(), builder.out.warnings.len());
    let why = match builder.run(steps) {
        Ok(()) => brace_misfit(builder),
        Err(_) => builder.out.warnings.last().cloned(),
    };
    if let Some(why) = why {
        builder.out.parts = parts;
        builder.out.warnings.truncate(warnings);
        builder.warn(&format!("the brace 6506 doesn't fit, left out ({why})"));
    }
}

/// Why the brace doesn't fit: both its holes have to be in the eyes of their clamps, and the upper clamp on the strut.
fn brace_misfit(builder: &Builder<'_>) -> Option<String> {
    let found = |role: &str| {
        let placed = builder.out.find(role)?;
        Some((placed, builder.catalogue.parts.get(&placed.part)?))
    };
    let all = (
        found("link"),
        found("link_clamp"),
        found("link_cord_clamp"),
        found("strut"),
    );
    let (Some((link, link_part)), Some((top, top_part)), Some((foot, foot_part)), Some((strut, strut_part))) =
        all
    else {
        return Some("parts missing".to_owned());
    };
    let gap = |a: [f64; 3], b: &Placed| hypot(a[1] - b.position[1], a[2] - b.position[2]);
    let along = builder
        .lines
        .get("strut")
        .map_or(Flat::TO_TRACK, |line| line.axis.direction);
    let at = Flat::new(
        top.position[1] - strut.position[1],
        top.position[2] - strut.position[2],
    )
    .dot(along);
    let why = if (gap(link.position, foot) - foot_part.eye).abs() > 0.005 {
        "its lower hole isn't at the clamp on the steady arm"
    } else if (gap(link.point([0.0, link_part.length, 0.0]), top) - top_part.eye).abs() > 0.005 {
        "its upper hole isn't at the clamp on the strut"
    } else if at < 0.0 || at > strut_part.length {
        "the clamp would be off the strut"
    } else {
        return None;
    };
    Some(why.to_owned())
}

/// Tries the lifts of the registration tube from the one the card likes best: the fewest warnings, and of those the first.
pub(super) fn with_raises(scheme: &Scheme, mut attempt: impl FnMut(f64) -> (bool, Solved)) -> (bool, Solved) {
    let mut raises = scheme.tube_steps.clone();
    if raises.is_empty() {
        raises.push(0.0);
    }
    // as near as each other is the same, and the lower one is first
    raises.sort_by_key(|raise| ((raise - scheme.tube_prefer).abs() * 1e6).round() as i64);
    // a holder of the arms beside its tube says nothing about the height
    let beside =
        |text: &String| text.contains(": arm holder") && text.contains(" tube") && text.contains(" falls ");
    let score = |solved: &Solved| solved.warnings.iter().filter(|text| !beside(text)).count();
    let mut best: Option<(usize, Solved)> = None;
    let mut failed = Solved::default();
    for raise in raises {
        let (good, mut solved) = attempt(raise);
        if !good {
            failed = solved;
            continue;
        }
        solved.values.insert("tube.raise".to_owned(), raise);
        let scored = score(&solved);
        if best.as_ref().is_none_or(|(than, _)| scored < *than) {
            best = Some((scored, solved));
        }
        if best.as_ref().is_some_and(|(than, _)| *than == 0) {
            break;
        }
    }
    match best {
        Some((_, solved)) => (true, solved),
        None => (false, failed),
    }
}

/// A bracket between given mounts. `false` for what can't be put together; the reason is the last warning.
pub fn solve(catalogue: &Catalogue, scheme: &Scheme, input: &Input<'_>) -> (bool, Solved) {
    if scheme.tube_steps.is_empty() {
        return solve_once(catalogue, scheme, input);
    }
    with_raises(scheme, |raise| {
        let mut input = input.clone();
        if let Some(set) = catalogue.registrations.get(&scheme.registration) {
            input
                .points
                .push(("registration", Flat::new(set.clamp, set.tube + raise)));
        }
        // the mounts of the card are for the lift it likes best
        input.strut_mount.z += raise - scheme.tube_prefer;
        solve_once(catalogue, scheme, &input)
    })
}
