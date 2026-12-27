// SPDX-License-Identifier: MPL-2.0
//! Of the sceneries and the vehicles.

pub(super) const TEXTS: super::Table = &[
    (
        "library.no_picture",
        "There is no picture {file}.",
        "Nie ma obrazka {file}.",
    ),
    (
        "library.bad_picture",
        "The picture {file} can't be read: {reason}",
        "Nie można odczytać obrazka {file}: {reason}",
    ),
    (
        "library.issue",
        "{layer}: {file} can't be used: {what}",
        "{layer}: nie można użyć {file}: {what}",
    ),
    (
        "issue.name",
        "its name isn't allowed ({reason})",
        "niedozwolona nazwa ({reason})",
    ),
    ("issue.not_unicode", "its name is damaged", "uszkodzona nazwa"),
    (
        "issue.unreadable",
        "it can't be opened ({reason})",
        "nie można otworzyć ({reason})",
    ),
    ("issue.link", "it is a link", "to dowiązanie"),
    (
        "issue.case_twin",
        "another file has the same name",
        "inny plik ma tę samą nazwę",
    ),
    (
        "library.no_timetable",
        "The timetable {name} can't be read: {reason}",
        "Nie można odczytać rozkładu {name}: {reason}",
    ),
    (
        "library.no_document",
        "There is no document {file}.",
        "Nie ma dokumentu {file}.",
    ),
    (
        "library.not_a_document",
        "{file} isn't a document, so it isn't opened.",
        "{file} nie jest dokumentem, więc nie zostanie otwarty.",
    ),
    (
        "library.no_vehicle",
        "There is no vehicle {id}.",
        "Nie ma pojazdu {id}.",
    ),
    (
        "library.no_skin",
        "The vehicle {id} has no skin {skin}.",
        "Pojazd {id} nie ma malowania {skin}.",
    ),
    (
        "kind.electric_locomotive",
        "Electric locomotives",
        "Lokomotywy elektryczne",
    ),
    (
        "kind.diesel_locomotive",
        "Diesel locomotives",
        "Lokomotywy spalinowe",
    ),
    ("kind.steam_locomotive", "Steam locomotives", "Parowozy"),
    ("kind.railcar", "Railcars", "Wagony motorowe i autobusy szynowe"),
    (
        "kind.electric_multiple_unit",
        "Electric multiple units",
        "Elektryczne zespoły trakcyjne",
    ),
    ("kind.utility", "Works vehicles", "Pojazdy robocze"),
    ("kind.draisine", "Draisines", "Drezyny"),
    ("kind.tram", "Trams", "Tramwaje"),
    ("kind.coach", "Coaches", "Wagony osobowe"),
    ("kind.carriage", "Wagons", "Wagony towarowe"),
    ("kind.truck", "Lorries", "Ciężarówki"),
    ("kind.bus", "Buses", "Autobusy"),
    ("kind.car", "Cars", "Samochody"),
    ("kind.human", "People", "Ludzie"),
    ("kind.animal", "Animals", "Zwierzęta"),
    ("kind.unknown", "Others", "Inne"),
    // what is being done
    (
        "work.library",
        "Reading sceneries and vehicles",
        "Wczytywanie scenerii i pojazdów",
    ),
    (
        "work.inspecting",
        "Looking into the archive",
        "Przeglądanie archiwum",
    ),
    ("work.unpacking", "Unpacking", "Rozpakowywanie"),
    ("work.finishing", "Finishing", "Kończenie"),
    (
        "work.verifying",
        "Reading the installed files",
        "Odczytywanie zainstalowanych plików",
    ),
    (
        "work.checking_vehicles",
        "Checking vehicles",
        "Sprawdzanie pojazdów",
    ),
    ("work.checking_models", "Checking models", "Sprawdzanie modeli"),
    (
        "work.checking_sceneries",
        "Checking sceneries",
        "Sprawdzanie scenerii",
    ),
    ("work.checking_tracks", "Checking tracks", "Sprawdzanie torów"),
    ("work.recording", "Reading the recording", "Odczytywanie nagrania"),
    (
        "work.checking_materials",
        "Checking materials",
        "Sprawdzanie materiałów",
    ),
    (
        "work.checking_textures",
        "Checking textures",
        "Sprawdzanie tekstur",
    ),
    (
        "work.applying",
        "Copying into the folder of the game",
        "Kopiowanie do folderu gry",
    ),
];
