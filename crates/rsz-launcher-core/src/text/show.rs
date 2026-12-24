// SPDX-License-Identifier: MPL-2.0
//! Of what the command line writes.

pub(super) const TEXTS: super::Table = &[
    ("show.more", "  ... and {count} more", "  ... i jeszcze {count}"),
    (
        "show.nothing",
        "There is nothing here yet.",
        "Nic tu jeszcze nie ma.",
    ),
    ("show.unknown", "unknown version", "nieznana wersja"),
    (
        "show.game",
        "MaSzyna: {path} ({version}), sceneries: {sceneries}",
        "MaSzyna: {path} ({version}), scenerie: {sceneries}",
    ),
    (
        "show.library",
        "Sceneries: {sceneries}, trains to drive: {trains}, vehicles: {vehicles}, skins: {skins} ({time} ms)",
        "Scenerie: {sceneries}, składy do prowadzenia: {trains}, pojazdy: {vehicles}, malowania: {skins} ({time} ms)",
    ),
    (
        "show.found",
        "Shown {shown} of {total}.",
        "Pokazano {shown} z {total}.",
    ),
    (
        "show.facts",
        "Mass {mass} t, length {length} m, {speed} km/h, {power} kW",
        "Masa {mass} t, długość {length} m, {speed} km/h, {power} kW",
    ),
    (
        "show.loads",
        "Loads: {loads}, at most {most}",
        "Ładunki: {loads}, najwyżej {most}",
    ),
    ("show.skins", "Skins:", "Malowania:"),
    ("show.runs_on", "The game runs on.", "Gra działa dalej."),
    (
        "show.left_folder",
        "The files from before are in {path}.",
        "Pliki sprzed zmian są w {path}.",
    ),
    (
        "show.imported",
        "Settings taken over: {count}, from: {files}",
        "Przejęte ustawienia: {count}, z: {files}",
    ),
    (
        "show.collision",
        "{key} is wanted by several: {actions}",
        "O {key} proszą naraz: {actions}",
    ),
    (
        "show.ready",
        "Nothing stands in the way of a start.",
        "Nic nie stoi na przeszkodzie uruchomieniu.",
    ),
    (
        "show.save",
        "{id}: {name}, {scenery}, {time}, {km} km",
        "{id}: {name}, {scenery}, {time}, {km} km",
    ),
    (
        "show.automatic",
        "saved by itself",
        "zapis automatyczny",
    ),
    (
        "show.unnamed",
        "saved by hand",
        "zapis ręczny",
    ),
    (
        "show.pad",
        "{name}: {state}",
        "{name}: {state}",
    ),
    (
        "show.connected",
        "connected",
        "podłączony",
    ),
    (
        "show.not_connected",
        "not connected",
        "niepodłączony",
    ),
    (
        "show.other_pads",
        "All other gamepads",
        "Wszystkie inne pady",
    ),
    (
        "show.desk",
        "Desk: {state}, port {port}, {baud} baud",
        "Pulpit: {state}, port {port}, {baud} bodów",
    ),
    (
        "show.head",
        "Head tracking: {state}, port {port}",
        "Śledzenie głowy: {state}, port {port}",
    ),
    (
        "show.motion",
        "Motion platform: {state}, {address}:{port}",
        "Platforma ruchowa: {state}, {address}:{port}",
    ),
    (
        "show.on",
        "on",
        "włączone",
    ),
    (
        "show.off",
        "off",
        "wyłączone",
    ),
    (
        "show.program",
        "RuSzyna {version}, {state}: {path}",
        "RuSzyna {version}, {state}: {path}",
    ),
    (
        "show.program.loose",
        "built from its sources",
        "zbudowana ze źródeł",
    ),
    (
        "show.program.portable",
        "unpacked, not installed",
        "rozpakowana, niezainstalowana",
    ),
    (
        "show.program.installed",
        "installed",
        "zainstalowana",
    ),
    (
        "show.program.previous",
        "One can go back to {version}.",
        "Można wrócić do {version}.",
    ),
    (
        "show.update",
        "RuSzyna {version}, commit {commit}, {size}",
        "RuSzyna {version}, commit {commit}, {size}",
    ),
    ("show.no_log", "There is no log yet.", "Nie ma jeszcze dziennika."),
    ("show.errors", "Errors: {count}", "Błędy: {count}"),
    (
        "show.started",
        "The game runs, process {process}.",
        "Gra działa, proces {process}.",
    ),
    (
        "show.invitation",
        "Code for friends: {code}. Link: {link}",
        "Kod dla znajomych: {code}. Link: {link}",
    ),
    (
        "show.host_asked",
        "The host is asked whether to let you in.",
        "Gospodarz jest pytany, czy cię wpuścić.",
    ),
    ("show.player", "Player: {name}", "Gracz: {name}"),
    ("show.home", "Files of the player: {path}", "Pliki gracza: {path}"),
    (
        "show.crash",
        "Last crash: {message} ({place})",
        "Ostatnia awaria: {message} ({place})",
    ),
    (
        "show.safe_mode",
        "The next start could do with a safe mode: --safe-mode {word}",
        "Następnemu uruchomieniu pomoże tryb awaryjny: --safe-mode {word}",
    ),
    ("show.from_addon", "From the add-on {id}.", "Z dodatku {id}."),
    (
        "show.train",
        "{number}. {name}: vehicles {vehicles}, {mass} t, {length} m",
        "{number}. {name}: pojazdy {vehicles}, {mass} t, {length} m",
    ),
    (
        "show.unknown_vehicles",
        "Vehicles which aren't installed: {count}",
        "Pojazdy, których nie zainstalowano: {count}",
    ),
    (
        "show.other_trains",
        "Trains of the computer: {count}",
        "Składy prowadzone przez komputer: {count}",
    ),
    (
        "show.figures",
        "Mass {mass} t, load {load} t, length {length} m, {speed} km/h, {power} kW",
        "Masa {mass} t, ładunek {load} t, długość {length} m, {speed} km/h, {power} kW",
    ),
    (
        "show.no_addons",
        "There are no add-ons. Install one with: ruszyna addon install <file>",
        "Nie ma dodatków. Zainstaluj dodatek poleceniem: ruszyna addon install <plik>",
    ),
    (
        "show.overlaps",
        "Files hidden by a later add-on: {hidden}. Shared without loss: {harmless}.",
        "Pliki przykryte przez późniejszy dodatek: {hidden}. Wspólne bez straty: {harmless}.",
    ),
    ("relation.new", "a new add-on", "nowy dodatek"),
    (
        "relation.update",
        "a newer version, installed is {from}",
        "nowsza wersja, zainstalowana jest {from}",
    ),
    ("relation.same", "the installed version", "zainstalowana wersja"),
    (
        "relation.downgrade",
        "an older version, installed is {from}",
        "starsza wersja, zainstalowana jest {from}",
    ),
    (
        "show.plan",
        "{kinds}; files: {files}, {size}",
        "{kinds}; pliki: {files}, {size}",
    ),
    ("show.sceneries", "Sceneries:", "Scenerie:"),
    ("show.vehicles", "Vehicles:", "Pojazdy:"),
    (
        "show.roots",
        "Several folders could be meant; choose one with --root:",
        "Pasuje kilka folderów; wybierz jeden opcją --root:",
    ),
    (
        "show.conflicts",
        "Files which are there already: {count}",
        "Pliki, które już są: {count}",
    ),
    (
        "show.script",
        "Script {path} ({language}, {size} bytes):",
        "Skrypt {path} ({language}, {size} bajtów):",
    ),
    (
        "show.script_consent",
        "The scripts above are programs of the author. Install them with --scripts-seen {mark}, or leave them out with --without-scripts.",
        "Skrypty powyżej to programy autora dodatku. Zainstaluj je opcją --scripts-seen {mark} albo pomiń opcją --without-scripts.",
    ),
    (
        "show.ended",
        "The game has ended after {minutes} min.",
        "Gra zakończyła się po {minutes} min.",
    ),
    (
        "show.classic_done",
        "The folder of the original has these add-ons already: {count}.",
        "Folder oryginalnej gry ma już te dodatki: {count}.",
    ),
    (
        "show.classic_plan",
        "Into the folder of the original would go {added} new files, and {replaced} would be replaced ({size}). Everything can be undone exactly.",
        "Do folderu oryginalnej gry trafiłoby {added} nowych plików, a {replaced} zostałoby zastąpionych ({size}). Wszystko da się dokładnie cofnąć.",
    ),
    (
        "show.merged",
        "Lists of skins to be put together:",
        "Listy malowań do połączenia:",
    ),
    ("show.scripts", "Scripts:", "Skrypty:"),
    (
        "show.consent",
        "Nothing was written. If you agree: ruszyna classic apply --write-to \"{path}\"",
        "Niczego nie zapisano. Jeśli się zgadzasz: ruszyna classic apply --write-to \"{path}\"",
    ),
    (
        "show.recordings",
        "Recordings: {count}, {size}. Kept are at most {most}, {most_size} together.",
        "Nagrania: {count}, {size}. Zachowywanych jest najwyżej {most}, łącznie {most_size}.",
    ),
    (
        "show.drive",
        "{km} km, {minutes} min on the move, {speed} km/h at most",
        "{km} km, {minutes} min jazdy, najwyżej {speed} km/h",
    ),
    ("show.mark", "Mark: {score}", "Ocena: {score}"),
    (
        "show.no_mark",
        "The drive was too short for a mark.",
        "Jazda była za krótka na ocenę.",
    ),
    ("show.by_quality", "by quality", "wg jakości"),
    (
        "show.series",
        "  {name}: {level}, {km} km, average mark {score}",
        "  {name}: {level}, {km} km, średnia ocena {score}",
    ),
    (
        "show.next_level",
        "      to {level}: {km} km and {drives} drives more, with an average mark of {score}",
        "      do poziomu {level}: jeszcze {km} km i {drives} jazd, przy średniej ocenie {score}",
    ),
    ("show.repair", "    {text}: {command}", "    {text}: {command}"),
];
