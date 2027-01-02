// SPDX-License-Identifier: MPL-2.0
//! Texts of installing, updating and removing RuSzyna.

pub(super) const TEXTS: super::Table = &[
    (
        "program.title",
        "RuSzyna on this computer",
        "RuSzyna na tym komputerze",
    ),
    (
        "program.installed",
        "Version {version}, installed",
        "Wersja {version}, zainstalowana",
    ),
    (
        "program.portable",
        "Version {version}, unpacked but not installed",
        "Wersja {version}, rozpakowana, ale niezainstalowana",
    ),
    (
        "program.loose",
        "Version {version}, built from its sources",
        "Wersja {version}, zbudowana ze źródeł",
    ),
    ("program.working", "Copying the files", "Kopiowanie plików"),
    (
        "program.install.about",
        "It works from here, too. Installed into {folder} it gets shortcuts, and opens the invitations of friends. No rights of an administrator are needed.",
        "Działa też stąd. Po instalacji w {folder} dostanie skróty i będzie otwierać zaproszenia od znajomych. Uprawnienia administratora nie są potrzebne.",
    ),
    (
        "program.desktop",
        "A shortcut on the desktop, too",
        "Skrót także na pulpicie",
    ),
    ("program.install", "Install", "Zainstaluj"),
    ("program.install.name", "Installation", "Instalacja"),
    ("program.updates", "Update", "Aktualizacja"),
    ("program.removal", "Removal of RuSzyna", "Usunięcie RuSzyny"),
    (
        "program.install.done",
        "RuSzyna {version} is installed",
        "RuSzyna {version} jest zainstalowana",
    ),
    (
        "program.updated",
        "RuSzyna is {version} now",
        "RuSzyna ma teraz wersję {version}",
    ),
    (
        "program.rolled_back",
        "RuSzyna is {version} again",
        "RuSzyna ma znów wersję {version}",
    ),
    (
        "program.restart.body",
        "It is in {folder}. This window still belongs to the version from before.",
        "Jest w {folder}. To okno należy jeszcze do poprzedniej wersji.",
    ),
    ("program.restart", "Open the new one", "Otwórz nową"),
    (
        "program.no_link",
        "ruszyna:// links don't open this RuSzyna.",
        "Linki ruszyna:// nie otwierają tej RuSzyny.",
    ),
    ("program.update", "Update from a file", "Aktualizuj z pliku"),
    ("updates.look", "Look for a newer version", "Sprawdź aktualizacje"),
    ("updates.looking", "Asking GitHub", "Sprawdzam na GitHubie"),
    ("updates.take", "Update", "Zaktualizuj"),
    ("updates.news", "What's new", "Co nowego"),
    (
        "updates.known.nothing",
        "Not looked for a newer version yet.",
        "Jeszcze nie sprawdzano, czy jest nowsza wersja.",
    ),
    (
        "updates.known.newest",
        "This is the newest version. Last looked: {day}.",
        "To najnowsza wersja. Ostatnie sprawdzenie: {day}.",
    ),
    (
        "updates.known.offer",
        "There is {version} to download, {size}.",
        "Jest wersja {version} do pobrania, {size}.",
    ),
    (
        "updates.known.ready",
        "{version} is downloaded and can be put in.",
        "Wersja {version} jest pobrana i gotowa do wgrania.",
    ),
    (
        "updates.known.declined",
        "There is {version}, which you went back from. It isn't put in by itself.",
        "Jest wersja {version}, z której wróciłeś do starszej. Nie wgra się automatycznie.",
    ),
    (
        "updates.newest",
        "You have the newest version.",
        "Masz najnowszą wersję.",
    ),
    ("updates.there", "New: {version}", "Nowa wersja {version}"),
    (
        "updates.fetching",
        "Downloading {version}: {part}",
        "Pobieranie {version}: {part}",
    ),
    (
        "updates.on_its_way",
        "Downloading the new version",
        "Pobieranie nowej wersji",
    ),
    (
        "updates.waits",
        "RuSzyna {version} is downloaded. It is put in when you open the launcher the next time.",
        "RuSzyna {version} jest pobrana. Wgra się przy następnym otwarciu launchera.",
    ),
    (
        "updates.body",
        "The launcher downloads {size}, closes and opens again. The version from before stays, so you can go back to it in the settings. Older saved drives may not open in the new one.",
        "Launcher pobierze {size}, zamknie się i otworzy ponownie. Poprzednia wersja zostanie, więc możesz do niej wrócić w ustawieniach. Starsze zapisy jazd mogą się w nowej nie otworzyć.",
    ),
    (
        "updates.body.ready",
        "It is downloaded already. The launcher closes and opens again. The version from before stays, so you can go back to it in the settings. Older saved drives may not open in the new one.",
        "Jest już pobrana. Launcher zamknie się i otworzy ponownie. Poprzednia wersja zostanie, więc możesz do niej wrócić w ustawieniach. Starsze zapisy jazd mogą się w nowej nie otworzyć.",
    ),
    ("updates.yes", "Update now", "Zaktualizuj teraz"),
    (
        "updates.playing",
        "End the drive first, then update.",
        "Najpierw zakończ jazdę, potem zaktualizuj.",
    ),
    ("updates.installing", "Updating RuSzyna", "Aktualizuję RuSzynę"),
    (
        "updates.installed",
        "RuSzyna was updated to {version}. You can go back in the settings.",
        "RuSzyna zaktualizowała się do {version}. W ustawieniach możesz wrócić do poprzedniej.",
    ),
    (
        "updates.not_opened",
        "The new version is in its place, but {path} doesn't open: {reason}. Close the launcher and open it again.",
        "Nowa wersja jest wgrana, ale {path} się nie otwiera: {reason}. Zamknij launcher i otwórz go ponownie.",
    ),
    (
        "program.update.newer",
        "Update to {version}?",
        "Zaktualizować do wersji {version}?",
    ),
    (
        "program.update.same",
        "Put {version} in once more?",
        "Wgrać ponownie wersję {version}?",
    ),
    (
        "program.update.older",
        "Go to the older {version}?",
        "Przejść na starszą wersję {version}?",
    ),
    (
        "program.update.body",
        "{size}, made from {commit}. The files are checked against the list in the package, but nobody can tell who made it: take only a file from where you trust it.",
        "{size}, zbudowana z {commit}. Pliki zostaną porównane z listą w paczce, ale nie da się sprawdzić, kto ją zrobił: bierz plik tylko z zaufanego miejsca.",
    ),
    ("program.update.yes", "Update", "Aktualizuj"),
    ("program.roll_back", "Go back to {version}", "Wróć do {version}"),
    ("program.remove", "Remove", "Usuń program"),
    (
        "program.remove.files",
        "Remove with my files",
        "Usuń razem z moimi plikami",
    ),
    ("program.remove.only", "Remove RuSzyna?", "Usunąć RuSzynę?"),
    (
        "program.remove.only.body",
        "The program, its shortcuts and links go. Your saved drives, settings, trains and add-ons stay for another time.",
        "Zniknie program, jego skróty i linki. Zapisane jazdy, ustawienia, składy i dodatki zostaną na później.",
    ),
    (
        "program.remove.all",
        "Remove RuSzyna and all your files?",
        "Usunąć RuSzynę i wszystkie Twoje pliki?",
    ),
    (
        "program.remove.all.body",
        "Saved drives, settings, keys, the driving log, trains, recordings and add-ons are deleted, too. They can't be brought back. The folder of MaSzyna is put back as it was.",
        "Usunięte zostaną też zapisane jazdy, ustawienia, klawisze, dziennik, składy, nagrania i dodatki. Nie da się ich odzyskać. Folder MaSzyny wróci do poprzedniego stanu.",
    ),
    ("program.remove.yes", "Remove", "Usuń"),
    ("program.gone", "Goodbye", "Do widzenia"),
    ("program.close", "Close the launcher", "Zamknij launcher"),
];
