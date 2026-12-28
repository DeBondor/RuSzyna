// SPDX-License-Identifier: MPL-2.0
//! Of starting a game, and of what became of it.

pub(super) const TEXTS: super::Table = &[
    (
        "play.left_out",
        "The graphics driver has crashed on some effects before, so the game leaves them out: {names}. \"Help\" can switch them on again.",
        "Sterownik karty graficznej padł kiedyś na niektórych efektach, więc gra je pomija: {names}. W „Pomocy” można je przywrócić.",
    ),
    (
        "saves.none",
        "There is no saved drive {id}.",
        "Nie ma zapisanej jazdy {id}.",
    ),
    (
        "saves.damaged",
        "The file of this drive is damaged or cut off, so one can't go on with it.",
        "Plik tej jazdy jest uszkodzony lub ucięty, więc nie da się jej kontynuować.",
    ),
    (
        "saves.format",
        "This drive was saved by a version of the game with another format ({version}).",
        "Tę jazdę zapisała wersja gry, która używa innego formatu ({version}).",
    ),
    (
        "play.no_scenery",
        "There is no scenery {file}.",
        "Nie ma scenerii {file}.",
    ),
    (
        "play.no_place",
        "Choose which train of the scenery your train takes the place of.",
        "Wybierz, w miejscu którego pociągu scenerii ma stanąć twój skład.",
    ),
    (
        "play.no_vehicle",
        "There is no vehicle \"{name}\" in {file}.",
        "W {file} nie ma pojazdu „{name}”.",
    ),
    (
        "play.packed",
        "{file} is there only in a packed form, so its trains can't be changed. Start it as it is.",
        "{file} jest tylko w postaci spakowanej, więc jej pociągów nie da się zmienić. Uruchom ją bez zmian.",
    ),
    (
        "play.open_session",
        "Everybody who has the code can come in at once. Set a password or let the game ask you if you don't want that.",
        "Każdy, kto ma kod, wejdzie od razu. Jeśli tego nie chcesz, ustaw hasło albo włącz pytanie o zgodę.",
    ),
    (
        "play.live_weather",
        "For the weather of now the game asks a weather service on the internet about the place of the scenery.",
        "Aby poznać obecną pogodę, gra zapyta serwis pogodowy w internecie o miejsce scenerii.",
    ),
    (
        "play.no_classic",
        "There is no program of the original MaSzyna in {path}.",
        "W {path} nie ma programu oryginalnej MaSzyny.",
    ),
    (
        "play.not_applied",
        "{file} comes from an add-on, which the original MaSzyna doesn't see. Apply the add-ons to its folder first.",
        "{file} pochodzi z dodatku, którego oryginalna MaSzyna nie widzi. Najpierw zastosuj dodatki w jej folderze.",
    ),
    (
        "play.no_program",
        "The program of the game isn't beside the launcher. Install RuSzyna again.",
        "Obok launchera nie ma programu gry. Zainstaluj RuSzynę ponownie.",
    ),
    (
        "play.no_wine",
        "The original MaSzyna is a program for Windows. Install Wine to start it on this system.",
        "Oryginalna MaSzyna jest programem dla Windowsa. Aby uruchomić ją w tym systemie, zainstaluj Wine.",
    ),
    (
        "play.not_started",
        "{path} can't be started: {reason}. An antivirus may have stopped it.",
        "Nie można uruchomić {path}: {reason}. Mógł go zatrzymać antywirus.",
    ),
    (
        "play.lost",
        "The launcher has lost sight of the game: {reason}",
        "Launcher stracił grę z oczu: {reason}",
    ),
    (
        "play.died",
        "The game ended before its time without a word. The log may tell more.",
        "Gra zakończyła się przed czasem bez słowa. Więcej może być w dzienniku.",
    ),
    (
        "play.too_soon",
        "The game ended right after its start. The log may tell why.",
        "Gra zakończyła się tuż po uruchomieniu. Przyczyna może być w dzienniku.",
    ),
    (
        "play.try_safe_mode",
        "Try the safe mode: the game starts with low settings, and your own ones stay as they are.",
        "Spróbuj trybu bezpiecznego: gra ruszy z niskimi ustawieniami, a twoje pozostaną bez zmian.",
    ),
    (
        "classic.other_processor",
        "{file} is made for another kind of processor.",
        "{file} jest zbudowany dla innego rodzaju procesora.",
    ),
    (
        "classic.no_runtime",
        "Libraries of Microsoft are missing: {files}. Install them from https://aka.ms/vs/17/release/vc_redist.x64.exe",
        "Brakuje bibliotek Microsoftu: {files}. Zainstaluj je z https://aka.ms/vs/17/release/vc_redist.x64.exe",
    ),
    (
        "classic.not_a_program",
        "{file} isn't a program for this system.",
        "{file} nie jest programem dla tego systemu.",
    ),
    (
        "classic.no_avx2",
        "The processor has no AVX2, which this program needs. Take a build with \"noavx2\" in its name, or RuSzyna.",
        "Procesor nie ma AVX2, którego ten program wymaga. Weź wydanie z „noavx2” w nazwie albo RuSzynę.",
    ),
    (
        "classic.no_consent",
        "Nothing was changed: writing into {path} needs your consent.",
        "Nic nie zmieniono: zapis w {path} wymaga twojej zgody.",
    ),
    (
        "classic.busy",
        "Another program of RuSzyna is changing the folder of the game right now. Try again in a moment.",
        "Inny program RuSzyny właśnie zmienia folder gry. Spróbuj ponownie za chwilę.",
    ),
    (
        "classic.bad_journal",
        "The record of the changes to the folder of the game is damaged at line {line} ({reason}). Nothing was touched. \"Verify integrity of game files\" in Steam brings the game back.",
        "Zapis zmian w folderze gry jest uszkodzony w wierszu {line} ({reason}). Niczego nie ruszono. „Sprawdź spójność plików gry” w Steamie przywróci grę.",
    ),
    (
        "classic.game_gone",
        "The game which was changed isn't in {path} now. Connect the disk it is on, or choose its new folder in the settings if you moved it, and try again.",
        "Gry, w której były zmiany, nie ma teraz w {path}. Podłącz jej dysk albo, jeśli została przeniesiona, wskaż jej nowy folder w ustawieniach, i spróbuj ponownie.",
    ),
    (
        "classic.undone",
        "The folder of the game is as it was: {removed} files removed, {restored} put back.",
        "Folder gry jest taki jak przedtem: usunięto {removed} plików, przywrócono {restored}.",
    ),
    (
        "classic.undone_but",
        "{removed} files removed, {restored} put back. {left} were changed by somebody else since and stay as they are.",
        "Usunięto {removed} plików, przywrócono {restored}. {left} zmienił od tego czasu ktoś inny i zostają bez zmian.",
    ),
    (
        "classic.link",
        "{path} is a link to another place. Nothing is written through links.",
        "{path} jest dowiązaniem do innego miejsca. Przez dowiązania nic nie jest zapisywane.",
    ),
    (
        "classic.scripts",
        "The add-ons have {count} programs in Python or Lua. The original MaSzyna runs them with all your rights, so apply only add-ons you trust.",
        "Dodatki mają {count} programów w Pythonie lub Lua. Oryginalna MaSzyna uruchamia je z pełnią twoich uprawnień, więc stosuj tylko zaufane dodatki.",
    ),
    (
        "classic.earlier",
        "The add-ons applied before will be taken out first, so the numbers may be a little different.",
        "Najpierw zostaną wycofane wcześniej zastosowane dodatki, więc liczby mogą się trochę różnić.",
    ),
    (
        "classic.no_space",
        "There is too little room on the disk of the game: {needed} are needed and {free} are free.",
        "Na dysku gry jest za mało miejsca: potrzeba {needed}, wolne jest {free}.",
    ),
    (
        "exit.library_missing",
        "The program didn't start: a library is missing. Install the Visual C++ runtime from https://aka.ms/vs/17/release/vc_redist.x64.exe",
        "Program nie ruszył: brakuje biblioteki. Zainstaluj środowisko Visual C++ z https://aka.ms/vs/17/release/vc_redist.x64.exe",
    ),
    (
        "exit.library_too_old",
        "The program didn't start: a library is too old. Install the current Visual C++ runtime from https://aka.ms/vs/17/release/vc_redist.x64.exe",
        "Program nie ruszył: biblioteka jest za stara. Zainstaluj nowe środowisko Visual C++ z https://aka.ms/vs/17/release/vc_redist.x64.exe",
    ),
    (
        "exit.library_wrong",
        "The program didn't start: one of its libraries is damaged or made for another processor. Verify the files of the game.",
        "Program nie ruszył: jedna z bibliotek jest uszkodzona lub przeznaczona dla innego procesora. Sprawdź spójność plików gry.",
    ),
    (
        "exit.library_failed",
        "The program didn't start: a library failed at its beginning. An antivirus or an overlay may be the reason.",
        "Program nie ruszył: biblioteka zawiodła przy starcie. Przyczyną może być antywirus lub nakładka na gry.",
    ),
    (
        "exit.instruction",
        "The processor doesn't know an instruction of the program. It is made for newer processors.",
        "Procesor nie zna instrukcji użytej w programie. Program zbudowano dla nowszych procesorów.",
    ),
    (
        "exit.check_failed",
        "The program stopped itself after an error inside it ({code}).",
        "Program sam się zatrzymał po wewnętrznym błędzie ({code}).",
    ),
    (
        "exit.memory",
        "The program crashed: it used memory which isn't its own ({code}). Often it is an add-on or the driver of the graphics card.",
        "Program padł: użył nie swojej pamięci ({code}). Często winny jest dodatek albo sterownik karty graficznej.",
    ),
    (
        "exit.stack",
        "The program crashed: too many nested steps.",
        "Program padł: za wiele zagnieżdżonych kroków.",
    ),
    (
        "exit.heap",
        "The program crashed: its memory was damaged.",
        "Program padł: uszkodzona została jego pamięć.",
    ),
    (
        "exit.killed",
        "The program was closed from outside.",
        "Program został zamknięty z zewnątrz.",
    ),
    (
        "exit.crash",
        "The program crashed ({code}).",
        "Program padł ({code}).",
    ),
    (
        "exit.code",
        "The program ended with an error ({code}).",
        "Program zakończył się błędem ({code}).",
    ),
    (
        "classic.not_up_to_date",
        "The add-ons in the folder of the original aren't those which are switched on now. Apply them again if you need them.",
        "Dodatki w folderze oryginalnej gry nie są tymi, które są teraz włączone. Zastosuj je ponownie, jeśli są potrzebne.",
    ),
];
