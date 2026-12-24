// SPDX-License-Identifier: MPL-2.0
//! Texts of saved drives and of what is asked before a drive begins.

pub(super) const TEXTS: super::Table = &[
    ("saves.title", "Saved drives", "Zapisane jazdy"),
    ("saves.all", "Show all", "Pokaż wszystkie"),
    ("saves.fewer", "Show fewer", "Pokaż mniej"),
    ("saves.by_hand", "Saved by you", "Zapis ręczny"),
    ("saves.automatic", "Saved by the game", "Zapis automatyczny"),
    ("saves.go", "Go on", "Jedź dalej"),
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
    ("home.saved", "Your saved drive", "Twoja zapisana jazda"),
    ("home.saved.go", "Go on", "Jedź dalej"),
    (
        "live.question",
        "Ask the internet for the weather?",
        "Zapytać internet o pogodę?",
    ),
    (
        "live.body",
        "The game asks a weather service about the place of the scenery. The service learns that place to about a kilometre, and nothing about you. You can take the consent back in Settings, under General.",
        "Gra zapyta serwis pogodowy o miejsce scenerii. Serwis pozna to miejsce z dokładnością do około kilometra i niczego o Tobie. Zgodę możesz cofnąć w Ustawieniach, w części Ogólne.",
    ),
    ("live.yes", "I agree, set off", "Zgadzam się, ruszaj"),
    (
        "start.trouble",
        "The game may not start",
        "Gra może się nie uruchomić",
    ),
    ("start.anyway", "Try all the same", "Spróbuj mimo to"),
    ("ticket.realism", "Difficulty", "Poziom trudności"),
    ("ticket.realism.own", "Own rules", "Własne zasady"),
];
