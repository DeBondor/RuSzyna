// SPDX-License-Identifier: MPL-2.0
//! Of the settings and the keys. A setting has its name under `setting.<id>`, what it does under `setting.<id>.help` and each
//! of its choices under `setting.<id>.<choice>`.

pub(super) const TEXTS: super::Table = &[
    (
        "settings.unknown",
        "There is no setting {id}.",
        "Nie ma ustawienia {id}.",
    ),
    (
        "settings.wrong",
        "The setting {id} doesn't take the value {value}.",
        "Ustawienie {id} nie przyjmuje wartości {value}.",
    ),
    (
        "settings.no_ini",
        "There is no file {path} to take settings from.",
        "Nie ma pliku {path}, z którego można wziąć ustawienia.",
    ),
    ("settings.ini_warning", "{file}: {reason}", "{file}: {reason}"),
    (
        "quality.unknown",
        "The graphics card isn't known, so the middle was taken.",
        "Karta graficzna nie jest znana, więc wybrano średnie ustawienia.",
    ),
    (
        "quality.no_card",
        "There is no driver of a graphics card.",
        "Nie ma sterownika karty graficznej.",
    ),
    (
        "quality.shared",
        "{card} shares the memory of the processor.",
        "{card} dzieli pamięć z procesorem.",
    ),
    (
        "quality.by_memory",
        "{card} has {size} of memory.",
        "{card} ma {size} pamięci.",
    ),
    (
        "keys.no_action",
        "There is no action {action}.",
        "Nie ma czynności {action}.",
    ),
    ("keys.no_key", "There is no key {key}.", "Nie ma klawisza {key}."),
    (
        "keys.no_layout",
        "There is no key layout {layout}.",
        "Nie ma układu klawiszy {layout}.",
    ),
    (
        "keys.not_here",
        "\"{action}\" can't have a key here.",
        "„{action}” nie może mieć tu klawisza.",
    ),
    (
        "keys.taken",
        "{key} already does \"{action}\". Take it away from there?",
        "{key} służy już do „{action}”. Zabrać go stamtąd?",
    ),
    // sections
    ("setting.general", "General", "Ogólne"),
    ("setting.graphics", "Graphics", "Grafika"),
    ("setting.sound", "Sound", "Dźwięk"),
    ("setting.interface", "Interface", "Interfejs"),
    ("setting.realism", "Realism", "Realizm"),
    // general
    ("setting.general.language", "Language", "Język"),
    (
        "setting.general.language.help",
        "The language of the texts in the launcher and in the game.",
        "Język tekstów w launcherze i w grze.",
    ),
    (
        "setting.general.language.auto",
        "As in the system",
        "Jak w systemie",
    ),
    ("setting.general.language.pl", "Polish", "Polski"),
    ("setting.general.language.en", "English", "Angielski"),
    ("setting.general.experience", "Experience", "Doświadczenie"),
    (
        "setting.general.experience.help",
        "Decides which hints and lessons are offered.",
        "Od tego zależy, jakie podpowiedzi i lekcje zobaczysz.",
    ),
    (
        "setting.general.experience.first_time",
        "First time",
        "Pierwszy raz",
    ),
    (
        "setting.general.experience.played_a_little",
        "Played a little",
        "Trochę grałem",
    ),
    (
        "setting.general.experience.know_my_way",
        "I know my way around",
        "Znam się na tym",
    ),
    (
        "setting.general.scripts",
        "Scripts of add-ons",
        "Skrypty dodatków",
    ),
    (
        "setting.general.scripts.help",
        "Add-ons draw the screens in cabs with programs of their own. Without them the screens stay dark.",
        "Dodatki rysują ekrany w kabinach własnymi programami. Bez nich ekrany pozostaną ciemne.",
    ),
    (
        "setting.general.recordings",
        "Record drives",
        "Nagrywanie jazd",
    ),
    (
        "setting.general.recordings.help",
        "The black box notes the whole drive on this computer: for your driving log and for finding faults.",
        "Czarna skrzynka zapisuje całą jazdę na tym komputerze: do dziennika jazd i do szukania błędów.",
    ),
    (
        "setting.general.recordings_kept",
        "Recordings kept",
        "Zachowywane nagrania",
    ),
    (
        "setting.general.recordings_kept.help",
        "When there are more, the oldest are deleted. The driving log stays.",
        "Gdy jest ich więcej, najstarsze są usuwane. Dziennik jazd pozostaje.",
    ),
    (
        "setting.general.recordings_size",
        "Room for recordings",
        "Miejsce na nagrania",
    ),
    (
        "setting.general.recordings_size.help",
        "How much room all recordings may take together, in MiB.",
        "Ile miejsca mogą zająć wszystkie nagrania razem, w MiB.",
    ),
    // graphics
    ("setting.graphics.quality", "Quality", "Jakość"),
    (
        "setting.graphics.quality.help",
        "Sets all details at once. Those changed under \"Advanced\" stay as they are.",
        "Ustawia wszystkie szczegóły naraz. Zmienione w „Zaawansowane” pozostają bez zmian.",
    ),
    ("setting.graphics.quality.low", "Low", "Niska"),
    ("setting.graphics.quality.medium", "Medium", "Średnia"),
    ("setting.graphics.quality.high", "High", "Wysoka"),
    ("setting.graphics.quality.ultra", "Ultra", "Najwyższa"),
    ("setting.graphics.window", "Screen", "Ekran"),
    (
        "setting.graphics.window.help",
        "How the game stands on the screen.",
        "Jak gra zajmuje ekran.",
    ),
    ("setting.graphics.window.windowed", "Window", "Okno"),
    (
        "setting.graphics.window.borderless",
        "Whole screen, without a border",
        "Cały ekran, okno bez ramki",
    ),
    (
        "setting.graphics.window.fullscreen",
        "Whole screen, only the game",
        "Cały ekran, tylko gra",
    ),
    ("setting.graphics.width", "Width", "Szerokość"),
    (
        "setting.graphics.width.help",
        "The width of the picture in pixels. 0 takes that of the screen.",
        "Szerokość obrazu w pikselach. 0 oznacza szerokość ekranu.",
    ),
    ("setting.graphics.height", "Height", "Wysokość"),
    (
        "setting.graphics.height.help",
        "The height of the picture in pixels. 0 takes that of the screen.",
        "Wysokość obrazu w pikselach. 0 oznacza wysokość ekranu.",
    ),
    (
        "setting.graphics.vsync",
        "Wait for the screen (VSync)",
        "Synchronizacja z ekranem (VSync)",
    ),
    (
        "setting.graphics.vsync.help",
        "The picture isn't torn, and the card works no more than it has to.",
        "Obraz się nie rwie, a karta nie pracuje więcej, niż musi.",
    ),
    (
        "setting.graphics.max_fps",
        "Limit of frames per second",
        "Limit klatek na sekundę",
    ),
    (
        "setting.graphics.max_fps.help",
        "A lower limit makes a laptop quieter. 0 is no limit.",
        "Niższy limit ucisza laptopa. 0 oznacza brak limitu.",
    ),
    ("setting.graphics.field_of_view", "Field of view", "Pole widzenia"),
    (
        "setting.graphics.field_of_view.help",
        "The angle from the top to the bottom of the picture, in degrees.",
        "Kąt od góry do dołu obrazu, w stopniach.",
    ),
    (
        "setting.graphics.anti_aliasing",
        "Smooth edges",
        "Wygładzanie krawędzi",
    ),
    (
        "setting.graphics.anti_aliasing.help",
        "Removes the stairs on edges. The temporal way also keeps thin wires whole.",
        "Usuwa schodki na krawędziach. Czasowe zachowuje też całość cienkich przewodów.",
    ),
    ("setting.graphics.anti_aliasing.none", "None", "Brak"),
    ("setting.graphics.anti_aliasing.samples2", "2 samples", "2 próbki"),
    ("setting.graphics.anti_aliasing.samples4", "4 samples", "4 próbki"),
    ("setting.graphics.anti_aliasing.samples8", "8 samples", "8 próbek"),
    ("setting.graphics.anti_aliasing.temporal", "Temporal", "Czasowe"),
    (
        "setting.graphics.render_scale",
        "Render scale",
        "Skala renderowania",
    ),
    (
        "setting.graphics.render_scale.help",
        "The scene is drawn smaller and then enlarged. Less is faster and less sharp.",
        "Scena jest rysowana w mniejszym rozmiarze i powiększana. Mniej to szybciej, ale mniej ostro.",
    ),
    (
        "setting.graphics.shadow_distance",
        "Distance of shadows",
        "Zasięg cieni",
    ),
    (
        "setting.graphics.shadow_distance.help",
        "How far from the camera the sun casts shadows, in metres. 0 switches them off.",
        "Jak daleko od kamery słońce rzuca cienie, w metrach. 0 je wyłącza.",
    ),
    ("setting.graphics.lamp_shadows", "Shadows of lamps", "Cienie lamp"),
    (
        "setting.graphics.lamp_shadows.help",
        "How many headlights and lamps cast shadows at a time.",
        "Ile reflektorów i lamp naraz rzuca cienie.",
    ),
    ("setting.graphics.reflections", "Reflections", "Odbicia"),
    (
        "setting.graphics.reflections.help",
        "Paint, glass and wet things mirror the sky.",
        "Lakier, szkło i mokre rzeczy odbijają niebo.",
    ),
    (
        "setting.graphics.clouds",
        "Clouds with light and shade",
        "Chmury ze światłem i cieniem",
    ),
    (
        "setting.graphics.clouds.help",
        "Clouds have depth and cast shadows on the ground.",
        "Chmury mają głębię i rzucają cienie na ziemię.",
    ),
    ("setting.graphics.beams", "Beams of light", "Snopy światła"),
    (
        "setting.graphics.beams.help",
        "The light of headlights is seen in fog and rain.",
        "Światło reflektorów widać we mgle i w deszczu.",
    ),
    ("setting.graphics.bloom", "Glow", "Poświata"),
    (
        "setting.graphics.bloom.help",
        "Lamps and the sun glow around themselves.",
        "Lampy i słońce mają wokół siebie poświatę.",
    ),
    (
        "setting.graphics.detail_distance",
        "Distance of details",
        "Zasięg szczegółów",
    ),
    (
        "setting.graphics.detail_distance.help",
        "Models change to simpler ones at distances multiplied by this.",
        "Modele zmieniają się w prostsze w odległościach pomnożonych przez tę liczbę.",
    ),
    ("setting.graphics.anisotropy", "Sharp ground", "Ostrość podłoża"),
    (
        "setting.graphics.anisotropy.help",
        "How sharp textures are at a low angle, such as ballast far ahead (anisotropic filtering).",
        "Jak ostre są tekstury pod małym kątem, na przykład tłuczeń daleko w przodzie (filtrowanie anizotropowe).",
    ),
    ("setting.graphics.memory", "Memory of the card", "Pamięć karty"),
    (
        "setting.graphics.memory.help",
        "How much the game may use for textures and models, in MiB. Less than the card has.",
        "Ile gra może zająć na tekstury i modele, w MiB. Mniej, niż ma karta.",
    ),
    (
        "setting.graphics.shadows",
        "Quality of shadows",
        "Jakość cieni",
    ),
    (
        "setting.graphics.shadows.help",
        "How sharp the shadows of the sun are and how smooth their edges. How far they reach is set apart.",
        "Jak ostre są cienie słońca i jak gładkie ich krawędzie. Ich zasięg ustawia się osobno.",
    ),
    (
        "setting.graphics.picture",
        "Reflections and shade",
        "Odbicia i zacienienie",
    ),
    (
        "setting.graphics.picture.help",
        "Shade in corners and under vehicles, reflections of the scenery in wet and smooth things, motion blur.",
        "Cień w zakamarkach i pod pojazdami, odbicia otoczenia w mokrych i gładkich rzeczach, rozmycie ruchu.",
    ),
    (
        "setting.graphics.air",
        "Clouds and fog in depth",
        "Chmury i mgła z głębią",
    ),
    (
        "setting.graphics.air.help",
        "How finely clouds, fog and shafts of light are worked out.",
        "Jak dokładnie liczone są chmury, mgła i smugi światła.",
    ),
    (
        "setting.graphics.particles",
        "Smoke, steam and dust",
        "Dym, para i pył",
    ),
    (
        "setting.graphics.particles.help",
        "How much smoke, steam, dust and sparks fly through the air.",
        "Ile dymu, pary, pyłu i iskier unosi się w powietrzu.",
    ),
    (
        "setting.graphics.nature",
        "Grass, trees and terrain",
        "Trawa, drzewa i teren",
    ),
    (
        "setting.graphics.nature.help",
        "How dense the grass is, and how trees and the ground are drawn.",
        "Jak gęsta jest trawa oraz jak rysowane są drzewa i ziemia.",
    ),
    (
        "setting.graphics.snow_and_water",
        "Snow and water",
        "Śnieg i woda",
    ),
    (
        "setting.graphics.snow_and_water.help",
        "Snow with tracks in it, puddles, lakes and rivers.",
        "Śnieg ze śladami, kałuże, jeziora i rzeki.",
    ),
    (
        "setting.graphics.lamp_light",
        "Light of lamps",
        "Światło lamp",
    ),
    (
        "setting.graphics.lamp_light.help",
        "Glare of headlights, and light in tunnels, halls and cabs.",
        "Blask reflektorów oraz światło w tunelach, halach i kabinach.",
    ),
    (
        "setting.graphics.windscreen",
        "Windscreen",
        "Szyba kabiny",
    ),
    (
        "setting.graphics.windscreen.help",
        "Drops, streaks, snow and dirt on the glass, and the work of the wipers.",
        "Krople, zacieki, śnieg i brud na szybie oraz praca wycieraczek.",
    ),
    // sound
    ("setting.sound.enabled", "Sound", "Dźwięk"),
    (
        "setting.sound.enabled.help",
        "Switches all sound on or off.",
        "Włącza lub wyłącza cały dźwięk.",
    ),
    ("setting.sound.master", "Volume", "Głośność"),
    (
        "setting.sound.master.help",
        "The volume of everything.",
        "Głośność wszystkiego.",
    ),
    ("setting.sound.vehicle", "Volume of vehicles", "Głośność pojazdów"),
    (
        "setting.sound.vehicle.help",
        "Engines, wheels, brakes and the cab.",
        "Silniki, koła, hamulce i kabina.",
    ),
    (
        "setting.sound.environment",
        "Volume of the scenery",
        "Głośność scenerii",
    ),
    (
        "setting.sound.environment.help",
        "Things which stand beside the track: crossings, stations, animals.",
        "To, co stoi przy torze: przejazdy, stacje, zwierzęta.",
    ),
    (
        "setting.sound.ambient",
        "Volume of the surroundings",
        "Głośność otoczenia",
    ),
    (
        "setting.sound.ambient.help",
        "What is heard everywhere: wind, rain and thunder.",
        "To, co słychać wszędzie: wiatr, deszcz i burza.",
    ),
    ("setting.sound.radio", "Volume of the radio", "Głośność radia"),
    (
        "setting.sound.radio.help",
        "The radiotelephone and the broadcast receiver.",
        "Radiotelefon i odbiornik radiowy.",
    ),
    ("setting.sound.voice", "Volume of players", "Głośność graczy"),
    (
        "setting.sound.voice.help",
        "How loud the other players speak.",
        "Jak głośno mówią inni gracze.",
    ),
    ("setting.sound.interface", "Volume of menus", "Głośność menu"),
    (
        "setting.sound.interface.help",
        "Clicks and notes of the program itself.",
        "Kliknięcia i powiadomienia samego programu.",
    ),
    ("setting.sound.captions", "Captions", "Napisy"),
    (
        "setting.sound.captions.help",
        "Shows what is said on the radio and at stations as a text.",
        "Pokazuje tekstem to, co słychać przez radio i na stacjach.",
    ),
    (
        "setting.sound.in_background",
        "Sound in the background",
        "Dźwięk w tle",
    ),
    (
        "setting.sound.in_background.help",
        "The game is heard also when another program is in front.",
        "Grę słychać też wtedy, gdy na wierzchu jest inny program.",
    ),
    (
        "setting.sound.output",
        "Headphones or speakers",
        "Słuchawki lub głośniki",
    ),
    (
        "setting.sound.output.help",
        "What the sound is made for. Choose headphones to hear from which side something comes.",
        "Do czego dopasować dźwięk. Wybierz słuchawki, żeby słyszeć, z której strony coś nadchodzi.",
    ),
    (
        "setting.sound.output.auto",
        "As the device",
        "Według urządzenia",
    ),
    (
        "setting.sound.output.mono",
        "Mono",
        "Mono",
    ),
    (
        "setting.sound.output.stereo",
        "Stereo speakers",
        "Głośniki stereo",
    ),
    (
        "setting.sound.output.headphones",
        "Headphones",
        "Słuchawki",
    ),
    (
        "setting.sound.output.quad",
        "Four speakers",
        "Cztery głośniki",
    ),
    (
        "setting.sound.output.5.1",
        "Speakers 5.1",
        "Głośniki 5.1",
    ),
    (
        "setting.sound.output.6.1",
        "Speakers 6.1",
        "Głośniki 6.1",
    ),
    (
        "setting.sound.output.7.1",
        "Speakers 7.1",
        "Głośniki 7.1",
    ),
    (
        "setting.sound.head_radius",
        "Size of the head",
        "Rozmiar głowy",
    ),
    (
        "setting.sound.head_radius.help",
        "For headphones: half the distance between your ears, in millimetres. It decides how well directions are heard.",
        "Dla słuchawek: połowa odległości między uszami, w milimetrach. Od niej zależy, jak dobrze słychać kierunki.",
    ),
    (
        "setting.sound.voices",
        "Sounds at a time",
        "Liczba dźwięków naraz",
    ),
    (
        "setting.sound.voices.help",
        "The quietest sounds above this number aren't heard. Fewer is easier for the processor.",
        "Najcichszych dźwięków powyżej tej liczby nie słychać. Mniej to lżejsza praca procesora.",
    ),
    // interface
    (
        "setting.interface.scale",
        "Size of the interface",
        "Rozmiar interfejsu",
    ),
    (
        "setting.interface.scale.help",
        "Makes the panels and the texts larger or smaller.",
        "Powiększa lub zmniejsza panele i napisy.",
    ),
    ("setting.interface.background", "Ground of panels", "Tło paneli"),
    (
        "setting.interface.background.help",
        "From 0, through which one sees everything, to 1.",
        "Od 0, czyli przezroczystego, do 1.",
    ),
    ("setting.interface.hints", "Key hints", "Podpowiedzi klawiszy"),
    (
        "setting.interface.hints.help",
        "Shows the key beside the thing it works.",
        "Pokazuje klawisz obok rzeczy, do której służy.",
    ),
    (
        "setting.interface.pause_in_background",
        "Pause in the background",
        "Pauza w tle",
    ),
    (
        "setting.interface.pause_in_background.help",
        "The game stops when another program is in front. Not in a common session.",
        "Gra się zatrzymuje, gdy na wierzchu jest inny program. Nie dotyczy wspólnej sesji.",
    ),
    // realism
    (
        "setting.realism.wire_power",
        "Power from the wire",
        "Zasilanie z sieci",
    ),
    (
        "setting.realism.wire_power.help",
        "An electric engine runs only under a live wire.",
        "Pojazd elektryczny jedzie tylko pod siecią z napięciem.",
    ),
    (
        "setting.realism.pantographs_break",
        "Pantographs break",
        "Łamanie pantografów",
    ),
    (
        "setting.realism.pantographs_break.help",
        "A raised pantograph breaks where the wire ends.",
        "Podniesiony pantograf łamie się tam, gdzie kończy się sieć.",
    ),
    (
        "setting.realism.friction",
        "Grip of the rails",
        "Przyczepność szyn",
    ),
    (
        "setting.realism.friction.help",
        "How well wheels hold the rails against the usual. Less makes slipping easier.",
        "Jak dobrze koła trzymają się szyn w porównaniu ze zwykłym stanem. Mniej ułatwia poślizg.",
    ),
    (
        "setting.realism.couplers_break",
        "Couplers tear",
        "Zrywanie sprzęgów",
    ),
    (
        "setting.realism.couplers_break.help",
        "Couplers have slack, and tear when a long train is driven badly.",
        "Sprzęgi mają luz i zrywają się przy złym prowadzeniu długiego składu.",
    ),
    (
        "setting.realism.crash_damage",
        "Damage from crashes",
        "Uszkodzenia od zderzeń",
    ),
    (
        "setting.realism.crash_damage.help",
        "Crashes break couplers and throw vehicles off the rails.",
        "Zderzenia zrywają sprzęgi i wykolejają pojazdy.",
    ),
];
