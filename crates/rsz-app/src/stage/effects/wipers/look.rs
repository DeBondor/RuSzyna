// SPDX-License-Identifier: MPL-2.0
//! Looks for the wipers among the triangles over the glass.

use std::collections::HashMap;

use rsz_core::End;
use rsz_core::glam::{Vec2, Vec3};
use rsz_model::{Model, SubmodelId, Surface};
use rsz_render::windscreen::Pane;

use super::clearance::{Standing, nearest};
use super::shape::{Body, EDGE, Grains, Relief, SHORTEST, Shape, Triangle, beside, outside, strip_of};
use super::sweep::{Pace, Sweep, sweep_of, turns_of, wiper_of};
use super::view::{is_ahead, view as view_of};
use super::{PLACES, Wiper};
use crate::content::pieces::connected;
use crate::stage::effects::glass::GlassOfCab;
use crate::stage::effects::known::is_wet;

/// Corners closer than this are one, metres.
const JOINED: f32 = 0.002;

/// The parts of a wiper are no farther apart, metres.
const TOUCH: f32 = 0.03;

/// The distance of the points a part is looked at by, metres.
const GRAIN: f32 = 0.02;

/// A wiper goes so far beyond the glass at most: to the sides, and up or down, metres.
pub(super) const BESIDE: Vec2 = Vec2::new(0.35, 0.5);

/// It stands out of the glass no farther than this, metres.
const STANDS_OUT: f32 = 0.25;

/// One which is called so may do it: the glass of some cabs is far behind that of the body.
const NAMED_STANDS_OUT: f32 = 0.6;

/// And reaches into it no farther: the glass has two sheets, and modellers are not exact.
const SINKS: f32 = 0.035;

/// One which is called so may be so deep behind the glass of the cab, which isn't always that of the body.
const NAMED_SINKS: f32 = 0.08;

/// What goes farther into it or out of it than a wiper does may be the axle or a rod of one, within so much, metres.
const DOUBTFUL: [f32; 2] = [-0.15, 0.6];

/// Two wipers come no nearer to each other than this between the ends of their way, if they can, metres.
const APART: f32 = 0.12;

/// And no nearer than this in any case: then they turn back before that.
const MEET: f32 = 0.05;

/// The most triangles of the parts of a wiper.
const MOST_TRIANGLES: usize = 6000;

/// The longest thing of a wiper, metres.
const LARGEST: f32 = 1.6;

/// The most points a part is looked at by. Real ones have some thousands.
const MOST_GRAINS: usize = 30_000;

/// Finds the wipers on the glass before a driver in the models of a vehicle: that of the cab and that of the body.
pub fn find(models: &[&Model], glass: &GlassOfCab, eyes: Vec3, end: End) -> Vec<Wiper> {
    let found = find_among(models, glass, eyes, end, false);
    if !found.is_empty() {
        return found;
    }
    // some bodies have them in one piece with the glass
    find_among(models, glass, eyes, end, true)
}

/// Among what is glass by its name, or among all else.
fn find_among(models: &[&Model], glass: &GlassOfCab, eyes: Vec3, end: End, in_glass: bool) -> Vec<Wiper> {
    let numbers = panes_ahead(glass, eyes, end);
    let panes: Vec<&Pane> = numbers
        .iter()
        .filter_map(|number| glass.panes.list().get(*number))
        .collect();
    let parts: Vec<Part> = models
        .iter()
        .zip(0..)
        .flat_map(|(model, number)| parts_of(model, number, &panes, in_glass))
        .collect();
    let reliefs: Vec<Relief> = numbers
        .iter()
        .zip(&panes)
        .map(|(number, pane)| Relief::of(glass, *number, pane))
        .collect();
    // each part is of the pane it covers the most of
    let mut laid: Vec<Vec<Laid>> = panes.iter().map(|_| Vec::new()).collect();
    for (number, part) in parts.iter().enumerate() {
        let on = panes.iter().zip(&reliefs).enumerate();
        let on = on.filter_map(|(at, (pane, relief))| Some((at, lay(part, number, pane, relief)?)));
        // of those parked beside the glass the nearest one
        let nearer = |a: &Laid, b: &Laid| a.over.total_cmp(&b.over).then(b.away.total_cmp(&a.away));
        if let Some((at, own)) = on.max_by(|a, b| nearer(&a.1, &b.1)) {
            laid[at].push(own);
        }
    }
    // what is around the glass without anything which could be of a wiper
    let all = laid.iter().flatten().flat_map(|own| {
        let part = &parts[own.part];
        part.triangles
            .iter()
            .map(|(number, _)| (part.model, part.submodel, *number))
    });
    let all = all.collect();
    let bare: Vec<Standing> = panes
        .iter()
        .map(|pane| Standing::of(models, pane, &all))
        .collect();
    let mut shapes: Vec<(usize, Shape, Sweep)> = Vec::new();
    for (at, ((pane, relief), laid)) in panes.iter().zip(&reliefs).zip(&laid).enumerate() {
        let groups = groups_of(laid, relief).into_iter();
        for group in groups.flat_map(|group| parted(group, laid, relief)) {
            let shape = shape_of(&group, laid, &parts, pane);
            let Some(sweep) = sweep_of(&shape, relief, &bare[at])
                .filter(|sweep| !turns_of(sweep, relief, None, None).is_empty())
            else {
                continue;
            };
            shapes.push((at, shape, sweep));
        }
    }
    let moving = shapes.iter().flat_map(|(_, shape, _)| &shape.triangles);
    let moving = moving.map(|triangle| triangle.own).collect();
    let standing: Vec<Standing> = panes
        .iter()
        .map(|pane| Standing::of(models, pane, &moving))
        .collect();
    let view = view_of(glass, eyes, end);
    let made = |(at, shape, sweep): &(usize, Shape, Sweep), pace: Pace| {
        let pane = panes[*at];
        let view = view.map(|view| flat(pane, view).truncate());
        let wiper = wiper_of(
            shape,
            sweep,
            (pane, &reliefs[*at], &standing[*at]),
            view,
            (end, pace),
        )?;
        Some(Wiper {
            pane: numbers[*at],
            ..wiper
        })
    };
    let mut found: Vec<(usize, Wiper)> = Vec::new();
    for (number, own) in shapes.iter().enumerate() {
        found.extend(made(own, Pace::FREE).map(|wiper| (number, wiper)));
    }
    keep_apart(&mut found, |number, pace| made(&shapes[number], pace));
    found.into_iter().map(|(_, wiper)| wiper).collect()
}

/// Two wipers which would touch on their way don't go at the same pace: the one which gets out of the way is ahead of the one which follows. Those
/// which meet all the same stop before that.
fn keep_apart(found: &mut [(usize, Wiper)], made: impl Fn(usize, Pace) -> Option<Wiper>) {
    for one in 0..found.len() {
        for other in one + 1..found.len() {
            let mut pace = Pace::FREE;
            let mut most = nearest(&found[one].1, &found[other].1, 4..=PLACES - 4);
            let pair = |pace: Pace| {
                let behind = Pace {
                    ahead: -pace.ahead,
                    ..pace
                };
                made(found[one].0, pace).zip(made(found[other].0, behind))
            };
            let mut best = None;
            for ahead in (1..=9).flat_map(|step| [step as f32 * 0.1, step as f32 * -0.1]) {
                if most >= APART {
                    break;
                }
                let tried = Pace { ahead, ..pace };
                let Some((a, b)) = pair(tried) else { continue };
                let away = nearest(&a, &b, 4..=PLACES - 4);
                if away > most + 0.005 {
                    (most, best) = (away, Some((tried, a, b)));
                }
            }
            let are_apart = |a: &Wiper, b: &Wiper| {
                let parked = nearest(a, b, 0..=0);
                nearest(a, b, 4..=PLACES) >= MEET.min(parked * 0.7)
            };
            if let Some((tried, ..)) = &best {
                pace = *tried;
            }
            let (a, b) = best
                .as_ref()
                .map_or((&found[one].1, &found[other].1), |(_, a, b)| (a, b));
            if !are_apart(a, b) {
                let shorter = (1..=12).map(|step| Pace {
                    share: 1.0 - step as f32 * 0.05,
                    ..pace
                });
                let shorter = shorter.filter_map(|pace| Some((pace, pair(pace)?)));
                best = shorter
                    .map(|(pace, (a, b))| (pace, a, b))
                    .find(|(_, a, b)| are_apart(a, b))
                    .or(best);
            }
            if let Some((_, a, b)) = best {
                (found[one].1, found[other].1) = (a, b);
            }
        }
    }
}

/// The panes a driver has before him.
fn panes_ahead(glass: &GlassOfCab, eyes: Vec3, end: End) -> Vec<usize> {
    let ahead = if end == End::Front { 1.0 } else { -1.0 };
    let panes = glass.panes.list().iter().enumerate();
    panes
        .filter(|(_, pane)| is_ahead(pane, eyes, ahead))
        .map(|(number, _)| number)
        .collect()
}

/// Triangles which hang together.
struct Part {
    model: usize,
    submodel: SubmodelId,
    /// The name says that it is a wiper.
    is_named: bool,
    triangles: Vec<(u32, [Vec3; 3])>,
}

/// Whether a submodel is named after wipers, and not after their switch.
pub fn is_named(name: &str) -> bool {
    let name = name.to_lowercase();
    let speaks = ["wyc", "wiper", "wisch", "wych"]
        .iter()
        .any(|word| name.contains(word));
    speaks
        && !["sw", "przel", "wipersw", "zawor", "zaw_"]
            .iter()
            .any(|start| name.starts_with(start))
}

/// Whether a submodel is named after what drives a wiper, which stays in its place.
fn is_drive(name: &str) -> bool {
    let name = name.to_lowercase();
    ["mechanizm", "naped", "nap_", "silnik"]
        .iter()
        .any(|start| name.starts_with(start))
}

/// Whether the name of a submodel or of its material is that of the frame of the glass or of its heater.
fn is_of_frame(name: &str) -> bool {
    let name = name.to_lowercase();
    let words = [
        "rama", "ramk", "uszcz", "okno", "okna", "okien", "listw", "grzal", "ogrz",
    ];
    // some bodies are named after their windows
    words.iter().any(|word| name.contains(word)) && !name.contains("pudlo")
}

/// Splits the submodels which have something over the panes into what hangs together.
fn parts_of(model: &Model, number: usize, panes: &[&Pane], in_glass: bool) -> Vec<Part> {
    let mut found = Vec::new();
    for part in model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0)) {
        let is_glass = matches!(&part.submodel.surface, Surface::Material(name) if is_wet(name));
        let is_frame = match &part.submodel.surface {
            Surface::Material(name) if !is_glass => is_of_frame(name),
            _ => false,
        };
        let name = &part.submodel.name;
        if is_glass != in_glass || is_frame || is_of_frame(name) || is_drive(name) {
            continue;
        }
        let places: Vec<Vec3> = part
            .geometry
            .vertices()
            .iter()
            .map(|vertex| part.transform.transform_point3(vertex.position))
            .collect();
        if !places
            .iter()
            .any(|place| panes.iter().any(|pane| is_over(pane, *place)))
        {
            continue;
        }
        let (triangles, _) = part.geometry.indices().as_chunks::<3>();
        let groups = connected(&places, part.geometry.indices(), JOINED);
        let is_named = is_named(&part.submodel.name)
            || part
                .submodel
                .parent()
                .and_then(|parent| model.get(parent))
                .is_some_and(|parent| is_named(&parent.name));
        let groups = groups.iter().filter(|group| group.len() <= MOST_TRIANGLES);
        found.extend(groups.map(|group| {
            Part {
                model: number,
                submodel: part.id,
                is_named,
                triangles: group
                    .iter()
                    .map(|own| {
                        (
                            *own,
                            triangles[*own as usize].map(|corner| places[corner as usize]),
                        )
                    })
                    .collect(),
            }
        }));
    }
    found
}

pub(super) fn flat(pane: &Pane, place: Vec3) -> Vec3 {
    let from = place - pane.centre;
    Vec3::new(from.dot(pane.right), from.dot(pane.up), from.dot(pane.out))
}

fn is_over(pane: &Pane, place: Vec3) -> bool {
    let own = flat(pane, place);
    own.truncate().abs().cmple(pane.half).all() && own.z.abs() < pane.bent + NAMED_STANDS_OUT
}

/// A part as it lies on a pane.
struct Laid {
    /// Which part, and of which submodel of which model.
    part: usize,
    kind: (usize, SubmodelId),
    is_named: bool,
    /// It is only of a wiper if it hangs on one which is of the same submodel.
    is_doubtful: bool,
    /// Places on it: on the pane, and how far from the glass. Nothing for the latter beside the glass.
    grains: Grains,
    /// The share of them over the glass.
    over: f32,
    /// How far its middle is beyond the frame of the glass, metres.
    away: f32,
    low: Vec2,
    high: Vec2,
}

/// Looks at a part from a pane. Nothing if it isn't something which could be of a wiper of that pane.
fn lay(part: &Part, number: usize, pane: &Pane, relief: &Relief) -> Option<Laid> {
    let mut grains = Vec::new();
    let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
    let border = pane.half + BESIDE;
    let (sinks, stands_out) = if part.is_named {
        (NAMED_SINKS, NAMED_STANDS_OUT)
    } else {
        (SINKS, STANDS_OUT)
    };
    for (_, corners) in &part.triangles {
        let corners = corners.map(|corner| flat(pane, corner));
        for corner in corners {
            let is_near = corner.truncate().abs().cmple(border).all()
                && corner.z > -pane.bent - 0.35
                && corner.z < pane.bent + NAMED_STANDS_OUT + 0.1;
            if !is_near {
                return None;
            }
            low = low.min(corner.truncate());
            high = high.max(corner.truncate());
        }
        // a plate and not a rod
        let [a, b, c] = corners.map(|corner| corner.truncate());
        let around = a.distance(b) + b.distance(c) + c.distance(a);
        if (b - a).perp_dot(c - a).abs() > around * 0.04 {
            return None;
        }
        for (from, to) in [(0, 1), (1, 2), (2, 0)] {
            let (from, to) = (corners[from], corners[to]);
            let steps = (from.distance(to) / GRAIN).ceil().max(1.0) as u32;
            for step in 0..steps {
                let place = from.lerp(to, step as f32 / steps as f32);
                let far = relief.at(place.truncate()).map(|glass| place.z - glass);
                grains.push((place.truncate(), far));
            }
            if grains.len() > MOST_GRAINS {
                return None;
            }
        }
    }
    if (high - low).max_element() > LARGEST {
        return None;
    }
    let count = grains.len() as f32;
    let over: Vec<f32> = grains.iter().filter_map(|(_, far)| *far).collect();
    // some are parked below the glass, and only their name tells what they are
    if over.is_empty() && !part.is_named {
        return None;
    }
    let inside = over.iter().filter(|far| **far < -sinks).count() as f32;
    let is_doubtful = inside > over.len() as f32 * 0.08 || over.iter().any(|far| *far > stands_out);
    if is_doubtful && !over.iter().all(|far| (DOUBTFUL[0]..DOUBTFUL[1]).contains(far)) {
        return None;
    }
    if is_hollow(&grains, low, high) {
        return None;
    }
    let share = over.len() as f32 / count;
    let own = |grains: Grains| Laid {
        part: number,
        kind: (part.model, part.submodel),
        is_named: part.is_named,
        is_doubtful,
        over: share,
        away: outside((low + high) * 0.5, relief),
        grains,
        low,
        high,
    };
    if part.is_named {
        return Some(own(grains));
    }
    // what goes from one edge of the glass to the other divides it
    let spans = low.cmplt(-pane.half + 0.08) & high.cmpgt(pane.half - 0.08);
    if spans.any() {
        return None;
    }
    // a blind is behind the glass, and a sticker on it; so is the rubber of a blade, but that is a line
    let flat = over.iter().filter(|far| **far < 0.012).count() as f32 > over.len() as f32 * 0.95;
    let is_line = || {
        strip_of(&grains, relief).is_some_and(|strip| {
            let [from, to] = strip.ends;
            from.distance(to) > 0.25 && grains.iter().all(|(place, _)| beside(*place, strip.ends) < 0.03)
        })
    };
    if flat && !is_doubtful && !is_line() {
        return None;
    }
    Some(own(grains))
}

/// Whether a part goes around something, as the rubber around the glass does.
fn is_hollow(grains: &[(Vec2, Option<f32>)], low: Vec2, high: Vec2) -> bool {
    let (size, middle) = (high - low, (low + high) * 0.5);
    if size.min_element() < 0.22 {
        return false;
    }
    let share = |place: Vec2| (place - middle) / size;
    if grains
        .iter()
        .any(|(place, _)| share(*place).abs().cmplt(Vec2::splat(0.15)).all())
    {
        return false;
    }
    let sides = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y];
    let is_there = |side: &Vec2| {
        grains.iter().any(|(place, _)| {
            let own = share(*place);
            own.dot(*side) > 0.0 && own.perp_dot(*side).abs() < 0.1
        })
    };
    sides.iter().filter(|side| is_there(side)).count() >= 3
}

/// Whether a part keeps to the edge of the glass: a bar, a heater, or a parked blade.
fn is_along_edge(own: &Laid, relief: &Relief) -> bool {
    let at_edge = own
        .grains
        .iter()
        .filter(|(place, _)| relief.is_at_edge(*place, EDGE))
        .count();
    at_edge as f32 > own.grains.len() as f32 * 0.9
}

/// Whether a part goes along most of a side of the glass, as nothing of a wiper does.
fn is_rail(own: &Laid, relief: &Relief) -> bool {
    let size = own.high - own.low;
    let share = size / (relief.half * 2.0);
    let is_beside = own.over < 0.3 || is_along_edge(own, relief);
    !own.is_named && share.max_element() > 0.7 && size.min_element() < 0.2 && is_beside
}

/// Whether a part alone could be the blade, or the blade with its arm.
fn is_seed(own: &Laid, relief: &Relief) -> bool {
    // a parked blade may lie there, but then its arm goes elsewhere
    if own.is_doubtful || !own.is_named && is_along_edge(own, relief) {
        return false;
    }
    (own.is_named || own.over > 0.3)
        && (own.high - own.low).max_element() > SHORTEST * 0.7
        && strip_of(&own.grains, relief).is_some()
}

/// Puts the parts together which touch each other, beginning with those which could be blades.
fn groups_of(laid: &[Laid], relief: &Relief) -> Vec<Vec<usize>> {
    let seeds: Vec<bool> = laid.iter().map(|own| is_seed(own, relief)).collect();
    let any_named = laid.iter().zip(&seeds).any(|(own, seed)| own.is_named && *seed);
    let mut cells: Vec<HashMap<[i32; 2], Grains>> = Vec::with_capacity(laid.len());
    for own in laid {
        let mut squares: HashMap<[i32; 2], Vec<_>> = HashMap::new();
        for grain in &own.grains {
            let key = (grain.0 / TOUCH).floor().as_ivec2().to_array();
            squares.entry(key).or_default().push(*grain);
        }
        cells.push(squares);
    }
    let is_doubtful = |a: usize, b: usize| laid[a].is_doubtful || laid[b].is_doubtful;
    let touch = |a: usize, b: usize| {
        let gap = Vec2::splat(TOUCH);
        if laid[a].low.cmpgt(laid[b].high + gap).any() || laid[b].low.cmpgt(laid[a].high + gap).any() {
            return false;
        }
        if is_doubtful(a, b) && laid[a].kind != laid[b].kind {
            return false;
        }
        // of those one isn't sure of it isn't enough that one is over the other
        let depth = if is_doubtful(a, b) { TOUCH } else { f32::MAX };
        let is_near = |one: (Vec2, Option<f32>), other: (Vec2, Option<f32>)| {
            let away = one.1.zip(other.1).map_or(0.0, |(one, other)| (one - other).abs());
            one.0.distance(other.0) < TOUCH && away < depth
        };
        let (few, many) = if cells[a].len() < cells[b].len() {
            (a, b)
        } else {
            (b, a)
        };
        cells[few].iter().any(|([x, y], places)| {
            (-1..=1).any(|dx| {
                (-1..=1).any(|dy| {
                    cells[many].get(&[x + dx, y + dy]).is_some_and(|others| {
                        places
                            .iter()
                            .any(|one| others.iter().any(|other| is_near(*one, *other)))
                    })
                })
            })
        })
    };
    // what may go with a blade: small things, and what lies over the glass as well
    let may_join = |own: &Laid| {
        if is_rail(own, relief) {
            return false;
        }
        let size = (own.high - own.low).max_element();
        own.is_named || size < 0.2 || (own.over > 0.1 && size < 1.3)
    };
    let mut taken = vec![false; laid.len()];
    let mut groups = Vec::new();
    for first in 0..laid.len() {
        if taken[first] || !seeds[first] || (any_named && !laid[first].is_named) {
            continue;
        }
        taken[first] = true;
        let mut group = vec![first];
        let mut next = 0;
        while let Some(own) = group.get(next).copied() {
            next += 1;
            for other in 0..laid.len() {
                if !taken[other] && may_join(&laid[other]) && touch(own, other) {
                    taken[other] = true;
                    group.push(other);
                }
            }
        }
        groups.push(group);
    }
    groups
}

/// The two ends of a long part.
fn bone_of(grains: &[(Vec2, Option<f32>)]) -> Option<[Vec2; 2]> {
    let far = |from: Vec2| {
        let places = grains.iter().map(|(place, _)| *place);
        places.max_by(|a, b| a.distance(from).total_cmp(&b.distance(from)))
    };
    let one = far(grains.first()?.0)?;
    let other = far(one)?;
    (one.distance(other) > SHORTEST * 0.7).then_some([one, other])
}

fn shape_of(group: &[usize], laid: &[Laid], parts: &[Part], pane: &Pane) -> Shape {
    let triangles = group.iter().enumerate().flat_map(|(body, own)| {
        let part = &parts[laid[*own].part];
        part.triangles.iter().map(move |(number, corners)| Triangle {
            own: (part.model, part.submodel, *number),
            corners: corners.map(|corner| flat(pane, corner)),
            body,
        })
    });
    let bodies = group.iter().map(|own| Body {
        grains: laid[*own].grains.clone(),
        bone: bone_of(&laid[*own].grains),
    });
    Shape {
        triangles: triangles.collect(),
        grains: group
            .iter()
            .flat_map(|own| laid[*own].grains.iter().copied())
            .collect(),
        is_named: group.iter().any(|own| laid[*own].is_named),
        bodies: bodies.collect(),
    }
}

/// Two wipers whose blades lie one on the other when they are parked touch each other, and are two all the same: they have two axles.
fn parted(group: Vec<usize>, laid: &[Laid], relief: &Relief) -> Vec<Vec<usize>> {
    // the arms: what goes over the edge of the glass, with where it does and where it ends
    let mut arms: Vec<(Vec2, Vec2, Vec<usize>)> = Vec::new();
    for own in &group {
        let part = &laid[*own];
        if (part.high - part.low).max_element() < 0.2 || is_along_edge(part, relief) {
            continue;
        }
        let places = || part.grains.iter().map(|(place, _)| *place);
        let base = places().max_by(|a, b| outside(*a, relief).total_cmp(&outside(*b, relief)));
        let Some(base) = base.filter(|base| relief.at(*base).is_none()) else {
            continue;
        };
        let far = places().max_by(|a, b| a.distance(base).total_cmp(&b.distance(base)));
        match arms.iter_mut().find(|(other, ..)| other.distance(base) < 0.2) {
            Some((.., all)) => all.push(*own),
            None => arms.push((base, far.unwrap_or(base), vec![*own])),
        }
    }
    // side by side, and turning together
    let are_two = |one: &(Vec2, Vec2, Vec<usize>), other: &(Vec2, Vec2, Vec<usize>)| {
        let (a, b) = (one.1 - one.0, other.1 - other.0);
        let is_along = a.normalize_or_zero().perp_dot(b.normalize_or_zero()).abs() < 0.25;
        let share = a.length() / b.length().max(1e-3);
        let aside = (other.0 - one.0).perp_dot(a.normalize_or_zero()).abs();
        is_along && a.dot(b) > 0.0 && (0.6..1.6).contains(&share) && aside > 0.08
    };
    if arms.len() != 2 || !are_two(&arms[0], &arms[1]) {
        return vec![group];
    }
    for own in group {
        if arms.iter().any(|(.., all)| all.contains(&own)) {
            continue;
        }
        let middle = (laid[own].low + laid[own].high) * 0.5;
        let away = |arm: &(Vec2, Vec2, Vec<usize>)| beside(middle, [arm.0, arm.1]);
        if let Some((.., all)) = arms.iter_mut().min_by(|a, b| away(a).total_cmp(&away(b))) {
            all.push(own);
        }
    }
    arms.into_iter().map(|(.., all)| all).collect()
}
