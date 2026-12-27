// SPDX-License-Identifier: MPL-2.0
//! Of the side views of vehicles.

pub(super) const TEXTS: super::Table = &[
    (
        "portrait.bad_wish",
        "A side view can't be drawn from this: {what}.",
        "Z tego nie da się narysować widoku z boku: {what}.",
    ),
    (
        "portrait.playing",
        "Vehicles aren't drawn while the game runs.",
        "Podczas gry pojazdy nie są rysowane.",
    ),
    (
        "portrait.not_started",
        "The program which draws vehicles can't be started: {reason}",
        "Nie można uruchomić programu rysującego pojazdy: {reason}",
    ),
    (
        "portrait.crashed",
        "The program which draws vehicles crashed on this one.",
        "Program rysujący pojazdy zawiesił się na tym pojeździe.",
    ),
    (
        "portrait.too_slow",
        "Drawing this vehicle takes too long.",
        "Rysowanie tego pojazdu trwa zbyt długo.",
    ),
    (
        "portrait.given_up",
        "The program which draws vehicles keeps crashing. It is tried again when the launcher is started anew.",
        "Program rysujący pojazdy ciągle się zawiesza. Następna próba po ponownym uruchomieniu launchera.",
    ),
];
