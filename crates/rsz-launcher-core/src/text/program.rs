// SPDX-License-Identifier: MPL-2.0
//! Of RuSzyna as a program: installing, updating, removing.

pub(super) const TEXTS: super::Table = &[
    ("work.installing", "Installing RuSzyna", "Instalowanie RuSzyny"),
    (
        "program.bad_package",
        "The list of files of the package can't be used: {reason}",
        "Nie można użyć listy plików paczki: {reason}",
    ),
    (
        "program.not_a_package",
        "{path} isn't a package of RuSzyna. Take the zip as it was downloaded, or its unpacked folder.",
        "{path} nie jest paczką RuSzyny. Wskaż pobrany plik zip albo jego rozpakowany folder.",
    ),
    (
        "program.other_system",
        "This package is for another system ({os}, {arch}).",
        "Ta paczka jest dla innego systemu ({os}, {arch}).",
    ),
    (
        "program.damaged",
        "{file} in the package is damaged. Download it again.",
        "Plik {file} w paczce jest uszkodzony. Pobierz ją jeszcze raz.",
    ),
    (
        "program.registry",
        "The system couldn't be told of RuSzyna: {reason}",
        "Nie udało się zgłosić RuSzyny w systemie: {reason}",
    ),
    (
        "program.not_installed",
        "This RuSzyna isn't installed but only unpacked, or built from its sources.",
        "Ta RuSzyna nie jest zainstalowana, tylko rozpakowana albo zbudowana ze źródeł.",
    ),
    (
        "program.not_released",
        "This RuSzyna was built from its sources, so it isn't updated from here.",
        "Ta RuSzyna jest zbudowana ze źródeł, więc nie aktualizuje się jej stąd.",
    ),
    (
        "program.busy",
        "Another window of RuSzyna is changing its files. Wait a moment and try again.",
        "Pliki RuSzyny zmienia właśnie inne jej okno. Poczekaj chwilę i spróbuj ponownie.",
    ),
    (
        "work.fetching_update",
        "Downloading the new version",
        "Pobieranie nowej wersji",
    ),
    (
        "updates.no_answer",
        "GitHub couldn't be asked for a newer version: {reason}",
        "Nie udało się sprawdzić na GitHubie, czy jest nowsza wersja: {reason}",
    ),
    (
        "updates.not_fetched",
        "RuSzyna {version} couldn't be downloaded: {reason}",
        "Nie udało się pobrać RuSzyny {version}: {reason}",
    ),
    (
        "updates.damaged",
        "RuSzyna {version} arrived damaged and was deleted. Nothing was changed; try again.",
        "Pobrana RuSzyna {version} jest uszkodzona i została usunięta. Nic nie zmieniono, spróbuj ponownie.",
    ),
    (
        "updates.none",
        "There is no newer version to put in.",
        "Nie ma nowszej wersji do wgrania.",
    ),
    (
        "updates.busy",
        "Another window of RuSzyna is downloading the new version.",
        "Nową wersję pobiera już inne okno RuSzyny.",
    ),
    (
        "updates.by_hand",
        "On this system the new version is taken from its page: {page}",
        "W tym systemie nową wersję trzeba pobrać ze strony: {page}",
    ),
    (
        "program.no_place",
        "On this system RuSzyna isn't installed from here.",
        "W tym systemie RuSzyny nie instaluje się stąd.",
    ),
    (
        "program.no_application",
        "This isn't the number of an application at Discord.",
        "To nie jest numer aplikacji na Discordzie.",
    ),
    (
        "program.folder_taken",
        "There are files in {path} already. Choose an empty folder.",
        "W {path} są już jakieś pliki. Wybierz pusty folder.",
    ),
    (
        "program.no_room",
        "There is too little room for {path}: {needed} are needed and {free} are free.",
        "Za mało miejsca na {path}: potrzeba {needed}, wolne jest {free}.",
    ),
    (
        "program.in_the_way",
        "{path} isn't of RuSzyna and is in the way of the new version. Nothing was changed.",
        "{path} nie należy do RuSzyny i przeszkadza nowej wersji. Niczego nie zmieniono.",
    ),
    (
        "program.no_previous",
        "There is no version to go back to.",
        "Nie ma wersji, do której można wrócić.",
    ),
    (
        "program.cut_short",
        "An update was cut short. The version from before it is back.",
        "Aktualizacja została przerwana. Przywrócono poprzednią wersję.",
    ),
    (
        "program.playing",
        "The game runs. Close it first.",
        "Gra jest uruchomiona. Najpierw ją zamknij.",
    ),
    (
        "program.left",
        "RuSzyna is removed. Files which aren't of it stayed in {path}: {count}.",
        "RuSzyna została usunięta. W {path} pozostały pliki, które do niej nie należą: {count}.",
    ),
    (
        "program.aside",
        "RuSzyna is removed. A program of it still runs and was put here: {programs}. Delete it when the launcher is closed.",
        "RuSzyna została usunięta. Jej program jeszcze działa i został przeniesiony tutaj: {programs}. Usuń go po zamknięciu launchera.",
    ),
    (
        "program.left_and_aside",
        "RuSzyna is removed. Files which aren't of it stayed in {path}: {count}. A program of it still runs and was put here: {programs}. Delete it when the launcher is closed.",
        "RuSzyna została usunięta. W {path} pozostały pliki, które do niej nie należą: {count}. Jej program jeszcze działa i został przeniesiony tutaj: {programs}. Usuń go po zamknięciu launchera.",
    ),
    (
        "program.removed",
        "RuSzyna is removed from this computer.",
        "RuSzyna została usunięta z tego komputera.",
    ),
];
