// SPDX-License-Identifier: MPL-2.0
//! Of the add-ons. Most of what is said of them comes from `rsz-addon` and `rsz-check`.

pub(super) const TEXTS: super::Table = &[
    (
        "addons.bad_place",
        "\"{place}\" is no folder of the game: {reason}",
        "„{place}” nie jest folderem gry: {reason}",
    ),
    (
        "addons.without_scripts",
        "Installed without its scripts ({count}). Screens and signs they draw stay dark. Install the archive again with the scripts to have them.",
        "Zainstalowano bez skryptów ({count}). Ekrany i tablice, które one rysują, pozostają ciemne. Aby działały, zainstaluj archiwum jeszcze raz, razem ze skryptami.",
    ),
    (
        "addons.other_scripts",
        "{file} has other scripts than those which were shown. Look at it again before installing it.",
        "{file} ma inne skrypty niż te, które pokazano. Obejrzyj je ponownie przed instalacją.",
    ),
    (
        "addons.rebuilt",
        "The list of add-ons was damaged and was made again. All of them are switched off; switch on those you want.",
        "Lista dodatków była uszkodzona i powstała na nowo. Wszystkie są wyłączone; włącz te, których chcesz używać.",
    ),
    (
        "addons.discarded",
        "Leftovers of installations which were cut short have been removed: {count}.",
        "Usunięto pozostałości po przerwanych instalacjach: {count}.",
    ),
    (
        "addons.file_missing",
        "{file} is gone.",
        "Pliku {file} już nie ma.",
    ),
    (
        "addons.file_changed",
        "{file} was changed.",
        "Plik {file} został zmieniony.",
    ),
    (
        "addons.file_added",
        "{file} doesn't belong to the add-on.",
        "{file} nie należy do dodatku.",
    ),
    (
        "addons.file_gone",
        "{file} was the same in the game, but the game has it no longer.",
        "Plik {file} był taki sam w grze, ale gra już go nie ma.",
    ),
    (
        "addons.no_check",
        "The check can't be done: {reason}",
        "Nie można przeprowadzić sprawdzenia: {reason}",
    ),
    (
        "addons.check_stopped",
        "The check was stopped, so there may be more.",
        "Sprawdzenie zostało przerwane, więc może być tego więcej.",
    ),
    (
        "addons.check_files",
        "{count} files aren't as they were installed. Install the add-on again from its archive.",
        "Pliki inne niż po instalacji: {count}. Zainstaluj dodatek ponownie z jego archiwum.",
    ),
    (
        "addons.check_faults",
        "The files are whole, but faults in them: {faults}, warnings: {warnings}. Its author can repair them.",
        "Pliki są nienaruszone, ale są w nich błędy: {faults} i ostrzeżenia: {warnings}. Może je naprawić autor.",
    ),
    (
        "addons.check_game",
        "Faults in the files of the game: {faults}, warnings: {warnings}. Some are usual even in a whole installation.",
        "Błędy w plikach gry: {faults}, ostrzeżenia: {warnings}. Część z nich jest zwykła nawet w pełnej instalacji.",
    ),
    (
        "addons.check_warnings",
        "The files are whole. Small things which could be better: {warnings}.",
        "Pliki są nienaruszone. Drobne rzeczy do poprawy: {warnings}.",
    ),
    (
        "addons.check_good",
        "Everything is in order.",
        "Wszystko jest w porządku.",
    ),
];
