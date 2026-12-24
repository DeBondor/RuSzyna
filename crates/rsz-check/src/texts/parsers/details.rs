// SPDX-License-Identifier: MPL-2.0
//! What this crate itself says of a fault. See [`super`].

use super::{Said, said};

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    // what this crate adds to a fault
    said(
        "detail.track-overturns",
        "limit {limit} km/h, but {vehicle} overturns at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "ograniczenie {limit} km/h, a <vehicle> wywraca się przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.track-climbs",
        "limit {limit} km/h, but {vehicle} climbs the rail at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "ograniczenie {limit} km/h, a <vehicle> wjeżdża na szynę przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.curve-overturns",
        "{vehicle} overturns at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "<vehicle> wywraca się przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.curve-climbs",
        "{vehicle} climbs the rail at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "<vehicle> wjeżdża na szynę przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.cant",
        "cant {first} / {last} mm at its ends",
        "przechyłka na końcach: {first} / {last} mm",
    ),
    said(
        "detail.cant-most",
        "cant {first} / {last} mm at its ends, {most} mm at most",
        "przechyłka na końcach: {first} / {last} mm, najwyżej {most} mm",
    ),
    said(
        "detail.tight",
        "radius {radius} m, limit {limit} km/h",
        "promień {radius} m, ograniczenie {limit} km/h",
    ),
    said(
        "detail.gap",
        "{gap} cm to the track \"{other}\", {height} cm of it in height; at {place}",
        "{gap} cm do toru „{other}”, w tym {height} cm w pionie; miejsce: {place}",
    ),
    said(
        "detail.kink",
        "{angle}° to the track \"{other}\"; at {place}",
        "{angle}° względem toru „{other}”; miejsce: {place}",
    ),
    said(
        "detail.folded",
        "goes back the way of the track \"{other}\", as if laid over it; at {place}",
        "biegnie z powrotem śladem toru „{other}”, jakby leżał na nim; miejsce: {place}",
    ),
    said(
        "detail.grade-jump",
        "{jump}‰ ({from}‰ to {to}‰) at the track \"{other}\"; at {place}",
        "{jump}‰ (z {from}‰ na {to}‰) przy torze „{other}”; miejsce: {place}",
    ),
    said(
        "detail.cant-jump",
        "{from} to {to} mm ({jump} mm) at the track \"{other}\"; at {place}",
        "z {from} na {to} mm ({jump} mm) przy torze „{other}”; miejsce: {place}",
    ),
    said(
        "detail.cant-ramp",
        "cant changes by {delta} mm over {length} m ({rate} mm/m)",
        "przechyłka zmienia się o {delta} mm na {length} m ({rate} mm/m)",
    ),
    said(
        "detail.foul",
        "{depth} m into the other way of switch \"{switch}\"",
        "{depth} m w skrajni drugiego kierunku zwrotnicy „{switch}”",
    ),
    said(
        "detail.no-file",
        "there is no such file",
        "nie ma takiego pliku",
    ),
    said(
        "detail.first",
        "{what}, first in {place}",
        "<what>, pierwszy raz w {place}",
    ),
    said(
        "detail.event",
        "the event \"{name}\"",
        "zdarzenie „{name}”",
    ),
    said(
        "detail.section",
        "the section \"{name}\"",
        "odcinek „{name}”",
    ),
    said(
        "detail.track",
        "the track \"{name}\"",
        "tor „{name}”",
    ),
    said(
        "detail.cell",
        "the memory cell \"{name}\"",
        "komórka pamięci „{name}”",
    ),
    said(
        "detail.launcher",
        "the event launcher \"{name}\"",
        "wyzwalacz zdarzeń „{name}”",
    ),
    said(
        "detail.trainset",
        "the trainset \"{name}\"",
        "skład „{name}”",
    ),
    said(
        "detail.vehicle",
        "the vehicle \"{name}\"",
        "pojazd „{name}”",
    ),
    said(
        "detail.nameless",
        "a {what} without a name",
        "<what> bez nazwy",
    ),
    said(
        "detail.event-model",
        "the event \"{name}\"; a model has this name",
        "zdarzenie „{name}”; taką nazwę ma model",
    ),
    said(
        "detail.no-track",
        "\"{name}\" isn't a track",
        "„{name}” nie jest torem",
    ),
];
