// SPDX-License-Identifier: MPL-2.0
//! The texts of the game, by keys, in English and Polish. They are messages of `rsz-launcher-core`, so that both programs speak
//! alike.

use rsz_launcher_core::text::Message;

mod inspect;
mod portrait;
mod rays;
mod windows;

/// The message of a key. One without a text shows its key.
pub fn say(key: &str) -> Message {
    say_with(key, &[])
}

/// The message of a key with values in the places named `{so}`.
pub fn say_with(key: &str, values: &[(&str, &str)]) -> Message {
    let found = all().find(|(own, ..)| *own == key);
    debug_assert!(found.is_some(), "no text for the key {key}");
    let (en, pl) = found.map_or((key, key), |(_, en, pl)| (*en, *pl));
    let fill = |text: &str| {
        values.iter().fold(text.to_owned(), |text, (name, value)| {
            text.replace(&format!("{{{name}}}"), value)
        })
    };
    Message {
        key: key.to_owned(),
        pl: fill(pl),
        en: fill(en),
    }
}

/// The message of a key with a bilingual message put into `{name}`.
pub fn say_with_message(key: &str, name: &str, value: &Message) -> Message {
    let found = all().find(|(own, ..)| *own == key);
    debug_assert!(found.is_some(), "no text for the key {key}");
    let (en, pl) = found.map_or((key, key), |(_, en, pl)| (*en, *pl));
    let slot = format!("{{{name}}}");
    Message {
        key: key.to_owned(),
        pl: pl.replace(&slot, &value.pl),
        en: en.replace(&slot, &value.en),
    }
}

/// A text which is the same in both languages: a name.
pub fn plain(text: impl Into<String>) -> Message {
    Message::plain(text)
}

/// All texts of the game.
fn all() -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str)> {
    TEXTS
        .iter()
        .chain(windows::TEXTS)
        .chain(inspect::TEXTS)
        .chain(portrait::TEXTS)
        .chain(rays::TEXTS)
}

/// Key, English, Polish.
const TEXTS: &[(&str, &str, &str)] = &[
    // loading
    ("loading.files", "Listing the files", "Przeglądanie plików"),
    ("loading.scenery", "Reading the scenery", "Wczytywanie scenerii"),
    (
        "loading.tracks",
        "Joining tracks and wires",
        "Łączenie torów i sieci",
    ),
    (
        "loading.materials",
        "Looking for materials",
        "Wyszukiwanie materiałów",
    ),
    ("loading.vehicles", "Reading the vehicles", "Wczytywanie pojazdów"),
    (
        "loading.world",
        "Putting the trains on the tracks",
        "Ustawianie pociągów na torach",
    ),
    (
        "loading.surroundings",
        "Building the surroundings",
        "Budowanie najbliższej okolicy",
    ),
    ("loading.cancel", "Cancel", "Przerwij"),
    // pause
    ("pause.resume", "Back to the game", "Wróć do gry"),
    ("pause.weather", "Time and weather", "Czas i pogoda"),
    ("pause.settings", "Settings", "Ustawienia"),
    ("pause.keys", "Keys", "Klawisze"),
    ("pause.credits", "About the game", "O grze"),
    ("pause.quit", "Leave the game", "Wyjdź z gry"),
    ("quit.title", "Leave the game?", "Wyjść z gry?"),
    (
        "quit.text",
        "What happened in this scenery isn't saved.",
        "To, co wydarzyło się w tej scenerii, nie zostanie zapisane.",
    ),
    ("quit.stay", "Stay", "Zostań"),
    ("quit.leave", "Leave", "Wyjdź"),
    // Discord: what friends see there, and who comes from there
    ("discord.loads", "Loading the scenery", "Wczytuje scenerię"),
    ("discord.walks", "On foot by the line", "Pieszo przy torach"),
    ("discord.rides", "On board as a passenger", "Jedzie jako pasażer"),
    ("discord.shunter", "Shunter", "Manewrowy"),
    ("discord.conductor", "Conductor", "Kierownik pociągu"),
    ("discord.dispatcher", "Signaller", "Dyżurny ruchu"),
    ("discord.stands", "Standing", "Stoi"),
    ("discord.at_station", "At a station", "Na stacji"),
    (
        "discord.leaves",
        "{station}, leaves {time}",
        "{station}, odjazd {time}",
    ),
    ("discord.limit", "limit {speed} km/h", "dozwolone {speed} km/h"),
    ("discord.together", "{count} together", "razem: {count}"),
    ("discord.pause", "Paused", "Pauza"),
    (
        "discord.asks",
        "{name} asks in Discord to join you. Answer: Shift+F2",
        "{name} prosi na Discordzie o dołączenie. Odpowiedź: Shift+F2",
    ),
    (
        "discord.asks_in",
        "{name} asks in Discord to join",
        "{name} prosi na Discordzie o dołączenie",
    ),
    (
        "discord.wrong",
        "Discord gave no way to a session of RuSzyna",
        "Zaproszenie z Discorda nie prowadzi do sesji RuSzyny",
    ),
    ("invited.title", "Go to the session?", "Dołączyć do sesji?"),
    (
        "invited.text",
        "You chose somebody's session in Discord. What happened in this scenery isn't saved.",
        "Wybrano czyjąś sesję w Discordzie. To, co wydarzyło się w tej scenerii, nie zostanie zapisane.",
    ),
    (
        "invited.unsaved",
        "You chose somebody's session in Discord. This drive ends when you go there.",
        "Wybrano czyjąś sesję w Discordzie. Ta jazda się skończy, gdy tam przejdziesz.",
    ),
    (
        "invited.lead",
        "You chose somebody's session in Discord. Your own session ends for everybody when you go there.",
        "Wybrano czyjąś sesję w Discordzie. Twoja sesja skończy się wtedy dla wszystkich.",
    ),
    (
        "invited.visit",
        "You chose another session in Discord. You leave this one when you go there.",
        "Wybrano inną sesję w Discordzie. Przejście tam oznacza opuszczenie tej.",
    ),
    ("invited.save", "Save and go", "Zapisz i dołącz"),
    ("invited.go", "Go", "Dołącz"),
    // settings
    ("settings.title", "Settings", "Ustawienia"),
    ("settings.search", "Search", "Szukaj"),
    ("settings.reset", "All as at first", "Przywróć domyślne"),
    ("settings.advanced", "Advanced", "Zaawansowane"),
    ("settings.by_quality", "by quality", "wg jakości"),
    ("settings.on", "Yes", "Tak"),
    ("settings.off", "No", "Nie"),
    ("settings.default_device", "Default device", "Urządzenie domyślne"),
    // keys
    ("keys.walking", "On foot", "Pieszo"),
    ("keys.driving", "At the controls", "Za pulpitem"),
    ("keys.search", "Action or key", "Czynność lub klawisz"),
    ("keys.layout", "Layout", "Układ"),
    ("keys.press", "Press a key…", "Naciśnij klawisz…"),
    (
        "keys.nothing",
        "There is no such action.",
        "Nie ma takiej czynności.",
    ),
    ("keys.taken_title", "This key is taken", "Ten klawisz jest zajęty"),
    (
        "keys.taken",
        "{key} already does: {actions}. What should happen?",
        "{key} służy już do: {actions}. Co zrobić?",
    ),
    ("keys.take", "Take it", "Zabierz"),
    ("keys.share", "For both", "Dla obu"),
    ("keys.leave", "Leave it", "Zostaw"),
    // credits
    (
        "credits.what",
        "A free railway simulator. Its source code is under the Mozilla Public License 2.0.",
        "Darmowy symulator kolei. Jego kod źródłowy jest na licencji Mozilla Public License 2.0.",
    ),
    (
        "credits.engine",
        "The engine is a port of the engine of MaSzyna, the work of many people over more than twenty years. RuSzyna is a work \
         of its own and isn't affiliated with the MaSzyna team.",
        "Silnik jest przeniesieniem silnika MaSzyny, dzieła wielu osób z ponad dwudziestu lat. RuSzyna jest osobnym projektem, \
         niezwiązanym z zespołem MaSzyny.",
    ),
    (
        "credits.content",
        "Sceneries, vehicles and sounds of an installation of MaSzyna belong to their authors. RuSzyna reads them and changes \
         nothing.",
        "Scenerie, pojazdy i dźwięki z instalacji MaSzyny należą do ich autorów. RuSzyna tylko je odczytuje i niczego w nich nie \
         zmienia.",
    ),
    (
        "credits.own_world",
        "Testowo, its vehicles and the sounds of steps, wind and rain were made for RuSzyna.",
        "Testowo, jego pojazdy oraz odgłosy kroków, wiatru i deszczu powstały dla RuSzyny.",
    ),
    ("credits.climate", "Climate", "Klimat"),
    ("credits.live", "Live weather", "Pogoda na żywo"),
    ("credits.stars", "Stars", "Gwiazdy"),
    (
        "credits.stars_text",
        "The Yale Bright Star Catalogue, 5th revised edition (D. Hoffleit, W. H. Warren Jr., 1991).",
        "Katalog jasnych gwiazd Yale, wydanie 5. poprawione (D. Hoffleit, W. H. Warren Jr., 1991).",
    ),
    ("credits.font", "Letters", "Czcionka"),
    (
        "credits.font_text",
        "Instrument Sans, and Sofia Sans for letters it lacks. SIL Open Font License 1.1, the licences are below.",
        "Instrument Sans, a dla brakujących w niej liter Sofia Sans. SIL Open Font License 1.1, licencje poniżej.",
    ),
    ("credits.libraries", "Libraries", "Biblioteki"),
    (
        "credits.libraries_text",
        "The libraries the program is built with and their licences are listed in THIRD-PARTY.txt beside it.",
        "Biblioteki, z których zbudowano program, i ich licencje wymienia plik THIRD-PARTY.txt obok niego.",
    ),
    // time and weather
    ("weather.title", "Time and weather", "Czas i pogoda"),
    ("weather.clock", "Time", "Godzina"),
    ("weather.day", "Day", "Dzień"),
    ("weather.kind", "Weather", "Pogoda"),
    ("weather.speed", "Speed of time", "Szybkość czasu"),
    ("weather.change", "The weather changes", "Zmiana pogody"),
    ("weather.at_once", "at once", "od razu"),
    ("weather.minute", "within a minute", "w minutę"),
    ("weather.ten_minutes", "within 10 minutes", "w 10 minut"),
    ("weather.hour", "within an hour", "w godzinę"),
    ("weather.temperature", "Temperature", "Temperatura"),
    ("weather.report", "A METAR report", "Depesza METAR"),
    ("weather.set", "Set", "Ustaw"),
    (
        "weather.now",
        "Now: wind {wind} m/s, clouds {clouds} %, sight {sight} km, snow {snow} cm.",
        "Teraz: wiatr {wind} m/s, zachmurzenie {clouds} %, widoczność {sight} km, śnieg {snow} cm.",
    ),
    (
        "weather.not_understood",
        "This isn't a weather report.",
        "To nie jest opis pogody.",
    ),
    (
        "weather.clock_locked",
        "The clock is that of your computer while the weather is that of now: it can't be set, and the time can't go faster.",
        "Przy pogodzie na żywo zegar gry idzie z zegarem komputera: nie można go przestawić ani przyspieszyć czasu.",
    ),
    (
        "weather.half_understood",
        "Some words of the report mean nothing and were passed over.",
        "Niektóre słowa depeszy nic nie znaczą i zostały pominięte.",
    ),
    (
        "weather.live.now",
        "The weather there is now",
        "Pogoda, jaka jest teraz",
    ),
    (
        "weather.live.stop",
        "No longer follow the weather of now",
        "Nie śledź już obecnej pogody",
    ),
    (
        "weather.live.question",
        "For this the game asks the service Open-Meteo.com over the internet, now and every five minutes. It tells it where the scenery \
         lies, to about a kilometre, and nothing about you. Do you agree?",
        "Gra zapyta o nią przez internet serwis Open-Meteo.com, teraz i co pięć minut. Poda mu położenie scenerii z dokładnością do \
         około kilometra i nic o tobie. Czy się zgadzasz?",
    ),
    ("weather.live.allow", "I agree", "Zgadzam się"),
    ("weather.live.refuse", "No", "Nie"),
    (
        "weather.live.no_place",
        "This scenery doesn't say where on the map it lies.",
        "Ta sceneria nie podaje, gdzie leży na mapie.",
    ),
    (
        "weather.live.waiting",
        "The report is on its way.",
        "Czekam na doniesienie.",
    ),
    (
        "weather.live.failed",
        "There is no report, the game asks again in a minute: {reason}",
        "Nie ma doniesienia, gra zapyta ponownie za minutę: {reason}",
    ),
    ("weather.preset.typical", "Average", "Przeciętna"),
    ("weather.preset.fair", "Fair", "Pogodnie"),
    ("weather.preset.overcast", "Overcast", "Pochmurno"),
    ("weather.preset.precipitation", "Rain or snow", "Opady"),
    ("weather.preset.showers", "Showers", "Przelotne opady"),
    ("weather.preset.storm", "Thunderstorm", "Burza"),
    ("weather.preset.fog", "Fog", "Mgła"),
    ("weather.preset.frost", "Frost", "Mróz"),
    ("weather.preset.thaw", "Thaw", "Odwilż"),
    ("weather.preset.blizzard", "Blizzard", "Śnieżyca"),
    ("weather.preset.gale", "Gale", "Wichura"),
    ("weather.preset.heat", "Heat", "Upał"),
    // over the picture
    ("use.sit", "Sit down", "Usiądź"),
    ("use.stand", "Stand up", "Wstań"),
    ("use.open", "Open", "Otwórz"),
    ("use.close", "Close", "Zamknij"),
    ("hint.wipers", "Switch on the wipers", "Włącz wycieraczki"),
    (
        "say.head",
        "This is now the middle of the view.",
        "To jest teraz środek widoku.",
    ),
    (
        "say.headset",
        "The game is in the headset: {name}.",
        "Gra jest w goglach: {name}.",
    ),
    (
        "say.no_headset",
        "There is no headset: {reason}. The game stays in the window.",
        "Nie ma gogli: {reason}. Gra zostaje w oknie.",
    ),
    (
        "headset.no_runtime",
        "OpenXR isn't installed or doesn't run",
        "OpenXR nie jest zainstalowany albo nie działa",
    ),
    ("headset.none", "none is connected", "żadne nie są podłączone"),
    (
        "headset.graphics",
        "it can't be used with this graphics card",
        "nie da się ich użyć z tą kartą graficzną",
    ),
    (
        "say.headset_lost",
        "The headset is gone. The game goes on in the window; the next start looks for the headset again.",
        "Połączenie z goglami zniknęło. Gra toczy się dalej w oknie; następne uruchomienie poszuka gogli od nowa.",
    ),
    (
        "say.headset_next",
        "The headset will be used from the next start of the game.",
        "Gogle zadziałają od następnego uruchomienia gry.",
    ),
    ("view.eyes", "From your eyes", "Z Twoich oczu"),
    ("view.behind", "From behind you", "Zza pleców"),
    ("view.orbit", "Around the vehicle", "Wokół pojazdu"),
    ("view.above", "From above", "Z góry"),
    ("view.coupling", "At the coupling", "Przy sprzęgu"),
    ("view.trackside", "From the trackside", "Znad toru"),
    ("view.free", "Free camera", "Wolna kamera"),
    ("say.picture", "Saved: {file}", "Zapisano: {file}"),
    (
        "say.no_picture",
        "The picture can't be saved: {reason}",
        "Nie można zapisać zdjęcia: {reason}",
    ),
    (
        "say.place_kept",
        "Place {number} is kept.",
        "Zapamiętano miejsce {number}.",
    ),
    (
        "say.scripts_missing",
        "Screens of this cab are dark, a script isn't there: {script}. An add-on was installed without its scripts: install it again with them.",
        "Część ekranów tej kabiny jest ciemna, bo brakuje skryptu: {script}. Dodatek zainstalowano bez skryptów: zainstaluj go jeszcze raz razem z nimi.",
    ),
    (
        "say.card_lost",
        "The graphics card stopped and was started again.",
        "Karta graficzna przestała odpowiadać i została uruchomiona ponownie.",
    ),
    (
        "say.card_full",
        "The graphics card has run out of memory. Some textures will be less sharp from now on.",
        "Karcie graficznej zabrakło pamięci. Część tekstur będzie od teraz mniej ostra.",
    ),
    (
        "say.left_out",
        "Left out after a driver crash: {names}. Pause or Settings can try them again.",
        "Pominięto po awarii sterownika: {names}. W pauzie lub ustawieniach można wypróbować je ponownie.",
    ),
    (
        "say.effects_retried",
        "Trying the left-out effects again.",
        "Ponowna próba włączenia pominiętych efektów.",
    ),
    (
        "guard.left_out",
        "Left out after a driver crash: {names}.",
        "Pominięto po awarii sterownika: {names}.",
    ),
    ("guard.retry", "Try the effects again", "Wypróbuj efekty ponownie"),
    // what is looked at
    ("look.track", "Track", "Tor"),
    (
        "look.limit",
        "Speed limit {speed} km/h",
        "Ograniczenie {speed} km/h",
    ),
    ("look.switch_main", "Set straight", "Ustawiona na wprost"),
    ("look.switch_branch", "Set aside", "Ustawiona na bok"),
    ("look.door", "Door", "Drzwi"),
    ("look.door_open", "Open", "Otwarte"),
    (
        "look.disconnector",
        "Disconnector {name} ({card})",
        "Odłącznik {name} ({card})",
    ),
    ("look.disconnector_closed", "Closed", "Zamknięty"),
    ("look.disconnector_open", "Open", "Otwarty"),
    ("look.disconnector_earthed", "Earthed", "Uszyniony"),
    (
        "look.disconnector_to_closed",
        "Left click: close",
        "Lewy przycisk myszy: zamknij",
    ),
    (
        "look.disconnector_to_open",
        "Left click: open",
        "Lewy przycisk myszy: otwórz",
    ),
    (
        "look.disconnector_to_earthed",
        "Left click: earth",
        "Lewy przycisk myszy: uszynij",
    ),
    ("look.door_closed", "Closed", "Zamknięte"),
    (
        "look.lamps",
        "Lamps lit: {lit} of {all}",
        "Zapalone światła: {lit} z {all}",
    ),
    ("look.type", "Type {type}", "Typ {type}"),
    ("look.measures", "{length} m, {mass} t", "{length} m, {mass} t"),
    ("look.length", "{length} m", "{length} m"),
    ("look.top_speed", "Up to {speed} km/h", "Do {speed} km/h"),
    ("look.load", "Load: {load}, {count}", "Ładunek: {load}, {count}"),
    (
        "look.in_train",
        "Vehicle {place} of {all}",
        "Pojazd {place} z {all}",
    ),
    ("look.speed", "Goes {speed} km/h", "Jedzie {speed} km/h"),
    ("look.driven_by_person", "Driven by a player", "Prowadzi gracz"),
    (
        "look.driven_by_computer",
        "Driven by the computer",
        "Prowadzi komputer",
    ),
    // driving
    (
        "say.cab_taken",
        "You drive this train now.",
        "Teraz ty prowadzisz ten pociąg.",
    ),
    (
        "say.cab_stood",
        "You stand up and still drive this train: click the controls around you. Walk away and it is braked.",
        "Wstajesz, ale dalej prowadzisz ten pociąg: klikaj przyciski wokół siebie. Gdy odejdziesz, pociąg zahamuje.",
    ),
    (
        "say.cab_left",
        "You left the controls. The train is braked and waits for a driver.",
        "Odchodzisz od pulpitu. Pociąg jest zahamowany i czeka na maszynistę.",
    ),
    (
        "say.no_controls",
        "There are no controls at this seat.",
        "Przy tym miejscu nie ma pulpitu.",
    ),
    (
        "say.report_written",
        "The report of the drive is written: {file}",
        "Raport z jazdy zapisany: {file}",
    ),
    (
        "say.report_failed",
        "The report of the drive can't be written.",
        "Nie udało się zapisać raportu z jazdy.",
    ),
    ("drive.unit", "km/h", "km/h"),
    ("drive.stop", "No leave to go", "Brak zgody na jazdę"),
    ("drive.hold", "hold", "przytrzymaj"),
    // devices
    ("pause.devices", "Devices", "Urządzenia"),
    ("devices.set", "Set", "Ustaw"),
    ("devices.kind", "Kind", "Rodzaj"),
    ("devices.mouse", "Mouse", "Mysz"),
    (
        "devices.wheel",
        "The wheel works the controls",
        "Kółko porusza przyrządami",
    ),
    (
        "devices.wheel_help",
        "Over a control the wheel turns it. Beside the controls it is the master controller.",
        "Nad przyrządem kółko nim porusza. Poza przyrządami steruje nastawnikiem jazdy.",
    ),
    ("devices.sensitivity", "Speed of the mouse", "Szybkość myszy"),
    (
        "devices.sensitivity_help",
        "How fast the mouse turns the view.",
        "Jak szybko mysz obraca widok.",
    ),
    (
        "devices.invert",
        "Up and down the other way",
        "Odwrócona góra i dół",
    ),
    (
        "devices.invert_help",
        "Moving the mouse away looks down.",
        "Odsunięcie myszy kieruje wzrok w dół.",
    ),
    ("devices.desk", "Desks and gamepads", "Pulpity i pady"),
    (
        "devices.desk_enabled",
        "Desk on a serial port",
        "Pulpit na porcie szeregowym",
    ),
    (
        "devices.desk_enabled_help",
        "A home-built desk with the protocol of MaSzyna drives the train and shows its gauges and lamps.",
        "Pulpit własnej roboty z protokołem MaSzyny prowadzi pociąg i pokazuje jego mierniki i lampki.",
    ),
    ("devices.desk_port", "Port", "Port"),
    (
        "devices.desk_port_help",
        "The port the desk is plugged into.",
        "Port, do którego podłączono pulpit.",
    ),
    ("devices.no_port", "none", "brak"),
    ("devices.desk_baud", "Speed of the line", "Prędkość transmisji"),
    (
        "devices.desk_baud_help",
        "The same as in the program of the desk.",
        "Taka sama jak w programie pulpitu.",
    ),
    ("devices.desk_master", "Master controller", "Nastawnik jazdy"),
    (
        "devices.desk_master_help",
        "What the desk sends for its lever.",
        "Co pulpit wysyła dla dźwigni nastawnika.",
    ),
    ("devices.lever_off", "has none", "nie ma"),
    ("devices.lever_position", "position", "pozycja"),
    ("devices.lever_percent", "percent", "procent"),
    (
        "devices.card_enabled",
        "Desk with a PoKeys55 card",
        "Pulpit z kartą PoKeys55",
    ),
    (
        "devices.card_enabled_help",
        "Its levers are calibrated in the file keys.toml.",
        "Kalibracja dźwigni znajduje się w pliku keys.toml.",
    ),
    (
        "devices.lock_lamps",
        "Caps Lock and Scroll Lock as lamps",
        "Caps Lock i Scroll Lock jako lampki",
    ),
    (
        "devices.lock_lamps_help",
        "While you play the game switches these keys; afterwards they are as before.",
        "W czasie gry przełącza je gra, a potem są takie jak przedtem.",
    ),
    ("devices.lock_lamps_off", "no", "nie"),
    (
        "devices.lock_lamps_resistors",
        "alerter, resistors",
        "czuwak, opory",
    ),
    ("devices.lock_lamps_shp", "alerter, SHP", "czuwak, SHP"),
    (
        "devices.desk_answers",
        "The desk on the serial port answers.",
        "Pulpit na porcie szeregowym odpowiada.",
    ),
    (
        "devices.desk_silent",
        "No desk on a serial port answers.",
        "Żaden pulpit na porcie szeregowym nie odpowiada.",
    ),
    (
        "devices.card_answers",
        "The PoKeys55 card answers.",
        "Karta PoKeys55 odpowiada.",
    ),
    (
        "devices.card_silent",
        "No PoKeys55 card answers.",
        "Żadna karta PoKeys55 nie odpowiada.",
    ),
    (
        "devices.no_pads",
        "No gamepad is connected.",
        "Nie podłączono żadnego pada.",
    ),
    ("devices.pads", "Connected: {names}", "Podłączone: {names}"),
    ("devices.head", "Head tracking", "Śledzenie głowy"),
    (
        "devices.head_enabled",
        "Moving the head moves the view",
        "Ruch głowy porusza widokiem",
    ),
    (
        "devices.head_enabled_help",
        "Takes the output \"UDP over network\" of OpenTrack.",
        "Odbiera wyjście „UDP over network” programu OpenTrack.",
    ),
    (
        "devices.head_window",
        "The screen is a window",
        "Ekran jest oknem",
    ),
    (
        "devices.head_window_help",
        "Only the place of the head counts, not its turns.",
        "Liczy się tylko położenie głowy, a nie jej obrót.",
    ),
    (
        "devices.head_distance",
        "Eyes to the screen, m",
        "Oczy od ekranu, m",
    ),
    (
        "devices.head_distance_help",
        "Only for the screen as a window.",
        "Tylko dla ekranu jako okna.",
    ),
    ("devices.head_smoothing", "Smoothing, s", "Wygładzanie, s"),
    (
        "devices.head_smoothing_help",
        "0 follows the head at once.",
        "0 podąża za głową natychmiast.",
    ),
    ("devices.head_port", "Port", "Port"),
    (
        "devices.head_port_help",
        "The same as in OpenTrack, usually 4242.",
        "Taki sam jak w OpenTrack, zwykle 4242.",
    ),
    (
        "devices.head_network",
        "Also from other devices",
        "Także z innych urządzeń",
    ),
    (
        "devices.head_network_help",
        "For a phone in your network. Otherwise only this computer is heard.",
        "Dla telefonu w Twojej sieci. Inaczej gra słucha tylko tego komputera.",
    ),
    ("devices.head_there", "The head is seen.", "Głowa jest widoczna."),
    (
        "devices.head_silent",
        "Nothing tells of a head.",
        "Nic nie podaje położenia głowy.",
    ),
    ("devices.motion", "Motion platform", "Platforma ruchowa"),
    (
        "devices.motion_enabled",
        "Send the motion of the vehicle",
        "Wysyłaj ruch pojazdu",
    ),
    (
        "devices.motion_enabled_help",
        "Speed, accelerations and tilt go to the address below, for a seat which moves.",
        "Prędkość, przyspieszenia i przechył trafiają pod poniższy adres, do ruchomego fotela.",
    ),
    (
        "devices.motion_address",
        "Address of the computer with the platform",
        "Adres komputera z platformą",
    ),
    ("devices.motion_protocol", "Protocol", "Protokół"),
    (
        "devices.motion_protocol_help",
        "The same as in the program of the platform.",
        "Taki sam jak w programie platformy.",
    ),
    ("devices.motion_port", "Port", "Port"),
    (
        "devices.motion_port_help",
        "The port the program of the platform listens on.",
        "Port, na którym nasłuchuje program platformy.",
    ),
    (
        "devices.motion_gravity",
        "With the pull of the earth",
        "Z przyciąganiem ziemskim",
    ),
    (
        "devices.motion_gravity_help",
        "A seat at rest feels its weight then.",
        "Fotel w spoczynku czuje wtedy swój ciężar.",
    ),
    ("devices.programs", "Other programs", "Inne programy"),
    (
        "devices.programs_enabled",
        "Let other programs in",
        "Wpuszczaj inne programy",
    ),
    (
        "devices.programs_enabled_help",
        "Programs on this computer may read the state of the game and give commands as you do.",
        "Programy na tym komputerze mogą odczytywać stan gry i wydawać polecenia tak jak Ty.",
    ),
    ("devices.programs_port", "Port", "Port"),
    (
        "devices.programs_port_help",
        "A program has to be told the same.",
        "Ten sam trzeba podać programowi.",
    ),
    (
        "devices.word",
        "A program needs the word from this file: {file}",
        "Program potrzebuje hasła z tego pliku: {file}",
    ),
    (
        "say.desk_there",
        "The desk on {port} is connected.",
        "Pulpit na {port} jest połączony.",
    ),
    (
        "say.desk_failed",
        "The desk on {port} can't be reached: {reason}",
        "Brak połączenia z pulpitem na {port}: {reason}",
    ),
    (
        "say.head_failed",
        "Head tracking doesn't work: {reason}",
        "Śledzenie głowy nie działa: {reason}",
    ),
    (
        "say.motion_failed",
        "The motion platform can't be reached: {reason}",
        "Brak połączenia z platformą ruchową: {reason}",
    ),
    (
        "say.door_failed",
        "Other programs can't be let in: {reason}",
        "Nie można wpuścić innych programów: {reason}",
    ),
    (
        "say.program_came",
        "Another program is connected.",
        "Połączył się inny program.",
    ),
    (
        "say.program_named_came",
        "Another program is connected: {name}",
        "Połączył się inny program: {name}",
    ),
    (
        "say.program_refused",
        "A program without the right word was turned away.",
        "Odprawiono program, który nie znał hasła.",
    ),
    (
        "say.program_stops",
        "Another program stopped the time.",
        "Inny program zatrzymał czas.",
    ),
    ("say.program_goes_on", "The time goes on.", "Czas znów płynie."),
    ("tip.no_key", "No key is set for it", "Bez przypisanego klawisza"),
    (
        "tip.drag",
        "Drag it, or turn the wheel",
        "Przeciągnij lub użyj kółka",
    ),
    ("tip.hold", "Works while you hold it", "Działa, dopóki trzymasz"),
    ("tip.click", "Click it", "Kliknij"),
    ("tip.right", "Right button: {action}", "Prawy przycisk: {action}"),
    ("layout.title", "Your keyboard", "Twoja klawiatura"),
    (
        "layout.text",
        "Does it have a number pad, the block of digits on the right? You can change this later under Keys.",
        "Czy ma blok numeryczny, czyli cyfry po prawej stronie? Później zmienisz to w dziale Klawisze.",
    ),
    ("layout.with_pad", "With a number pad", "Z blokiem numerycznym"),
    (
        "layout.without_pad",
        "Without a number pad",
        "Bez bloku numerycznego",
    ),
    // faults
    ("fault.title", "This can't be played", "Nie da się zagrać"),
    (
        "fault.help",
        "The launcher shows the log of the last run under Help.",
        "Dziennik ostatniego uruchomienia pokaże launcher w dziale Pomoc.",
    ),
    ("fault.close", "Close", "Zamknij"),
    (
        "fault.scenery",
        "The scenery can't be read: {reason}.",
        "Nie można wczytać scenerii: {reason}.",
    ),
    (
        "fault.files",
        "The files in {folder} can't be used: {reason}.",
        "Nie można użyć plików z {folder}: {reason}.",
    ),
    (
        "fault.broken",
        "Something in the program went wrong. The log has more about it.",
        "W programie wystąpił błąd. Więcej jest w dzienniku.",
    ),
    (
        "fault.no_world",
        "Neither an installation of MaSzyna nor the small world of RuSzyna was found.",
        "Nie znaleziono ani instalacji MaSzyny, ani małego świata RuSzyny.",
    ),
    (
        "fault.no_scenery",
        "No scenery was named.",
        "Nie podano scenerii.",
    ),
    (
        "fault.world_stopped",
        "The world stopped because of an error in the program.",
        "Świat się zatrzymał z powodu błędu w programie.",
    ),
    (
        "fault.card_gone",
        "The graphics card stopped and can't be started again.",
        "Karta graficzna przestała działać i nie da się jej uruchomić ponownie.",
    ),
    // the picture, beside the settings of the launcher
    ("lens", "Lens and upscaling", "Obiektyw i skalowanie"),
    ("lens.upscaler", "Upscaler", "Skalowanie obrazu"),
    (
        "lens.upscaler.help",
        "Draws the scene smaller and puts the last pictures together. FSR works on every card, DLSS on GeForce RTX cards only.",
        "Rysuje scenę w mniejszym rozmiarze i składa ją z ostatnich klatek. FSR działa na każdej karcie, DLSS tylko na kartach GeForce RTX.",
    ),
    ("lens.upscaler.off", "Off", "Wyłączone"),
    ("lens.upscaler.blend", "RuSzyna's own", "Własne RuSzyny"),
    ("lens.upscaler.fsr", "FSR", "FSR"),
    ("lens.upscaler.dlss", "DLSS", "DLSS"),
    ("lens.upscaler.metalfx", "MetalFX", "MetalFX"),
    ("lens.sharpness", "Sharpness", "Ostrość"),
    (
        "lens.sharpness.help",
        "How much edges are set off after the upscaler.",
        "Jak mocno wyostrzane są krawędzie po skalowaniu.",
    ),
    ("lens.hold", "Frame rate to hold", "Utrzymywana liczba klatek"),
    (
        "lens.hold.help",
        "The scene is drawn smaller when the card can't keep up with so many frames a second. 0 leaves the size alone.",
        "Scena jest rysowana w mniejszym rozmiarze, gdy karta nie nadąża z tyloma klatkami na sekundę. 0 zostawia rozmiar bez zmian.",
    ),
    (
        "lens.least_scale",
        "Smallest size of the scene",
        "Najmniejszy rozmiar sceny",
    ),
    (
        "lens.least_scale.help",
        "The scene doesn't get smaller than this share of the screen to hold the frame rate.",
        "Poniżej tej części ekranu scena nie jest zmniejszana dla utrzymania liczby klatek.",
    ),
    ("lens.motion_blur", "Motion blur", "Rozmycie ruchu"),
    (
        "lens.motion_blur.help",
        "What goes by fast is smeared, as in a film.",
        "To, co szybko przemyka, jest rozmyte jak w filmie.",
    ),
    ("lens.fringes", "Coloured fringes", "Kolorowe obwódki"),
    (
        "lens.fringes.help",
        "The colours part a little near the corners, as in a cheap lens.",
        "Kolory rozchodzą się lekko przy rogach, jak w tanim obiektywie.",
    ),
    ("lens.white", "White balance", "Balans bieli"),
    (
        "lens.white.help",
        "Warm is how MaSzyna shows it.",
        "Ciepły jest taki jak w MaSzynie.",
    ),
    ("lens.white.neutral", "Neutral", "Neutralny"),
    ("lens.white.warm", "Warm", "Ciepły"),
    ("lens.occlusion", "Shade in corners", "Cień w zakamarkach"),
    (
        "lens.occlusion.help",
        "Less light in corners and under things.",
        "Mniej światła w kątach i pod przedmiotami.",
    ),
    ("lens.mirrors", "Reflections of the scene", "Odbicia sceny"),
    (
        "lens.mirrors.help",
        "Wet ground, water and paint mirror what is around, not only the sky.",
        "Mokra ziemia, woda i lakier odbijają otoczenie, nie tylko niebo.",
    ),
    (
        "lens.dark_places",
        "Dark tunnels and halls",
        "Ciemne tunele i hale",
    ),
    (
        "lens.dark_places.help",
        "Tunnels, bridges and roofs keep the light of the sky out.",
        "Tunele, mosty i dachy zatrzymują światło nieba.",
    ),
    ("lens.cab_light", "Light in the cab", "Światło w kabinie"),
    (
        "lens.cab_light.help",
        "Lamps and the sun light the cab from wall to wall.",
        "Lampy i słońce rozświetlają kabinę światłem odbitym od ścian.",
    ),
    ("lens.glare_fade", "Glare which fades", "Łagodny blask lamp"),
    (
        "lens.glare_fade.help",
        "The glare of a lamp goes out softly when something hides the lamp.",
        "Blask lampy gaśnie łagodnie, gdy coś ją zasłania.",
    ),
    (
        "lens.cab_eye",
        "Eye used to the cab",
        "Oko przyzwyczajone do kabiny",
    ),
    (
        "lens.cab_eye.help",
        "By day the picture in a cab is brighter, as for an eye which got used to it. In tunnels and at night nothing changes.",
        "W dzień obraz w kabinie jest jaśniejszy, jak dla oka, które do niej przywykło. W tunelach i w nocy nic się nie zmienia.",
    ),
    (
        "lens.weather_exposure",
        "Darker in bad weather",
        "Ciemniej przy złej pogodzie",
    ),
    (
        "lens.weather_exposure.help",
        "Under clouds and in rain the picture stays darker instead of being brightened to that of a fair day.",
        "Pod chmurami i w deszczu obraz pozostaje ciemniejszy, zamiast rozjaśniać się jak w pogodny dzień.",
    ),
    (
        "lens.headlight_picture",
        "Beams of the headlights as in MaSzyna",
        "Snopy reflektorów jak w MaSzynie",
    ),
    (
        "lens.headlight_picture.help",
        "The headlights of trains light what is ahead by the picture of their beams, narrow and far. Off: each lamp is a wide cone.",
        "Reflektory pociągów oświetlają drogę według obrazu swoich snopów, wąsko i daleko. Wyłączone: każda lampa świeci szerokim stożkiem.",
    ),
    ("lens.fog_dark", "Dark fog in tunnels", "Ciemna mgła w tunelach"),
    (
        "lens.fog_dark.help",
        "Fog in tunnels, in halls and under bridges gets as little light of the sky as the things in there.",
        "Mgła w tunelach, halach i pod mostami dostaje tak mało światła nieba jak przedmioty w nich.",
    ),
    (
        "lens.fixed_daylight",
        "Always the light of the morning",
        "Zawsze światło poranka",
    ),
    (
        "lens.fixed_daylight.help",
        "The sky stays that of half past ten whatever the clock says. Lamps and trains still go by the clock.",
        "Niebo pozostaje takie jak o 10:30, niezależnie od zegara. Lampy i pociągi nadal trzymają się zegara.",
    ),
    (
        "lens.small_casters",
        "No shadows of small things",
        "Bez cieni drobiazgów",
    ),
    (
        "lens.small_casters.help",
        "Things smaller than so many points of the map of the shadows of the sun cast none. 0: all do. More makes the picture faster.",
        "Przedmioty mniejsze niż tyle punktów mapy cieni słońca nie rzucają cienia. 0: rzucają wszystkie. Im więcej, tym szybszy obraz.",
    ),
    ("lens.shadow_rank", "Rank of shadows", "Ranga cieni"),
    (
        "lens.shadow_rank.help",
        "Materials say how much their shadow matters, from 1 on. Those with a higher number than this cast none. Less is faster.",
        "Materiały mówią, jak ważny jest ich cień, od 1 w górę. Te o numerze wyższym od tego nie rzucają cienia. Im mniej, tym szybciej.",
    ),
    (
        "lens.plant_shade",
        "Plants in shades of green",
        "Rośliny w odcieniach zieleni",
    ),
    (
        "lens.plant_shade.help",
        "The plants of a scenery are lighter and darker from place to place, so that a meadow isn't of one green.",
        "Rośliny scenerii są miejscami jaśniejsze i ciemniejsze, dzięki czemu łąka nie jest jednolicie zielona.",
    ),
    ("lens.clouds_in_depth", "Clouds in depth", "Przestrzenne chmury"),
    (
        "lens.clouds_in_depth.help",
        "Clouds have a height and a depth instead of being flat.",
        "Chmury mają wysokość i głębię zamiast być płaskie.",
    ),
    (
        "lens.hide_covered",
        "Leave out hidden things",
        "Pomijanie zasłoniętych rzeczy",
    ),
    (
        "lens.hide_covered.help",
        "Saves the graphics card work in towns. Switch it off when the processor is what slows the game.",
        "Oszczędza pracę karty w miastach. Wyłącz, gdy grę spowalnia procesor.",
    ),
    // sessions and saved drives
    ("loading.door", "Looking for the host", "Szukanie gospodarza"),
    (
        "loading.asked",
        "The host is asked whether you may come in",
        "Gospodarz decyduje, czy Cię wpuścić",
    ),
    ("pause.drives", "Saved drives", "Zapisane jazdy"),
    ("pause.session", "Playing together", "Wspólna gra"),
    (
        "quit.unsaved",
        "What happened since the drive was saved last is lost.",
        "To, co wydarzyło się od ostatniego zapisu jazdy, przepadnie.",
    ),
    (
        "quit.lead",
        "The session ends for everybody who is in it.",
        "Sesja skończy się dla wszystkich, którzy w niej są.",
    ),
    (
        "quit.visit",
        "The others play on without you. You can join them again.",
        "Inni zagrają dalej bez Ciebie. Możesz do nich wrócić.",
    ),
    ("quit.save", "Save and leave", "Zapisz i wyjdź"),
    ("save.done", "The drive is saved.", "Jazda została zapisana."),
    (
        "save.done_by_itself",
        "The drive was saved by itself.",
        "Jazda zapisała się sama.",
    ),
    (
        "save.failed",
        "The drive can't be saved: {reason}",
        "Nie można zapisać jazdy: {reason}",
    ),
    (
        "save.busy",
        "The drive is being saved already.",
        "Jazda właśnie się zapisuje.",
    ),
    (
        "save.no_folder",
        "There is no folder to save drives in.",
        "Nie ma folderu, w którym można zapisać jazdę.",
    ),
    (
        "save.not_ours",
        "Only the host can save this session.",
        "Tę sesję może zapisać tylko gospodarz.",
    ),
    (
        "save.changed",
        "One can't go on with this drive, as its scenery has changed since: {reasons}",
        "Nie można kontynuować tej jazdy, bo sceneria zmieniła się od jej zapisania: {reasons}",
    ),
    (
        "save.damaged",
        "One can't go on with this drive: {reason}",
        "Nie można kontynuować tej jazdy: {reason}",
    ),
    (
        "save.other_version",
        "This drive was saved by another version of the game.",
        "Tę jazdę zapisała inna wersja gry.",
    ),
    ("saves.title", "Saved drives", "Zapisane jazdy"),
    (
        "saves.name",
        "A name for this drive, if you like",
        "Nazwa tej jazdy, jeśli chcesz",
    ),
    ("saves.save", "Save now", "Zapisz teraz"),
    (
        "saves.none",
        "No drive has been saved yet. The game saves one by itself every few minutes.",
        "Nie ma jeszcze zapisanych jazd. Gra sama zapisuje jazdę co kilka minut.",
    ),
    ("saves.go_on", "Go on", "Kontynuuj"),
    ("saves.delete", "Delete", "Usuń"),
    ("saves.really", "Really?", "Na pewno?"),
    (
        "saves.deleted",
        "The drive is deleted.",
        "Jazda została usunięta.",
    ),
    ("saves.by_itself", "saved by itself", "zapis samoczynny"),
    ("session.title", "Playing together", "Wspólna gra"),
    ("session.you", "You", "Ty"),
    ("session.door", "The way in", "Jak dołączyć"),
    ("session.players", "Who is here", "Kto gra"),
    ("session.bans", "Kept out", "Niewpuszczani"),
    ("session.leave", "Leave the session", "Opuść sesję"),
    ("session.end", "End the session", "Zakończ sesję"),
    (
        "session.asks_in",
        "{name} wants to come in",
        "{name} chce dołączyć",
    ),
    ("session.let_in", "Let in", "Wpuść"),
    ("session.keep_out", "Refuse", "Odmów"),
    ("session.yes", "Yes", "Tak"),
    ("session.no", "No", "Nie"),
    (
        "session.wants_role",
        "{name} asks for the role: {role}",
        "{name} prosi o rolę: {role}",
    ),
    (
        "session.offers",
        "{name} lets you take {train}",
        "{name} oddaje Ci {train}",
    ),
    (
        "session.leave_first",
        "You drive a train. Get up from its controls first.",
        "Prowadzisz pociąg. Najpierw wstań od pulpitu.",
    ),
    (
        "session.wants_to_couple",
        "{name} wants to couple on to your train",
        "{name} chce dopiąć się do Twojego składu",
    ),
    (
        "session.open_cab",
        "Others may sit beside you in {train}",
        "Inni mogą usiąść obok Ciebie w {train}",
    ),
    (
        "session.pause",
        "The time stands still for all",
        "Czas stoi dla wszystkich",
    ),
    (
        "session.paused",
        "The time stands still.",
        "Czas jest zatrzymany.",
    ),
    ("session.handheld", "Handheld radio", "Radio przenośne"),
    ("session.channel", "Channel", "Kanał"),
    ("session.your_role", "Your role", "Twoja rola"),
    ("session.role", "Role", "Rola"),
    (
        "session.role_asked",
        "The host is asked for the role.",
        "Gospodarz dostał prośbę o rolę.",
    ),
    ("session.role.passenger", "Passenger", "Pasażer"),
    ("session.role.driver", "Driver", "Maszynista"),
    ("session.role.shunter", "Shunter", "Manewrowy"),
    ("session.role.conductor", "Conductor", "Konduktor"),
    ("session.role.dispatcher", "Dispatcher", "Dyżurny ruchu"),
    ("session.role.moderator", "Moderator", "Moderator"),
    ("session.code", "Code", "Kod"),
    (
        "session.code_failed",
        "The code can't be published at the moment. The link below works for those who reach this computer directly.",
        "Kodu nie można teraz opublikować. Poniższy odnośnik działa dla tych, którzy łączą się z tym komputerem bezpośrednio.",
    ),
    ("session.link", "Link", "Odnośnik"),
    ("ui.copy", "Copy", "Kopiuj"),
    ("ui.copied", "Copied", "Skopiowano"),
    (
        "session.ask_first",
        "Ask me before somebody comes in",
        "Pytaj mnie, zanim ktoś wejdzie",
    ),
    (
        "session.findable",
        "Can be found in the local network",
        "Widoczna w sieci lokalnej",
    ),
    (
        "session.lost_to_program",
        "The computer drives on for a driver who is lost",
        "Komputer jedzie dalej za maszynistę, który stracił połączenie",
    ),
    (
        "session.not_findable",
        "The session can't be found in the local network: {reason}",
        "Sesji nie widać w sieci lokalnej: {reason}",
    ),
    (
        "session.password",
        "A password for those who come from now on",
        "Hasło dla tych, którzy dopiero dołączą",
    ),
    (
        "session.password_set",
        "There is a password. A new one?",
        "Hasło jest ustawione. Nowe?",
    ),
    ("session.password_off", "No password", "Bez hasła"),
    ("session.set", "Set", "Ustaw"),
    ("session.loads", "loading", "wczytuje"),
    ("session.falters", "no word", "brak odpowiedzi"),
    ("session.away", "connection lost", "brak połączenia"),
    ("session.delay", "{ms} ms", "{ms} ms"),
    ("session.muted", "muted", "wyciszony"),
    ("session.speaks", "speaks", "mówi"),
    ("session.give_train", "Give my train", "Oddaj mój pociąg"),
    ("session.let_couple", "Let couple on", "Pozwól się dopiąć"),
    ("session.mute", "Mute", "Wycisz"),
    ("session.unmute", "Unmute", "Cofnij wyciszenie"),
    ("session.unseat", "Take the train away", "Odbierz pociąg"),
    ("session.kick", "Send out", "Wyproś"),
    ("session.ban", "Keep out for good", "Nie wpuszczaj więcej"),
    ("session.unban", "Let in again", "Wpuszczaj znowu"),
    ("session.chat.to", "To", "Do"),
    ("session.chat.all", "everybody", "wszystkich"),
    ("session.chat.near", "those near", "osób obok"),
    ("session.chat.crew", "the crew", "drużyny"),
    ("session.chat.radio", "the radio", "radia"),
    ("session.chat.hint", "Write to the others", "Napisz do innych"),
    ("session.chat.send", "Send", "Wyślij"),
    (
        "session.chat.not_allowed",
        "Your role doesn't let you write.",
        "Twoja rola nie pozwala pisać.",
    ),
    (
        "session.calls",
        "{name} calls on the radio",
        "{name} wywołuje przez radio",
    ),
    ("session.came", "{name} is here", "{name} dołącza"),
    ("session.went", "{name} has left", "{name} wychodzi"),
    (
        "session.lost_one",
        "The connection with {name} is lost",
        "Połączenie z graczem {name} zostało przerwane",
    ),
    ("session.back", "{name} is back", "{name} wraca"),
    (
        "session.line_lost",
        "The connection is lost, trying again",
        "Połączenie przerwane, trwa ponawianie",
    ),
    (
        "session.returning",
        "The connection is back, the world is on its way",
        "Połączenie wróciło, trwa odbieranie świata",
    ),
    (
        "session.returned",
        "The connection is back.",
        "Połączenie wróciło.",
    ),
    (
        "session.returned_anew",
        "You are back as a new player: your place was given up.",
        "Wracasz jako nowy gracz: Twoje miejsce już zwolniono.",
    ),
    (
        "session.silent",
        "Nothing from the host for {seconds} s",
        "Gospodarz milczy od {seconds} s",
    ),
    (
        "session.waiting",
        "{count} waiting for your answer: Shift+F2",
        "Czekają na Twoją odpowiedź: {count}. Klawisze Shift+F2",
    ),
    (
        "session.voice.none",
        "Your role has no voice.",
        "Twoja rola nie pozwala mówić.",
    ),
    (
        "session.voice.near",
        "V: those near you hear you",
        "V: słyszą Cię osoby obok",
    ),
    (
        "session.voice.train",
        "V: everybody in the train hears you",
        "V: słyszą Cię wszyscy w pociągu",
    ),
    (
        "session.voice.radio",
        "V: you speak on radio channel {channel}",
        "V: mówisz na kanale {channel} radia",
    ),
    (
        "session.talk.opens",
        "Opening the microphone",
        "Włączanie mikrofonu",
    ),
    (
        "session.talk.no_way",
        "Nobody would hear you.",
        "Nikt by Cię nie usłyszał.",
    ),
    (
        "session.talk.not_allowed",
        "You may not speak here.",
        "Nie możesz tu mówić.",
    ),
    (
        "session.talk.no_microphone",
        "The microphone can't be opened.",
        "Nie można włączyć mikrofonu.",
    ),
    (
        "session.talk.too_long",
        "Let go of the key: one minute at most.",
        "Puść klawisz: najwyżej minuta naraz.",
    ),
    ("session.over", "The session is over", "Koniec sesji"),
    ("session.left", "You have left the session.", "Opuszczasz sesję."),
    ("session.close", "Leave the game", "Wyjdź z gry"),
    ("session.join_again", "Join again", "Dołącz ponownie"),
    ("session.their_password", "Password of the session", "Hasło sesji"),
    (
        "session.no_answer",
        "The host doesn't answer.",
        "Gospodarz nie odpowiada.",
    ),
    (
        "session.other_game",
        "The host plays another version of the game.",
        "Gospodarz gra w inną wersję gry.",
    ),
    (
        "session.no_world",
        "The world of the session can't be made here: {reason}",
        "Nie można tu odtworzyć świata sesji: {reason}",
    ),
    (
        "session.microphone",
        "May the others hear you?",
        "Czy inni mogą Cię słyszeć?",
    ),
    (
        "session.microphone.text",
        "While you hold the key, the game opens your microphone and sends your voice to the players near you or on the radio. When you let go it is closed. Nothing is recorded. You can change this in the settings of the sound.",
        "Dopóki trzymasz klawisz, gra włącza mikrofon i wysyła Twój głos graczom obok lub przez radio. Gdy go puścisz, mikrofon się wyłącza. Nic nie jest nagrywane. Zmienisz to w ustawieniach dźwięku.",
    ),
    ("session.microphone.yes", "Yes, with the key", "Tak, z klawiszem"),
    ("session.microphone.no", "No", "Nie"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    fn sources(folder: &std::path::Path, all: &mut String) {
        for entry in std::fs::read_dir(folder).expect("the sources").flatten() {
            let path = entry.path();
            if path.is_dir() {
                // the lists of the texts aren't uses of them
                if !path.ends_with("src/text") {
                    sources(&path, all);
                }
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && !path.ends_with("text.rs")
            {
                all.push_str(&std::fs::read_to_string(&path).expect("a source"));
            }
        }
    }

    #[test]
    fn every_key_has_a_text_once_and_every_text_a_use() {
        let mut all = String::new();
        sources(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut all,
        );
        let mut seen = BTreeMap::new();
        for (key, en, pl) in super::all() {
            assert!(!en.trim().is_empty() && !pl.trim().is_empty(), "{key}");
            assert!(seen.insert(*key, ()).is_none(), "{key} is there twice");
            // some keys are put together of parts
            let made = ["weather.preset.", "lens."]
                .iter()
                .any(|start| key.starts_with(start));
            assert!(made || all.contains(&format!("\"{key}\"")), "nobody uses {key}");
        }
        for kind in rsz_weather::Kind::ALL {
            assert!(seen.contains_key(format!("weather.preset.{}", kind.name()).as_str()));
        }
        let groups: BTreeSet<&str> = super::all()
            .filter_map(|(key, ..)| key.split('.').next())
            .collect();
        for word in all.split('"') {
            let is_key = word.split_once('.').is_some_and(|(group, rest)| {
                groups.contains(group) && !rest.contains(['.', '/', ' ', '{']) && !rest.is_empty()
            });
            let is_file = [".t3d", ".rs", ".scn", ".png", ".toml", ".json"]
                .iter()
                .any(|end| word.ends_with(end));
            let is_setting = word.starts_with("settings.toml");
            if is_key && !is_file && !is_setting && word.is_ascii() {
                assert!(seen.contains_key(word), "{word} has no text");
            }
        }
    }

    #[test]
    fn both_languages_have_the_same_places() {
        let places = |text: &str| -> BTreeSet<String> {
            text.split('{')
                .skip(1)
                .filter_map(|part| Some(part.split_once('}')?.0.to_owned()))
                .collect()
        };
        for (key, en, pl) in super::all() {
            assert_eq!(places(en), places(pl), "{key}");
        }
    }

    #[test]
    fn values_go_into_their_places() {
        let message = say_with("look.lamps", &[("lit", "2"), ("all", "5")]);
        assert_eq!(message.en, "Lamps lit: 2 of 5");
        assert_eq!(message.pl, "Zapalone światła: 2 z 5");
    }
}
