// SPDX-License-Identifier: MPL-2.0
//! Of the computer and of what is wrong with it or with the game.

pub(super) const TEXTS: super::Table = &[
    (
        "hardware.little_memory",
        "The computer has {size} of memory. Large sceneries need 8 GiB or more; choose small ones and low settings.",
        "Komputer ma {size} pamięci. Duże scenerie potrzebują co najmniej 8 GiB; wybieraj małe i niskie ustawienia.",
    ),
    (
        "hardware.no_driver",
        "There is no driver of a graphics card, so the processor would have to draw everything. Install the driver of the maker of the card.",
        "Nie ma sterownika karty graficznej, więc wszystko rysowałby procesor. Zainstaluj sterownik producenta karty.",
    ),
    (
        "driver.wont_start",
        "The game will not start on {card}. {why}",
        "Gra nie uruchomi się na karcie {card}. {why}",
    ),
    (
        "driver.other_card",
        "The game can't draw with {card}, so it has to use the other card. {why}",
        "Gra nie może rysować kartą {card}, więc musi używać drugiej. {why}",
    ),
    (
        "driver.unsupported",
        "{card} may work, but isn't supported any more. {why}",
        "{card} może działać, ale nie jest już wspierana. {why}",
    ),
    (
        "driver.warn",
        "{card} may give trouble. {why}",
        "{card} może sprawiać kłopoty. {why}",
    ),
    (
        "hardware.old_driver",
        "The driver of {card} is from {date}, about {years} years old. Look for a newer one: {page}",
        "Sterownik karty {card} jest z {date}, ma około {years} lat. Poszukaj nowszego: {page}",
    ),
    (
        "hardware.two_cards",
        "There are two graphics cards. The game should use {strong}; if it is slow, check in the settings of the system that it doesn't use {weak}.",
        "Są dwie karty graficzne. Gra powinna używać {strong}; jeśli działa wolno, sprawdź w ustawieniach systemu, czy nie używa {weak}.",
    ),
    (
        "hardware.weak_in_use",
        "The game was drawn by {weak}, though the computer has {strong}. Choose high performance for the game in the graphics settings of the system, and connect the screen to the stronger card.",
        "Grę rysowała karta {weak}, choć w komputerze jest {strong}. W ustawieniach grafiki systemu wybierz dla gry wysoką wydajność i podłącz ekran do mocniejszej karty.",
    ),
    (
        "crash.kept",
        "A report of the crash was kept under the id {id}. There is no personal data in it, and it is sent nowhere: you may read it and give it to whoever helps you.",
        "Raport o awarii zachowano pod numerem {id}. Nie ma w nim danych osobowych i nigdzie nie jest wysyłany: możesz go przeczytać i dać temu, kto ci pomaga.",
    ),
    (
        "crash.none",
        "There is no crash report {id}.",
        "Nie ma raportu o awarii {id}.",
    ),
    (
        "hardware.weak_card",
        "{card} is a part of the processor and shares its memory. Low settings suit it best.",
        "{card} jest częścią procesora i dzieli z nim pamięć. Najlepsze będą dla niej niskie ustawienia.",
    ),
    (
        "hardware.small_card",
        "{card} has {size} of memory. Limit the size of textures if pictures stutter.",
        "{card} ma {size} pamięci. Jeśli obraz się zacina, ogranicz rozmiar tekstur.",
    ),
    (
        "diagnosis.folders_in_game",
        "The files of the player lie inside of the folder of the game, {path}. Start the program with another --home.",
        "Pliki gracza leżą wewnątrz folderu gry, {path}. Uruchom program z innym --home.",
    ),
    (
        "diagnosis.classic",
        "The original MaSzyna: {problem}",
        "Oryginalna MaSzyna: {problem}",
    ),
    (
        "diagnosis.classic_unfinished",
        "Copying add-ons into the folder of the original MaSzyna was cut short. The folder can be put back exactly as it was.",
        "Kopiowanie dodatków do folderu oryginalnej MaSzyny zostało przerwane. Folder można przywrócić dokładnie do poprzedniego stanu.",
    ),
    (
        "diagnosis.classic_applied",
        "Since {at} the folder of the original MaSzyna has {count} files of add-ons. Take them out before looking for faults of the game itself.",
        "Od {at} w folderze oryginalnej MaSzyny jest {count} plików z dodatków. Wycofaj je, zanim zaczniesz szukać błędów samej gry.",
    ),
    (
        "diagnosis.classic_scenario",
        "A scenario with a changed train was left in the folder of the original MaSzyna.",
        "W folderze oryginalnej MaSzyny został scenariusz ze zmienionym składem.",
    ),
    (
        "diagnosis.no_room",
        "There is almost no room left on the disk with {path}: {free}. The game may fail to save anything.",
        "Na dysku z {path} prawie nie ma już miejsca: {free}. Gra może nie móc niczego zapisać.",
    ),
    (
        "diagnosis.little_room",
        "There is little room on the disk with {path}: {free}. Larger add-ons won't fit.",
        "Na dysku z {path} jest mało miejsca: {free}. Większe dodatki się nie zmieszczą.",
    ),
    (
        "diagnosis.overlaps",
        "{count} files of add-ons are hidden by those of other add-ons. The order of the add-ons decides which are seen.",
        "{count} plików z dodatków przykrywają inne dodatki. O tym, które widać, decyduje kolejność dodatków.",
    ),
    (
        "diagnosis.failed_start",
        "The game failed to start; failed runs in a row: {count}. The safe mode leaves out what usually is the reason.",
        "Gra nie zdołała się uruchomić; nieudane uruchomienia z rzędu: {count}. Tryb awaryjny pomija to, co zwykle jest przyczyną.",
    ),
    (
        "diagnosis.failed_run",
        "The game begun at {at} didn't end as it should.",
        "Gra rozpoczęta {at} nie zakończyła się prawidłowo.",
    ),
    (
        "diagnosis.driver_crashes",
        "The driver of the graphics card has crashed on some effects, which are left out now: {names}. A newer driver may help.",
        "Sterownik karty graficznej zawiesił się na niektórych efektach, więc są teraz pomijane: {names}. Może pomóc nowszy sterownik.",
    ),
    (
        "diagnosis.damaged",
        "Damaged files were put aside: {files}. If nothing is missing, they can be deleted.",
        "Odłożono uszkodzone pliki: {files}. Jeśli niczego nie brakuje, można je usunąć.",
    ),
    ("repair.enable_addon", "Switch {id} on", "Włącz {id}"),
    ("repair.disable_addon", "Switch {id} off", "Wyłącz {id}"),
    (
        "repair.uninstall_addon",
        "Remove {id} from the list",
        "Usuń {id} z listy",
    ),
    (
        "repair.undo_classic",
        "Put the folder of the original back",
        "Przywróć folder oryginalnej gry",
    ),
    (
        "repair.forget_driver_crashes",
        "Try the effects again",
        "Wypróbuj efekty ponownie",
    ),
    (
        "repair.forget_failures",
        "Forget the failed starts",
        "Zapomnij o nieudanych uruchomieniach",
    ),
    ("repair.clear_cache", "Delete the cache", "Usuń pamięć podręczną"),
    (
        "repair.remove_damaged",
        "Delete the damaged files",
        "Usuń uszkodzone pliki",
    ),
    ("effect.contact_shadows", "Contact shadows", "Cienie stykowe"),
    ("effect.scene", "Scene", "Scena"),
];
