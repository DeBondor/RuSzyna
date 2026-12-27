// SPDX-License-Identifier: MPL-2.0
//! Of putting a train together.

pub(super) const TEXTS: super::Table = &[
    ("coupling.coupler", "coupler", "sprzęg"),
    ("coupling.brake_pipe", "brake pipe", "przewód główny hamulca"),
    (
        "coupling.control",
        "control cable (multiple unit)",
        "sterowanie ukrotnione",
    ),
    (
        "coupling.high_voltage",
        "high voltage cable",
        "przewód wysokiego napięcia",
    ),
    ("coupling.gangway", "gangway", "przejście międzywagonowe"),
    ("coupling.main_pipe", "main reservoir pipe", "przewód zasilający"),
    ("coupling.heating", "train heating", "ogrzewanie elektryczne"),
    (
        "coupling.permanent",
        "permanent joint of a unit",
        "stałe połączenie w składzie",
    ),
    ("coupling.volts_24", "24 V cable", "przewód 24 V"),
    ("coupling.volts_110", "110 V cable", "przewód 110 V"),
    ("coupling.volts_3x400", "3x400 V cable", "przewód 3x400 V"),
    ("coupling.nothing", "nothing", "nic"),
    ("coupling.list", "{first}, {second}", "{first}, {second}"),
    ("coupling.control_unknown", "not given", "niepodany"),
    (
        "coupling.other_control",
        "The control cables don't fit: \"{first}\" and \"{second}\". One driver won't control both vehicles.",
        "Sterowanie ukrotnione nie pasuje: „{first}” i „{second}”. Jeden maszynista nie poprowadzi obu pojazdów.",
    ),
    (
        "coupling.other_engines",
        "An electric and a diesel engine can't be controlled together. The game will leave the control cable out.",
        "Pojazdu elektrycznego i spalinowego nie da się prowadzić w ukrotnieniu. Gra pominie przewód sterowania.",
    ),
    (
        "coupling.adapter",
        "The couplers are of different kinds: {first} and {second}. A real train would need an adapter; the game couples them.",
        "Sprzęgi są różnych typów: {first} i {second}. Prawdziwy pociąg potrzebowałby sprzęgu przejściowego; gra je połączy.",
    ),
    (
        "coupling.impossible",
        "Not both vehicles have a connection for: {what}. It will have no effect.",
        "Nie oba pojazdy mają złącze: {what}. Nie zadziała ono.",
    ),
    (
        "coupling.none",
        "These vehicles aren't coupled. The part behind will stay where it is.",
        "Te pojazdy nie są połączone. Tylna część zostanie na miejscu.",
    ),
    (
        "coupling.no_coupler",
        "Something is connected, but not the coupler itself, so the train will tear apart.",
        "Połączono przewody, ale nie sam sprzęg, więc skład się rozerwie.",
    ),
    (
        "coupling.no_brake_pipe",
        "The brake pipe isn't connected. The vehicles behind won't brake.",
        "Przewód główny nie jest połączony. Pojazdy z tyłu nie będą hamować.",
    ),
    (
        "coupling.cannot",
        "These ends can't be coupled at all. Turn one of the vehicles round or choose another.",
        "Tych końców nie da się połączyć. Obróć jeden z pojazdów albo wybierz inny.",
    ),
    (
        "coupling.gap",
        "There is a gap of more than half a metre between the vehicles, so the game will leave them uncoupled.",
        "Między pojazdami jest ponad pół metra przerwy, więc gra ich nie połączy.",
    ),
    (
        "train.empty",
        "There isn't a single vehicle in the train.",
        "W składzie nie ma żadnego pojazdu.",
    ),
    (
        "train.same_name",
        "Two vehicles are called \"{name}\". Every vehicle needs a name of its own.",
        "Dwa pojazdy nazywają się „{name}”. Każdy pojazd musi mieć własną nazwę.",
    ),
    (
        "train.no_driver",
        "Nobody drives this train. Put a driver into the cab of one of its vehicles.",
        "Nikt nie prowadzi tego pociągu. Umieść maszynistę w kabinie któregoś z pojazdów.",
    ),
    (
        "train.no_engine",
        "No vehicle of the train has an engine, so it won't move by itself.",
        "Żaden pojazd składu nie ma napędu, więc sam nie ruszy.",
    ),
    (
        "train.no_room",
        "The train is {length} m long, and there are only {room} m of rail where it begins. Its rear derails as soon as the drive begins.",
        "Skład ma {length} m, a na torze, na którym zaczyna, jest tylko {room} m szyn. Jego koniec wykolei się zaraz po starcie.",
    ),
    (
        "train.too_long",
        "The train is {length} m long. It won't fit most stations.",
        "Skład ma {length} m długości. Nie zmieści się na większości stacji.",
    ),
    (
        "train.last_coupled",
        "The last vehicle is coupled to nothing. Its coupling will be left out, so that it carries the signals of the end.",
        "Ostatni pojazd jest sprzęgnięty z niczym. Sprzęg zostanie pominięty, aby pojazd miał sygnały końca pociągu.",
    ),
    (
        "train.unknown_vehicle",
        "There is no definition of the vehicle {vehicle}. An add-on is missing, and the game will leave the vehicle out.",
        "Nie ma definicji pojazdu {vehicle}. Brakuje dodatku, a gra pominie ten pojazd.",
    ),
    (
        "train.not_rail",
        "\"{name}\" isn't a rail vehicle.",
        "„{name}” nie jest pojazdem szynowym.",
    ),
    (
        "train.no_load",
        "\"{name}\" takes no loads.",
        "„{name}” nie przyjmuje ładunku.",
    ),
    (
        "train.other_load",
        "\"{name}\" doesn't take the load \"{load}\". It takes: {loads}.",
        "„{name}” nie przyjmuje ładunku „{load}”. Przyjmuje: {loads}.",
    ),
    (
        "train.overloaded",
        "\"{name}\" carries {count} units of its load, and may carry {most}.",
        "„{name}” wiezie {count} jednostek ładunku, a może {most}.",
    ),
    (
        "train.no_brake_setting",
        "The brake of \"{name}\" has no setting {setting}.",
        "Hamulec pojazdu „{name}” nie ma nastawy {setting}.",
    ),
    (
        "train.driver_without_engine",
        "\"{name}\" has a driver and no engine. That is right only for a driving trailer.",
        "„{name}” ma maszynistę, a nie ma napędu. To dobrze tylko w wagonie sterowniczym.",
    ),
    (
        "train.not_saved",
        "There is no kept train {id}.",
        "Nie ma zapisanego składu {id}.",
    ),
    ("train.no_name", "Give the train a name.", "Podaj nazwę składu."),
    (
        "train.place_lost",
        "The train at line {line} of {file} isn't there any more. The scenery has changed; choose the train again.",
        "Pociągu z wiersza {line} pliku {file} już tam nie ma. Sceneria się zmieniła; wybierz pociąg ponownie.",
    ),
    (
        "train.too_many_cars",
        "A train can have at most {most} vehicles.",
        "Skład może mieć najwyżej {most} pojazdów.",
    ),
    (
        "train.no_such_car",
        "The train has {count} vehicles, so there are none from {first} to {last}.",
        "Skład ma {count} pojazdów, więc nie ma w nim tych od {first} do {last}.",
    ),
];
