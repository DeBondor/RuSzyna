// SPDX-License-Identifier: MPL-2.0
//! Of finding the game, and of errors in general.

pub(super) const TEXTS: super::Table = &[
    ("plain", "{text}", "{text}"),
    ("error.io", "{path}: {reason}", "{path}: {reason}"),
    (
        "error.files",
        "A file can't be used: {reason}",
        "Nie można użyć pliku: {reason}",
    ),
    (
        "error.no_game",
        "No installation of MaSzyna is chosen yet. RuSzyna needs its sceneries and vehicles.",
        "Nie wybrano jeszcze instalacji MaSzyny. RuSzyna potrzebuje jej scenerii i pojazdów.",
    ),
    (
        "error.cancelled",
        "Cancelled. Nothing was changed.",
        "Anulowano. Nic nie zostało zmienione.",
    ),
    (
        "error.bad_request",
        "The launcher doesn't understand this request: {reason}",
        "Launcher nie rozumie tego żądania: {reason}",
    ),
    (
        "error.busy",
        "Another action with add-ons is still running. Wait until it ends.",
        "Trwa jeszcze inna operacja na dodatkach. Poczekaj na jej koniec.",
    ),
    (
        "error.no_folders",
        "The system doesn't say where a program may keep its files. Give a folder with --home.",
        "System nie podaje, gdzie program może trzymać swoje pliki. Podaj folder opcją --home.",
    ),
    (
        "error.newer_file",
        "{file} was written by a newer version of RuSzyna. Update the program.",
        "Plik {file} zapisała nowsza wersja RuSzyny. Zaktualizuj program.",
    ),
    (
        "error.broken_file",
        "{file} is damaged: {reason}. It was put aside as {aside}, and a new one was begun.",
        "Plik {file} jest uszkodzony: {reason}. Odłożono go jako {aside} i zaczęto nowy.",
    ),
    (
        "error.bad_file",
        "{file} can't be used: {reason}",
        "Nie można użyć pliku {file}: {reason}",
    ),
    (
        "find.not_a_game",
        "There is no MaSzyna in {path}. Choose the folder which has the folders \"scenery\" and \"dynamic\" in it.",
        "W {path} nie ma MaSzyny. Wybierz folder, w którym są foldery „scenery” i „dynamic”.",
    ),
    (
        "find.no_folder",
        "The folder {path} isn't there.",
        "Nie ma folderu {path}.",
    ),
    (
        "find.missing_folder",
        "The folder \"{folder}\" is missing or empty. The installation isn't whole: in Steam, use \"Verify integrity of game files\".",
        "Brak folderu „{folder}” lub jest pusty. Instalacja jest niepełna: w Steamie użyj „Sprawdź spójność plików gry”.",
    ),
    (
        "find.expected_folder",
        "The folder \"{folder}\" is missing or empty. One can drive, but some things will be missing.",
        "Brak folderu „{folder}” lub jest pusty. Da się jeździć, ale części rzeczy zabraknie.",
    ),
    (
        "find.no_weights",
        "The table of loads (data/load_weights.txt) is missing, so every unit of a load will weigh a tonne.",
        "Brak tabeli ładunków (data/load_weights.txt), więc każda jednostka ładunku będzie ważyć tonę.",
    ),
    (
        "find.no_sceneries",
        "There isn't a single scenery (.scn) in the folder \"scenery\".",
        "W folderze „scenery” nie ma żadnej scenerii (.scn).",
    ),
    (
        "find.no_program",
        "The original program isn't there. RuSzyna doesn't need it, only starting MaSzyna itself won't work.",
        "Nie ma oryginalnego programu. RuSzyna go nie potrzebuje, nie zadziała tylko uruchamianie samej MaSzyny.",
    ),
    (
        "error.in_game",
        "{path} is in the folder of the game, where nothing is written. Choose another place.",
        "{path} leży w folderze gry, a tam nic nie jest zapisywane. Wybierz inne miejsce.",
    ),
];
