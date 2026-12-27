// SPDX-License-Identifier: MPL-2.0
//! Texts of saved drives and of what is asked before a drive begins.

pub(super) const TEXTS: super::Table = &[
    ("saves.title", "Saved drives", "Zapisane jazdy"),
    ("saves.fewer", "Show fewer", "Pokaż mniej"),
    ("saves.by_hand", "Saved by you", "Zapis ręczny"),
    ("saves.automatic", "Saved by the game", "Zapis automatyczny"),
    ("saves.go.of", "Go on: {name}", "Jedź dalej: {name}"),
    ("saves.name", "Name of the saved drive", "Nazwa zapisanej jazdy"),
    (
        "saves.rename.of",
        "Give another name: {name}",
        "Zmień nazwę: {name}",
    ),
    ("saves.rename.yes", "Keep", "Zapisz"),
    (
        "saves.remove",
        "Delete this saved drive?",
        "Usunąć tę zapisaną jazdę?",
    ),
    (
        "saves.remove.body",
        "It can't be gone on with afterwards. Its line in the driving log stays.",
        "Potem nie będzie można jej kontynuować. Wpis w dzienniku jazd pozostanie.",
    ),
    ("saves.remove.yes", "Delete", "Usuń"),
    ("saves.remove.of", "Delete: {name}", "Usuń: {name}"),
    (
        "live.question",
        "Get the real weather from the internet?",
        "Pobrać prawdziwą pogodę z internetu?",
    ),
    (
        "live.body",
        "The game asks a weather service about the place of the scenery, to about a kilometre. The service also sees the address of your computer in the network, as every web page does.\n\nYou can take the consent back in Settings, under General.",
        "Gra zapyta serwis pogodowy o miejsce scenerii, z dokładnością do około kilometra. Serwis zobaczy też adres sieciowy komputera, jak każda strona internetowa.\n\nZgodę cofniesz w Ustawieniach, w części Ogólne.",
    ),
    ("live.yes", "I agree, set off", "Zgadzam się, ruszaj"),
    (
        "start.trouble",
        "The game may not start",
        "Gra może się nie uruchomić",
    ),
    ("start.anyway", "Try all the same", "Spróbuj mimo to"),
    (
        "start.train_long",
        "The train is too long for its track",
        "Skład jest za długi na ten tor",
    ),
    ("start.drive_on", "Drive all the same", "Jedź mimo to"),
    ("ticket.realism", "Difficulty", "Poziom trudności"),
    ("ticket.realism.own", "Own rules", "Własne zasady"),
    ("saves.all", "Show all {count}", "Pokaż wszystkie: {count}"),
];
