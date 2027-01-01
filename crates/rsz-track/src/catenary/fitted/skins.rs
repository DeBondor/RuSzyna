// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! The textures of the parts of a bracket. Empty: that of the model.

use super::super::cantilever::Placed;
use super::super::entry::SIGNS;
use super::super::scene::Catenary;
use super::job::Job;

/// The textures of fittings begin so, with how worn they are behind it.
const NET: &str = "siec_trakcyjna/siec";

fn is_net(skin: &str) -> bool {
    skin.starts_with(NET)
}

/// Of the fittings. Some entries have there the texture of the portal the bracket hangs on, and the plain name is an older one.
pub(super) fn fittings(skin: &str) -> &str {
    if is_net(skin) && skin.len() > NET.len() {
        skin
    } else {
        "siec_trakcyjna/siec_new"
    }
}

/// Of thimbles and crimps: as old as the wires.
pub(super) fn of_cords(state: i32) -> &'static str {
    match state {
        _ if state & 1 != 0 => "siec_trakcyjna/druty_osprzet_old",
        _ if state & 6 != 0 => "siec_trakcyjna/druty_osprzet_used",
        _ => "siec_trakcyjna/druty_osprzet_new",
    }
}

/// Of a part with an atlas of its own, as worn as the fittings.
pub(super) fn own_atlas(fittings: &str, skin: &str, plain: &str) -> String {
    let (folder, file) = fittings
        .rfind(['/', '\\'])
        .map_or(("", fittings), |at| fittings.split_at(at + 1));
    match file.strip_prefix("siec") {
        Some("") if !plain.is_empty() => format!("{folder}{plain}"),
        wear => format!("{folder}{skin}{}", wear.unwrap_or_default()),
    }
}

/// The name of another execution of a cast foundation, or of another texture of it: the last digit is its number.
pub(super) fn variant(name: &str, number: u32, of_model: bool) -> String {
    let before = if of_model { "-0" } else { "_" };
    let changed = name
        .strip_suffix(|last: char| last.is_ascii_digit())
        .filter(|rest| rest.ends_with(before));
    match changed {
        Some(rest) if (1..=4).contains(&number) => format!("{rest}{number}"),
        _ => name.to_owned(),
    }
}

fn of_pole(job: &Job<'_>, kind: &str) -> String {
    let entry = job.entry;
    if !entry.pole_skin.is_empty() {
        return entry.pole_skin.clone();
    }
    let Some(pole) = job.stock.catalogue.poles.get(kind) else {
        return String::new();
    };
    if pole.drop.is_empty() {
        return pole.skin.clone();
    }
    // what hangs under a portal looks as that does
    if !entry.skin.is_empty() && !is_net(&entry.skin) {
        return entry.skin.clone();
    }
    let portal = job
        .stock
        .portal_of(job.index)
        .map(|number| &job.line.gantries[number].1.skin);
    match portal.filter(|skin| !skin.is_empty()) {
        Some(skin) => skin.clone(),
        None if !is_net(&entry.file_skin) => entry.file_skin.clone(),
        None => String::new(),
    }
}

/// Of a part of a bracket.
pub(super) fn of_part(job: &Job<'_>, placed: &Placed) -> String {
    let entry = job.entry;
    let parts = &job.stock.catalogue;
    let of_sign = |name: &str, number: u32| {
        let sign = SIGNS.iter().find(|sign| sign.name == name);
        let skin = sign.and_then(|sign| {
            sign.skins
                .get((number.max(1) as usize - 1).min(sign.skins.len() - 1))
                .copied()
        });
        skin.unwrap_or_default().to_owned()
    };
    match placed.role.as_str() {
        "pole" => of_pole(job, &placed.part),
        "foundation" => {
            let pole = entry.pole.as_ref().and_then(|pole| parts.poles.get(&pole.kind));
            pole.map_or_else(String::new, |pole| {
                variant(&pole.foundation_skin, entry.foundation[1], false)
            })
        }
        "sign" => of_sign(&entry.sign, entry.signs[0].skin),
        "sign2" => of_sign(&entry.sign2, entry.signs[1].skin),
        _ => {
            let fittings = fittings(&entry.skin);
            match parts.parts.get(&placed.part).filter(|part| !part.skin.is_empty()) {
                Some(part) => own_atlas(fittings, &part.skin, &part.skin_default),
                None => fittings.to_owned(),
            }
        }
    }
}

/// Of a clamp under the beam of a portal: as what hangs there.
pub(super) fn of_beam(line: &Catenary, index: usize) -> String {
    let own = &line.suspensions[index].entry.skin;
    if !own.is_empty() && !is_net(own) {
        return own.clone();
    }
    let portal = line.stock().and_then(|stock| stock.portal_of(index));
    portal.map_or_else(String::new, |number| line.gantries[number].1.skin.clone())
}
