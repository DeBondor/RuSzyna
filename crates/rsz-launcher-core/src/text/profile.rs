// SPDX-License-Identifier: MPL-2.0
//! Of the player and the log of the drives.

pub(super) const TEXTS: super::Table = &[
    (
        "profile.no_drive",
        "There is no drive {id} in the log.",
        "W dzienniku nie ma jazdy {id}.",
    ),
    ("qualification.none", "none yet", "jeszcze żadne"),
    ("qualification.trainee", "trainee", "praktykant"),
    ("qualification.driver", "driver", "maszynista"),
    ("qualification.instructor", "instructor", "instruktor"),
    ("export.title", "Driving log", "Dziennik jazd"),
    (
        "export.sum",
        "Drives: {drives}. Distance: {kilometres} km. Time: {time} h.",
        "Jazdy: {drives}. Droga: {kilometres} km. Czas: {time} h.",
    ),
    (
        "export.punctuality",
        "On time at {share} % of {stops} stops (less than 6 minutes late).",
        "Punktualnie na {share} % z {stops} postojów (opóźnienie poniżej 6 minut).",
    ),
    ("export.began", "Beginning (UTC)", "Początek (UTC)"),
    ("export.time", "Time", "Czas"),
    ("export.scenery", "Scenery", "Sceneria"),
    ("export.train", "Train", "Pociąg"),
    ("export.vehicle", "Series", "Seria"),
    ("export.drives", "Drives", "Jazdy"),
    ("export.kilometres", "Kilometres", "Kilometry"),
    ("export.level", "Qualification", "Uprawnienia"),
    ("export.on_time", "On time", "Punktualnie"),
    ("export.mistakes", "Mistakes", "Błędy"),
    ("export.score", "Mark", "Ocena"),
    ("export.crashed", "crash", "wypadek"),
    (
        "export.signals",
        "signals at danger passed: {count}",
        "minięte sygnały „Stój”: {count}",
    ),
    (
        "export.speeding",
        "too fast for {seconds} s",
        "za szybko przez {seconds} s",
    ),
    (
        "export.emergency",
        "emergency brakings: {count}",
        "hamowania nagłe: {count}",
    ),
    (
        "export.couplings",
        "hard couplings: {count}",
        "twarde sprzęganie: {count}",
    ),
    (
        "export.protection",
        "brakings of the train protection: {count}",
        "hamowania od czuwaka lub SHP: {count}",
    ),
    ("export.jolts", "jolts: {count}", "szarpnięcia: {count}"),
    (
        "export.hard_brakings",
        "hard brakings: {count}",
        "gwałtowne hamowania: {count}",
    ),
    ("profile.nameless", "Driver", "Maszynista"),
    (
        "profile.no_log",
        "Of the drive {id} only its line in the log is known, so there are no details to show.",
        "O jeździe {id} wiadomo tylko tyle, ile jest w dzienniku, więc nie ma szczegółów do pokazania.",
    ),
    (
        "recordings.none",
        "There is no recording {name}.",
        "Nie ma nagrania {name}.",
    ),
    (
        "recordings.broken",
        "The recording {name} can't be read: {reason}",
        "Nie można odczytać nagrania {name}: {reason}",
    ),
];
