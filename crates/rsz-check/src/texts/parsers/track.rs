// SPDX-License-Identifier: MPL-2.0
//! What `rsz-track` says of roads, catenary files, power lines and their catalogues. See [`super`].
//!
//! Those of an entry stand behind its name, and those of a catenary file behind that of the file, so the text behind the
//! colon is a message of its own here.

use super::{Said, said};

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    said(
        "track.of-entry",
        "{kind} \"{name}\": {problem}",
        "{kind} „{name}”: <problem>",
    ),
    said(
        "track.unknown-property",
        "unknown property \"{word}\"",
        "nieznana właściwość „{word}”",
    ),
    said(
        "track.entry-ends",
        "expected {what}, but the entry ends",
        "oczekiwano wartości[[ (<what>)]], a wpis się kończy",
    ),
    // roads
    said(
        "road.no-barrier",
        "\"{text}\" isn't a barrier, it is left out",
        "„{text}” nie jest opisem bariery, pominięto",
    ),
    said(
        "road.no-bus-bay",
        "\"{text}\" isn't a bus bay, it is left out",
        "„{text}” nie jest opisem zatoki autobusowej, pominięto",
    ),
    said(
        "road.no-bridge",
        "\"{text}\" isn't a bridge, it is left out",
        "„{text}” nie jest opisem mostu, pominięto",
    ),
    said(
        "road.no-lanes",
        "there are no lanes, a single one is taken",
        "nie ma pasów ruchu, przyjęto jeden",
    ),
    said(
        "road.no-lanes-at-end",
        "there are no lanes at the end, a single one is taken",
        "na końcu nie ma pasów ruchu, przyjęto jeden",
    ),
    said(
        "road.environment",
        "unknown environment \"{name}\", flat is taken",
        "nieznane otoczenie „{name}”, przyjęto flat",
    ),
    said(
        "road.no-lane",
        "there is no lane \"{name}\"",
        "nie ma pasa „{name}”",
    ),
    said(
        "road.no-lane-in",
        "there is no lane {lane} leading in",
        "nie ma pasa {lane}, który tu dochodzi",
    ),
    said(
        "road.not-neighbours",
        "lanes \"{first}\" and \"{second}\" aren't neighbours",
        "pasy „{first}” i „{second}” nie leżą obok siebie",
    ),
    said(
        "road.no-arm",
        "there is no arm {number}",
        "nie ma ramienia {number}",
    ),
    said(
        "road.arms",
        "there are {arms} arms, expected 2 to 4",
        "liczba ramion to {arms}, oczekiwano od 2 do 4",
    ),
    said(
        "catenary.no-tables",
        "Catenary: can't open file \"{file}\", hanger spacing and wire data unavailable",
        "Sieć trakcyjna: nie można otworzyć pliku „{file}”, brak danych o wieszakach i przewodach",
    ),
    said(
        "catenary.no-network",
        "Catenary: unknown network type \"{symbol}\", can't open file \"{file}\"",
        "Sieć trakcyjna: nieznany typ sieci „{symbol}”, nie można otworzyć pliku „{file}”",
    ),
    said(
        "sweep.unknown-anchor",
        "unknown anchor \"{anchor}\", the origin is taken",
        "nieznany punkt zaczepienia „{anchor}”, przyjęto początek układu",
    ),
    // catenary files
    said(
        "catenary.bad-entry",
        "Bad catenary file \"{file}\", suspension \"{entry}\": {reason}",
        "Błąd w pliku sieci trakcyjnej „{file}”, wpis „{entry}”: <reason>",
    ),
    said(
        "catenary.bad-file",
        "Bad catenary file \"{file}\": {reason}",
        "Błąd w pliku sieci trakcyjnej „{file}”: <reason>",
    ),
    said("catenary.missing", "missing \"{word}\"", "brakuje „{word}”"),
    said("catenary.needs-value", "\"{key}\" needs a value", "„{key}” wymaga wartości"),
    said("catenary.needs-number", "\"{key}\" needs a number", "„{key}” wymaga liczby"),
    said("catenary.needs-three", "\"{key}\" needs three numbers", "„{key}” wymaga trzech liczb"),
    said(
        "catenary.needs-point",
        "\"{key}\" needs three numbers: a point in scenery coordinates",
        "„{key}” wymaga trzech liczb: punktu we współrzędnych scenerii",
    ),
    said(
        "catenary.needs-metres",
        "\"{key}\" needs a number of metres from the pole, up to a span either way",
        "„{key}” wymaga liczby metrów od słupa, najwyżej jednego przęsła w każdą stronę",
    ),
    said("catenary.needs-pole", "\"{key}\" needs a \"pole\"", "„{key}” wymaga „pole”"),
    said("catenary.unexpected", "unexpected token \"{word}\"", "nieoczekiwane słowo „{word}”"),
    said(
        "catenary.unexpected-in",
        "unexpected token \"{word}\" in {place}",
        "nieoczekiwane słowo „{word}” (wpis: {place})",
    ),
    said(
        "catenary.node-type",
        "node type \"{kind}\" isn't supported in a catenary file",
        "wpis rodzaju „{kind}” nie może być w pliku sieci trakcyjnej",
    ),
    said(
        "catenary.foundation",
        "\"foundation\" needs two whole numbers 0-4: the execution and the texture of the cast foundation (0 - as the pole has it)",
        "„foundation” wymaga dwóch liczb całkowitych 0-4: wykonania i tekstury fundamentu (0 - jak ma słup)",
    ),
    said(
        "catenary.plate",
        "\"number\" needs the km of the line (0-9999) and the number of the support on it (1-999), then optionally \"manual\"",
        "„number” wymaga kilometra linii (0-9999) i numeru podpory na nim (1-999), a po nich może być „manual”",
    ),
    said(
        "catenary.visibility",
        "visibility range isn't a number",
        "zasięg widoczności nie jest liczbą",
    ),
    said(
        "catenary.skin",
        "\"skin\" without a texture name",
        "„skin” bez nazwy tekstury",
    ),
    said(
        "catenary.node-incomplete",
        "incomplete \"node\" entry at the end of the file",
        "niepełny wpis „node” na końcu pliku",
    ),
    said("catenary.two-masts", "a gantry has two masts", "bramka ma dwa słupy"),
    said(
        "catenary.mast",
        "\"mast\" needs a type and three numbers",
        "„mast” wymaga typu i trzech liczb",
    ),
    said(
        "catenary.tip",
        "\"tip\" goes after the one mast of a single beam element",
        "„tip” stoi po jedynym słupie pojedynczego wysięgnika",
    ),
    said(
        "catenary.middle-dismantled",
        "\"middle_dismantled\" takes intact, cut, looted, gone or construction",
        "„middle_dismantled” przyjmuje intact, cut, looted, gone albo construction",
    ),
    said(
        "catenary.dismantled",
        "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only, bare",
        "„dismantled” wymaga jednego z: intact, wires, looted, poles, construction, messenger_only, bare",
    ),
    said(
        "catenary.dismantled-hangers",
        "\"dismantled_hangers\" takes on or off",
        "„dismantled_hangers” przyjmuje on albo off",
    ),
    said(
        "catenary.shared",
        "\"shared\" needs a suspension (or \"start\") and \"on\" or \"off\"",
        "„shared” wymaga podwieszenia (albo „start”) i „on” albo „off”",
    ),
    said(
        "catenary.safety",
        "\"safety\" takes up or down: the way the arms 4600 of the device go",
        "„safety” przyjmuje up albo down: kierunek ramion 4600 urządzenia",
    ),
    said(
        "catenary.insulators",
        "\"insulators\" takes new, old, messenger or contact",
        "„insulators” przyjmuje new, old, messenger albo contact",
    ),
    said(
        "catenary.guide",
        "\"guide\" takes new or old",
        "„guide” przyjmuje new albo old",
    ),
    said(
        "catenary.anchor-dismantled",
        "\"dismantled\" takes intact, cut, looted, gone, construction or working",
        "„dismantled” przyjmuje intact, cut, looted, gone, construction albo working",
    ),
    said(
        "catenary.weights",
        "\"dismantled_weights\" takes guide, scattered or scrapped",
        "„dismantled_weights” przyjmuje guide, scattered albo scrapped",
    ),
    said(
        "catenary.lift",
        "\"{key}\" goes up to 3 m either way",
        "„{key}” wynosi najwyżej 3 m w górę lub w dół",
    ),
    said(
        "catenary.anchor-needs",
        "an anchor needs \"pole\" and \"toward\"",
        "kotwienie wymaga „pole” i „toward”",
    ),
    said("catenary.no-power", "the chain has no \"power\"", "łańcuch nie ma „power”"),
    said(
        "catenary.short-chain",
        "a chain needs at least two suspensions",
        "łańcuch wymaga co najmniej dwóch podwieszeń",
    ),
    said(
        "catenary.middle-ground",
        "\"middle_ground\" takes for each side (before and after the middle) a count of samples (0 to 60) and as many heights over the rail heads, up to 10 m",
        "„middle_ground” przyjmuje dla każdej strony (przed środkiem i za nim) liczbę próbek (0 do 60) i tyle samo wysokości nad główkami szyn, do 10 m",
    ),
    said(
        "catenary.insulator",
        "insulator kind \"{kind}\" isn't \"resin\" or \"ceramic\"",
        "rodzaj izolatora „{kind}” to nie „resin” ani „ceramic”",
    ),
    said(
        "catenary.card",
        "connection card \"{card}\" isn't 0642, 0648, 0650 or 0652",
        "karta połączenia „{card}” to nie 0642, 0648, 0650 ani 0652",
    ),
    said(
        "catenary.earthing-end",
        "unknown end \"{kind}\" of an earthing (anchor, plain, split or none)",
        "nieznane zakończenie „{kind}” uszynienia (anchor, plain, split albo none)",
    ),
    said(
        "catenary.earthing-wires",
        "unknown state of the wires \"{word}\" (new, worn, black or tarnished)",
        "nieznany stan przewodów „{word}” (new, worn, black albo tarnished)",
    ),
    said(
        "catenary.earthing-both",
        "an earthing gives either \"from ... to\" or \"poles\", not both",
        "uszynienie podaje albo „from ... to”, albo „poles”, nie jedno i drugie",
    ),
    said(
        "catenary.earthing-half",
        "an earthing section needs both \"from\" and \"to\"",
        "odcinek uszynienia wymaga i „from”, i „to”",
    ),
    said(
        "catenary.earthing-poles",
        "an earthing needs at least two poles",
        "uszynienie wymaga co najmniej dwóch słupów",
    ),
    said(
        "catenary.earthing-holder",
        "holder of pole \"{pole}\", which isn't on the earthing",
        "uchwyt słupa „{pole}”, którego nie ma na uszynieniu",
    ),
    said(
        "catenary.disconnector-state",
        "unknown state \"{word}\" of a disconnector (closed, open or earthed)",
        "nieznany stan „{word}” odłącznika (closed, open albo earthed)",
    ),
    said(
        "catenary.disconnector-name",
        "a disconnector needs a name (events switch it by the name)",
        "odłącznik musi mieć nazwę (po niej przestawiają go zdarzenia)",
    ),
    said(
        "catenary.disconnector-ends",
        "a disconnector needs \"from <chain> <suspension>\" and \"to <chain> <suspension>\"",
        "odłącznik wymaga „from” i „to”, a po każdym łańcucha i podwieszenia",
    ),
    said("catenary.bad-word", "bad \"{word}\"", "zła wartość „{word}”"),
    said(
        "catenary.bad-of-outlet",
        "bad \"{word}\" of outlet {outlet}",
        "zła wartość „{word}” zasilacza {outlet}",
    ),
    said(
        "catenary.substation-name",
        "a substation needs a name (the chains name it as their power source)",
        "podstacja musi mieć nazwę (łańcuchy podają ją jako swoje zasilanie)",
    ),
    said(
        "catenary.substation-place",
        "a substation needs \"at <x> <y> <z>\"",
        "podstacja wymaga „at” i trzech współrzędnych",
    ),
    said(
        "catenary.points",
        "explicit points need \"at\" and either \"attach\" or \"pole\"",
        "podane punkty wymagają „at” oraz „attach” albo „pole”",
    ),
    said(
        "catenary.attach-and-pole",
        "\"attach\" and \"pole\" can't be used together",
        "„attach” i „pole” nie mogą być razem",
    ),
    said(
        "catenary.points-scheme",
        "explicit points need a \"scheme\"",
        "podane punkty wymagają „scheme”",
    ),
    said(
        "catenary.no-spans",
        "no spans listed under \"messenger\" or \"contact\"",
        "pod „messenger” ani „contact” nie ma żadnego przęsła",
    ),
    said(
        "catenary.many-spans",
        "more than two spans listed under \"messenger\"",
        "pod „messenger” są więcej niż dwa przęsła",
    ),
    said("catenary.twice", "duplicate suspension name", "nazwa podwieszenia się powtarza"),
    said(
        "catenary.chain-refers",
        "chain refers to suspension \"{name}\" which isn't in the file; the chain is left out",
        "łańcuch wskazuje podwieszenie „{name}”, którego nie ma w pliku; pominięto go",
    ),
    said(
        "catenary.feeder-nowhere",
        "feeder \"{feeder}\" goes through disconnector \"{name}\", which isn't there",
        "zasilacz „{feeder}” idzie przez odłącznik „{name}”, którego nie ma",
    ),
    said(
        "catenary.cable-taken",
        "a feeder goes through disconnector \"{name}\", its cable can't go to another disconnector as well",
        "przez odłącznik „{name}” idzie zasilacz, więc jego kabel nie może iść też do innego odłącznika",
    ),
    said(
        "catenary.cable-nowhere",
        "the cable of disconnector \"{name}\" goes to \"{other}\", which isn't a disconnector with a free end of a cable",
        "kabel odłącznika „{name}” idzie do „{other}”, a to nie jest odłącznik z wolnym końcem kabla",
    ),
    said(
        "catenary.disconnector-idle",
        "disconnector \"{name}\" goes from \"{chain}\" to itself with no section insulator there, it does nothing",
        "odłącznik „{name}” łączy „{chain}” z nim samym, a nie ma tam izolatora sekcyjnego, więc nic nie robi",
    ),
    said(
        "catenary.disconnector-nowhere",
        "disconnector \"{name}\" points at a chain or a suspension which isn't there",
        "odłącznik „{name}” wskazuje łańcuch albo podwieszenie, których nie ma",
    ),
    said(
        "catenary.cut-off",
        "{cut} of {count} spans of the overhead line are cut off from their substation and have no voltage",
        "przęsła sieci trakcyjnej odcięte od swojej podstacji i bez napięcia: {cut} z {count}",
    ),
    // power lines
    said(
        "powerline.luminaire-box",
        "the luminaire \"{code}\" is drawn as a box: {why}",
        "oprawa „{code}” jest rysowana jako pudełko[[: <why>]]",
    ),
    said(
        "powerline.model-without-points",
        "its model has no points",
        "jej model nie ma punktów",
    ),
    said(
        "powerline.model-without-part",
        "its model has no part \"{name}\"",
        "jej model nie ma części „{name}”",
    ),
    said(
        "powerline.model-without-shape",
        "there is no shape in its model",
        "w jej modelu nie ma żadnej bryły",
    ),
];
