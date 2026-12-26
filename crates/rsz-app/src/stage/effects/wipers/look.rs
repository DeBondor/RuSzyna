// SPDX-License-Identifier: MPL-2.0
//! Looks for the wipers among the triangles over the glass.

use std::collections::HashMap;

use rsz_core::End;
use rsz_core::glam::{Vec2, Vec3};
use rsz_model::{Model, SubmodelId, Surface};
use rsz_render::windscreen::Pane;

use super::Wiper;
use super::shape::{EDGE, Relief, SHORTEST, Shape, beside, outside, strip_of};
use super::sweep::wiper_of;
use crate::stage::effects::arms;
use crate::stage::effects::glass::GlassOfCab;
use crate::stage::effects::known::is_wet;

/// Corners closer than this are one, metres.
const JOINED: f32 = 0.002;

/// The parts of a wiper are no farther apart, metres.
const TOUCH: f32 = 0.03;

/// The distance of the points a part is looked at by, metres.
const GRAIN: f32 = 0.02;

/// A wiper goes so far beyond the glass at most: to the sides, and up or down, metres.
const BESIDE: Vec2 = Vec2::new(0.35, 0.5);

/// It stands out of the glass no farther than this, metres.
const STANDS_OUT: f32 = 0.25;

/// One which is called so may do it: the glass of some cabs is far behind that of the body.
const NAMED_STANDS_OUT: f32 = 0.6;

/// And reaches into it no farther: the glass has two sheets, and modellers are not exact.
const SINKS: f32 = 0.035;

/// The most triangles of the parts of a wiper.
const MOST_TRIANGLES: usize = 6000;

/// The longest thing of a wiper, metres.
const LARGEST: f32 = 1.6;

/// The most points a part is looked at by. Real ones have some thousands.
const MOST_GRAINS: usize = 30_000;

/// Finds the wipers on the glass before a driver in the models of a vehicle: that of the cab and that of the body.
pub(super) fn find(models: &[&Model], glass: &GlassOfCab, eyes: Vec3, end: End) -> Vec<Wiper> {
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
        if let Some((at, own)) = on.max_by(|a, b| a.1.over.total_cmp(&b.1.over)) {
            laid[at].push(own);
        }
    }
    let view = arms::view(glass, eyes, end);
    let mut found = Vec::new();
    for (pane, (relief, laid)) in panes.iter().zip(reliefs.iter().zip(&laid)) {
        let view = view.map(|view| flat(pane, view).truncate());
        let groups = groups_of(laid, relief);
        let groups = groups.into_iter().flat_map(|group| parted(group, laid, relief));
        found
            .extend(groups.filter_map(|group| {
                wiper_of(&shape_of(&group, laid, &parts, pane), pane, relief, view, end)
            }));
    }
    found
}

/// The panes a driver has before him.
fn panes_ahead(glass: &GlassOfCab, eyes: Vec3, end: End) -> Vec<usize> {
    let ahead = if end == End::Front { 1.0 } else { -1.0 };
    let panes = glass.panes.list().iter().enumerate();
    panes
        .filter(|(_, pane)| arms::is_ahead(pane, eyes, ahead))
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
fn is_named(name: &str) -> bool {
    let name = name.to_lowercase();
    let speaks = ["wyc", "wiper", "wisch", "wych"]
        .iter()
        .any(|word| name.contains(word));
    speaks
        && !["sw", "przel", "wipersw", "zawor", "zaw_"]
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

fn root(parents: &mut [u32], mut of: u32) -> u32 {
    while parents[of as usize] != of {
        parents[of as usize] = parents[parents[of as usize] as usize];
        of = parents[of as usize];
    }
    of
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
        if is_glass != in_glass || is_frame || is_of_frame(&part.submodel.name) {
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
        let mut known: HashMap<[i32; 3], u32> = HashMap::new();
        let mut parents: Vec<u32> = Vec::new();
        let corners: Vec<u32> = places
            .iter()
            .map(|place| {
                let key = (*place / JOINED).round().as_ivec3().to_array();
                *known.entry(key).or_insert_with(|| {
                    parents.push(parents.len() as u32);
                    parents.len() as u32 - 1
                })
            })
            .collect();
        let (triangles, _) = part.geometry.indices().as_chunks::<3>();
        for triangle in triangles {
            let [a, b, c] = triangle.map(|corner| root(&mut parents, corners[corner as usize]));
            parents[b as usize] = a;
            let c = root(&mut parents, c);
            parents[c as usize] = a;
        }
        let mut groups: HashMap<u32, Vec<(u32, [Vec3; 3])>> = HashMap::new();
        for (triangle, corner) in triangles.iter().zip(0..) {
            let group = root(&mut parents, corners[triangle[0] as usize]);
            let places = triangle.map(|corner| places[corner as usize]);
            groups.entry(group).or_default().push((corner, places));
        }
        let is_named = is_named(&part.submodel.name)
            || part
                .submodel
                .parent()
                .and_then(|parent| model.get(parent))
                .is_some_and(|parent| is_named(&parent.name));
        let mut groups: Vec<_> = groups
            .into_values()
            .filter(|triangles| triangles.len() <= MOST_TRIANGLES)
            .collect();
        groups.sort_by_key(|triangles| triangles[0].0);
        found.extend(groups.into_iter().map(|triangles| Part {
            model: number,
            submodel: part.id,
            is_named,
            triangles,
        }));
    }
    found
}

fn flat(pane: &Pane, place: Vec3) -> Vec3 {
    let from = place - pane.centre;
    Vec3::new(from.dot(pane.right), from.dot(pane.up), from.dot(pane.out))
}

fn is_over(pane: &Pane, place: Vec3) -> bool {
    let own = flat(pane, place);
    own.truncate().abs().cmple(pane.half).all() && own.z.abs() < pane.bent + NAMED_STANDS_OUT
}

/// A part as it lies on a pane.
struct Laid {
    /// Which part.
    part: usize,
    is_named: bool,
    /// Places on it: on the pane, and how far from the glass. Nothing for the latter beside the glass.
    grains: Vec<(Vec2, Option<f32>)>,
    /// The share of them over the glass.
    over: f32,
    low: Vec2,
    high: Vec2,
}

/// Looks at a part from a pane. Nothing if it isn't something which could be of a wiper of that pane.
fn lay(part: &Part, number: usize, pane: &Pane, relief: &Relief) -> Option<Laid> {
    let mut grains = Vec::new();
    let (mut low, mut high) = (Vec2::MAX, Vec2::MIN);
    let border = pane.half + BESIDE;
    let stands_out = if part.is_named {
        NAMED_STANDS_OUT
    } else {
        STANDS_OUT
    };
    for (_, corners) in &part.triangles {
        let corners = corners.map(|corner| flat(pane, corner));
        for corner in corners {
            let is_near = corner.truncate().abs().cmple(border).all()
                && corner.z > -pane.bent - 0.35
                && corner.z < pane.bent + stands_out + 0.1;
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
    let inside = over.iter().filter(|far| **far < -SINKS).count() as f32;
    let away = over.iter().filter(|far| **far > stands_out).count() as f32;
    if over.is_empty() || inside > over.len() as f32 * 0.08 || away > 0.0 {
        return None;
    }
    if is_hollow(&grains, low, high) {
        return None;
    }
    if part.is_named {
        return Some(laid(part, number, over.len() as f32 / count, grains, low, high));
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
    if flat && !is_line() {
        return None;
    }
    Some(laid(part, number, over.len() as f32 / count, grains, low, high))
}

fn laid(
    part: &Part,
    number: usize,
    over: f32,
    grains: Vec<(Vec2, Option<f32>)>,
    low: Vec2,
    high: Vec2,
) -> Laid {
    Laid {
        part: number,
        is_named: part.is_named,
        over,
        grains,
        low,
        high,
    }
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
    !own.is_named && share.max_element() > 0.7 && size.min_element() < 0.2 && is_along_edge(own, relief)
}

/// Whether a part alone could be the blade, or the blade with its arm.
fn is_seed(own: &Laid, relief: &Relief) -> bool {
    let share = if own.is_named { 0.15 } else { 0.3 };
    // a parked blade may lie there, but then its arm goes elsewhere
    if !own.is_named && is_along_edge(own, relief) {
        return false;
    }
    own.over > share
        && (own.high - own.low).max_element() > SHORTEST * 0.7
        && strip_of(&own.grains, relief).is_some()
}

/// Puts the parts together which touch each other, beginning with those which could be blades.
fn groups_of(laid: &[Laid], relief: &Relief) -> Vec<Vec<usize>> {
    let seeds: Vec<bool> = laid.iter().map(|own| is_seed(own, relief)).collect();
    let any_named = laid.iter().zip(&seeds).any(|(own, seed)| own.is_named && *seed);
    let mut cells: Vec<HashMap<[i32; 2], Vec<Vec2>>> = Vec::with_capacity(laid.len());
    for own in laid {
        let mut squares: HashMap<[i32; 2], Vec<Vec2>> = HashMap::new();
        for (place, _) in &own.grains {
            let key = (*place / TOUCH).floor().as_ivec2().to_array();
            squares.entry(key).or_default().push(*place);
        }
        cells.push(squares);
    }
    let touch = |a: usize, b: usize| {
        let gap = Vec2::splat(TOUCH);
        if laid[a].low.cmpgt(laid[b].high + gap).any() || laid[b].low.cmpgt(laid[a].high + gap).any() {
            return false;
        }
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
                            .any(|place| others.iter().any(|other| place.distance(*other) < TOUCH))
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

fn shape_of(group: &[usize], laid: &[Laid], parts: &[Part], pane: &Pane) -> Shape {
    let triangles = group.iter().flat_map(|own| {
        let part = &parts[laid[*own].part];
        part.triangles.iter().map(move |(number, corners)| {
            let corners = corners.map(|corner| flat(pane, corner));
            ((part.model, part.submodel, *number), corners)
        })
    });
    Shape {
        triangles: triangles.collect(),
        grains: group
            .iter()
            .flat_map(|own| laid[*own].grains.iter().copied())
            .collect(),
        is_named: group.iter().any(|own| laid[*own].is_named),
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
