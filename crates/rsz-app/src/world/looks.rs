// SPDX-License-Identifier: MPL-2.0
//! What any world says of its things when they are looked at, the light of headlights, and where the player begins.

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{End, InstanceId, Pose, TrackId, VehicleId};
use rsz_launcher_core::text::Message;
use rsz_scenery::TrackKind;
use rsz_track::Network;
use rsz_vehicle_def::cab::Shows;

use crate::content::Content;
use crate::content::vehicle::VehicleKind;
use crate::text::{plain, say, say_with};
use crate::world::Start;
use crate::world::scene::SceneLamp;

/// A vehicle one can begin in or beside.
#[derive(Clone, Copy, Debug)]
pub struct Stand<'s> {
    /// Its number.
    pub id: VehicleId,
    /// Its name.
    pub name: &'s str,
    /// Its files.
    pub kind: &'s VehicleKind,
    /// Where it is.
    pub pose: Pose,
    /// The cab somebody drives it from: 1 the front one, 2 the rear one.
    pub driver: Option<u8>,
}

/// Where the player begins: in the cab they asked for, or on foot where the scenery has its first camera, or beside the first train.
pub fn start(content: &Content, vehicles: &[Stand<'_>], vehicle: Option<&str>, on_foot: bool) -> Start {
    if let Some(name) = vehicle.filter(|_| !on_foot) {
        let found = vehicles
            .iter()
            .find(|stand| stand.name.eq_ignore_ascii_case(name));
        if let Some(stand) = found {
            return Start::Cab(stand.id, stand.driver.unwrap_or(1));
        }
        tracing::warn!("there is no vehicle {name} to begin in");
    }
    if let Some(camera) = content.cameras().into_values().next()
        && camera.position != DVec3::ZERO
    {
        let (position, yaw, _) = crate::content::places::camera_view(&camera);
        return Start::OnFoot { position, yaw };
    }
    let driven = vehicles.iter().find(|stand| stand.driver.is_some());
    if let Some(stand) = driven.or(vehicles.first()) {
        let pose = stand.pose;
        // beside its head, looking along it, not at a wall
        let ahead = if stand.driver == Some(2) { -1.0 } else { 1.0 };
        let corner = DVec3::new(stand.kind.cross().0 * 0.5, 0.0, ahead * stand.kind.length() * 0.5);
        let position = pose.to_parent(corner + DVec3::new(2.6, 1.7, ahead * 3.0));
        let ahead = pose.position - position;
        return Start::OnFoot {
            position,
            yaw: ahead.x.atan2(ahead.z),
        };
    }
    let place = content
        .network
        .tracks()
        .first()
        .map_or(DVec3::ZERO, |track| track.middle);
    Start::OnFoot {
        position: place + DVec3::new(4.0, 1.7, 0.0),
        yaw: 0.0,
    }
}

/// What there is to say of a kind of vehicles.
pub fn vehicle(kind: &VehicleKind, load: Option<(&str, f32)>) -> Vec<Message> {
    let body = &kind.def.fiz.body;
    let mut facts = vec![say_with(
        "look.type",
        &[("type", &kind.type_name.to_uppercase().replace('_', " "))],
    )];
    let length = format!("{:.1}", kind.length());
    let mass = format!("{:.0}", body.empty_mass / 1000.0);
    let mut measures = if mass == "0" {
        // a definition may not say it
        say_with("look.length", &[("length", &length)])
    } else {
        say_with("look.measures", &[("length", &length), ("mass", &mass)])
    };
    measures.pl = measures.pl.replace(&length, &length.replace('.', ","));
    facts.push(measures);
    if body.max_speed > 0.0 {
        facts.push(say_with(
            "look.top_speed",
            &[("speed", &format!("{:.0}", body.max_speed))],
        ));
    }
    if let Some((load, count)) = load {
        let count = format!("{count:.0}");
        facts.push(say_with("look.load", &[("load", load), ("count", &count)]));
    }
    facts
}

/// Which vehicle of its train it is; the first one is 0.
pub fn place_in_train(place: usize, all: usize) -> Message {
    let (place, all) = ((place + 1).to_string(), all.to_string());
    say_with("look.in_train", &[("place", &place), ("all", &all)])
}

/// The name of a track and what there is to say of it.
pub fn track(network: &Network, id: TrackId) -> Option<(Message, Vec<Message>)> {
    let track = network.track(id)?;
    let name = match &track.name {
        Some(name) => plain(&**name),
        None => say("look.track"),
    };
    let mut facts = Vec::new();
    let speed = network.velocity(id);
    if speed > 0.0 {
        facts.push(say_with("look.limit", &[("speed", &format!("{speed:.0}"))]));
    }
    if track.kind == TrackKind::Switch {
        let set = network.state(id).set & 1;
        facts.push(say(if set == 0 {
            "look.switch_main"
        } else {
            "look.switch_branch"
        }));
    }
    Some((name, facts))
}

/// The name of a model of the scenery with lamps, as a signal, and how many of them are lit. `lights` are its lamps now, if they differ from
/// the scenery. Nothing of the others: their names are those the author gave them for himself.
pub fn model(content: &Content, id: InstanceId, lights: Option<&[f32]>) -> Option<(Message, Vec<Message>)> {
    let place = content.places.models.get(id.index())?;
    let lights = lights
        .unwrap_or(&place.lights)
        .iter()
        .map(|state| state.abs() >= 1.0);
    let (all, lit) = (lights.len(), lights.filter(|is_lit| *is_lit).count());
    if all == 0 {
        return None;
    }
    let name = match &place.name {
        Some(name) => plain(&**name),
        None => plain(place.path.as_deref()?.rsplit('/').next().unwrap_or_default()),
    };
    let facts = say_with(
        "look.lamps",
        &[("lit", &lit.to_string()), ("all", &all.to_string())],
    );
    Some((name, vec![facts]))
}

/// What a control does, by the command a click on it gives. A needle has none, and only a cab in use can tell of it.
pub fn control(kind: &VehicleKind, submodel: &str) -> Option<Message> {
    let Shows::Control(control) = kind.control_at(submodel)? else {
        return None;
    };
    let [left, right] = rsz_input::cab_control(&control.key())?;
    let command = left.or(right)?;
    // "the train brake: its place" is the train brake
    let text = |language| {
        let name = command.text(language).name;
        name.split(':').next().unwrap_or(name).to_owned()
    };
    Some(in_both(text))
}

/// A text which every language has of its own.
pub fn in_both(text: impl Fn(rsz_input::Language) -> String) -> Message {
    Message {
        pl: text(rsz_input::Language::Polish),
        en: text(rsz_input::Language::English),
        ..plain("")
    }
}

/// How strong each headlight of an end is, 1 for each of three usual ones (`light_array::update`, `renderlight.factor`): all of them get brighter
/// by their number. `multiplier` is that of the dimmer of the vehicle.
pub fn headlight_strength(lit: usize, multiplier: f32, is_dimmed: bool) -> f32 {
    let dimmed = if is_dimmed { 0.5 } else { 1.0 };
    lit as f32 / 3.0 * multiplier.max(0.0) * dimmed
}

/// The light of the lamps at the head of a train: the left one, the right one and the one high up. `strength` is 1 for the usual one.
pub fn headlights(kind: &VehicleKind, end: End, strength: f32) -> [SceneLamp; 3] {
    let sign = end.sign();
    let along = kind.length() * 0.5 + 0.1;
    let places = [(0.85, 1.7), (-0.85, 1.7), (0.0, 3.6)];
    let lamps = &kind.def.fiz.lights.headlights;
    // the glass of the lamps is what colours the light of a bulb, which is this warm itself
    let glass = Vec3::new(lamps.red as f32, lamps.green as f32, lamps.blue as f32) / 255.0;
    let colour = Vec3::new(1.0, 0.86, 0.62) * glass.clamp(Vec3::ZERO, Vec3::ONE).powf(2.2);
    places.map(|(x, y)| SceneLamp {
        position: DVec3::new(x, y, along * sign),
        direction: Some(Vec3::new(0.0, -0.025, sign as f32)),
        colour: colour * 0.45 * strength,
        range: 250.0,
        angle: 0.32,
        beam: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headlights_get_brighter_by_their_number_and_weaker_dimmed() {
        assert_eq!(headlight_strength(3, 1.0, false), 1.0);
        assert!((headlight_strength(3, 0.6, true) - 0.3).abs() < 1e-6);
        // the high beams burn beside the others, at their own multiplier
        assert!(headlight_strength(5, 2.8, false) > 4.0);
        assert_eq!(headlight_strength(0, 1.0, false), 0.0);
    }
}
