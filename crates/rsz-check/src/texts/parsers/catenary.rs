// SPDX-License-Identifier: MPL-2.0
//! The messages about the overhead line: its files, what they refer to, and the types of lines. See [`super`].

use super::{Fault, Said, said};

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    said(
        "catenary.not-opened",
        "can't open the catenary file \"{file}\": {reason}",
        "nie można otworzyć pliku sieci „{file}” (powód: {reason})",
    ),
    said(
        "catenary.type",
        "Catenary: network type \"{kind}\" (file \"{file}\"): {fault}",
        "Typ sieci „{kind}” (plik „{file}”): <fault>",
    ),
    said(
        "catenary.type-unknown",
        "Catenary: unknown network type \"{kind}\", can't open file \"{file}\"",
        "Nieznany typ sieci „{kind}”: nie można otworzyć pliku „{file}”",
    ),
    said(
        "catenary.tables-wire",
        "Catenary: bad wire entry in \"{file}\" (line {line})",
        "Błędny wpis „wire” w „{file}” (wiersz {line})",
    ),
    said(
        "catenary.tables-rule",
        "Catenary: bad rule entry in \"{file}\" (line {line})",
        "Błędny wpis „rule” w „{file}” (wiersz {line})",
    ),
    said(
        "catenary.tables-spacing",
        "Catenary: bad spacing entry in \"{file}\" (line {line}), gaps don't add up to the span length",
        "Błędny wpis „spacing” w „{file}” (wiersz {line}): odstępy nie sumują się do długości przęsła",
    ),
    said(
        "catenary.defined-twice",
        "{kind} \"{name}\" is defined more than once (the file is included twice?); the copy is skipped",
        "{kind} „{name}” zdefiniowano więcej niż raz (plik dołączony dwa razy?); kopię pominięto",
    ),
    said(
        "catenary.no-place",
        "chain \"{name}\": a suspension or an anchor of it has no place; its spans there are left out",
        "odcinek sieci „{name}”: jedno z podwieszeń albo kotwień nie ma położenia; pominięto jego przęsła w tym miejscu",
    ),
    said(
        "catenary.anchor-file",
        "anchor \"{name}\" from \"{file}\" is on a pole of catenary file \"{other}\", which the scenery doesn't include",
        "kotwienie „{name}” z „{file}” jest na słupie z pliku sieci „{other}”, którego sceneria nie dołącza",
    ),
    said(
        "catenary.anchor-pole",
        "anchor \"{name}\" is on the pole of suspension \"{on}\", which isn't in the file or has no pole",
        "kotwienie „{name}” jest na słupie podwieszenia „{on}”, którego nie ma w pliku albo które nie ma słupa",
    ),
    said(
        "catenary.anchor-pole-of",
        "anchor \"{name}\" is on the pole of suspension \"{on}\", which isn't in the file or has no pole (file \"{file}\")",
        "kotwienie „{name}” jest na słupie podwieszenia „{on}”, którego nie ma w pliku „{file}” albo które nie ma słupa",
    ),
    said(
        "catenary.anchor-gantry",
        "anchor \"{name}\" is on mast {mast} of gantry \"{on}\", which isn't in the file or has no such mast",
        "kotwienie „{name}” jest na słupie {mast} bramki „{on}”, której nie ma w pliku albo która nie ma takiego słupa",
    ),
    said(
        "catenary.feeder-disconnector",
        "feeder \"{name}\" goes through disconnector \"{on}\", which isn't there",
        "zasilacz „{name}” idzie przez odłącznik „{on}”, którego nie ma",
    ),
    said(
        "catenary.disconnector-loop",
        "disconnector \"{name}\" goes from \"{from}\" to itself with no section insulator there, it does nothing",
        "odłącznik „{name}” łączy „{from}” z nim samym, a nie ma tam izolatora sekcyjnego; nic nie robi",
    ),
    said(
        "catenary.dust",
        "unknown key or wrong values: \"{line}\"",
        "nieznany klucz albo błędne wartości: „{line}”",
    ),
];

/// What is wrong in a file of the overhead line or in a type of a line.
#[rustfmt::skip]
pub(super) const FAULTS: &[Fault] = &[
    // any entry
    ("\"skin\" without a texture name", "„skin” bez nazwy tekstury"),
    ("incomplete \"node\" entry at the end of the file", "niepełny wpis „node” na końcu pliku"),
    ("unexpected token \"{word}\"", "niespodziewane „{word}”"),
    ("unexpected token \"{word}\" in a chain", "niespodziewane „{word}” w odcinku sieci (chain)"),
    ("unexpected token \"{word}\" in a gantry", "niespodziewane „{word}” w bramce (gantry)"),
    ("unexpected token \"{word}\" in an anchor", "niespodziewane „{word}” w kotwieniu (anchor)"),
    ("unexpected token \"{word}\" in an earthing", "niespodziewane „{word}” w uszynieniu (earthing)"),
    ("unexpected token \"{word}\" in a disconnector", "niespodziewane „{word}” w odłączniku (disconnector)"),
    ("unexpected token \"{word}\" in a substation", "niespodziewane „{word}” w podstacji (substation)"),
    ("unexpected token \"{word}\" in earthing", "uszynienie (earthing) kończy się na „{word}”"),
    ("unexpected token \"{word}\" in disconnector", "odłącznik (disconnector) kończy się na „{word}”"),
    ("unexpected token \"{word}\" in substation", "podstacja (substation) kończy się na „{word}”"),
    ("missing \"{word}\"", "brakuje „{word}”"),
    ("\"{key}\" needs a value", "„{key}” wymaga wartości"),
    ("\"{key}\" needs a number", "„{key}” wymaga liczby"),
    ("visibility range isn't a number", "zasięg widoczności nie jest liczbą"),
    ("node type \"{kind}\" isn't supported in a catenary file", "obiekt typu „{kind}” nie może być w pliku sieci"),
    (
        "chain refers to suspension \"{name}\" which isn't in the file; the chain is left out",
        "odcinek sieci wskazuje podwieszenie „{name}”, którego nie ma w pliku; odcinek pominięto",
    ),
    (
        "\"guy\" needs six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a pole takes up to 4 guys",
        "„guy” (odciąg) wymaga sześciu wartości: kierunek w stopniach, odległość w metrach (2 do 15), wysokość fundamentu w metrach (-3 do 3), obciążenie 22 albo 35, izolacja 0 albo 1, punkt na słupie 0 do 4; słup może mieć najwyżej 4 odciągi",
    ),
    (
        "\"guy\" of a gantry needs the mast (1 or 2) and then six values: direction in degrees, distance in metres (2 to 15), foundation height in metres (-3 to 3), load 22 or 35, insulated 0 or 1, point on the pole 0 to 4; a mast takes up to 4 guys",
        "„guy” (odciąg) bramki wymaga numeru słupa (1 albo 2) i sześciu wartości: kierunek w stopniach, odległość w metrach (2 do 15), wysokość fundamentu w metrach (-3 do 3), obciążenie 22 albo 35, izolacja 0 albo 1, punkt na słupie 0 do 4; słup może mieć najwyżej 4 odciągi",
    ),
    (
        "\"foundation\" needs two whole numbers 0-4: the execution and the texture of the cast foundation (0 - as the pole has it)",
        "„foundation” wymaga dwóch liczb całkowitych 0-4: wykonanie i tekstura fundamentu (0 – jak ma słup)",
    ),
    (
        "\"number\" needs the km of the line (0-9999) and the number of the support on it (1-999), then optionally \"manual\"",
        "„number” wymaga kilometra linii (0-9999) i numeru słupa na nim (1-999), potem może być „manual”",
    ),
    // gantries
    ("a gantry has two masts", "bramka ma dwa słupy"),
    ("\"mast\" needs a type and three numbers", "„mast” wymaga typu i trzech liczb"),
    ("\"tip\" goes after the one mast of a single beam element", "„tip” ma stać za jedynym słupem półbramki"),
    ("\"tip\" needs three numbers", "„tip” wymaga trzech liczb"),
    (
        "a gantry needs a beam and two masts (or one mast and the tip of a single beam element)",
        "bramka wymaga belki i dwóch słupów (albo jednego słupa i końca półbramki)",
    ),
    // anchors
    ("\"safety\" takes up or down: the way the arms 4600 of the device go", "„safety” przyjmuje up albo down: kierunek ramion 4600 urządzenia"),
    ("\"insulators\" takes new, old, messenger or contact", "„insulators” przyjmuje new, old, messenger albo contact"),
    ("\"guide\" takes new or old", "„guide” przyjmuje new albo old"),
    (
        "\"dismantled\" takes intact, cut, looted, gone, construction or working",
        "„dismantled” przyjmuje intact, cut, looted, gone, construction albo working",
    ),
    ("\"dismantled_weights\" takes guide, scattered or scrapped", "„dismantled_weights” przyjmuje guide, scattered albo scrapped"),
    ("\"{key}\" goes up to 3 m either way", "„{key}” może wynosić najwyżej 3 m w każdą stronę"),
    ("an anchor needs \"pole\" and \"toward\"", "kotwienie wymaga „pole” i „toward”"),
    // chains
    ("\"middle_dismantled\" takes intact, cut, looted, gone or construction", "„middle_dismantled” przyjmuje intact, cut, looted, gone albo construction"),
    (
        "\"dismantled\" needs one of: intact, wires, looted, poles, construction, messenger_only, bare",
        "„dismantled” wymaga jednego z: intact, wires, looted, poles, construction, messenger_only, bare",
    ),
    ("\"dismantled_hangers\" takes on or off", "„dismantled_hangers” przyjmuje on albo off"),
    (
        "\"shared\" needs a suspension (or \"start\") and \"on\" or \"off\"",
        "„shared” wymaga podwieszenia (albo „start”) oraz „on” albo „off”",
    ),
    ("the chain has no \"power\"", "odcinek sieci nie ma „power”"),
    ("a chain needs at least two suspensions", "odcinek sieci wymaga co najmniej dwóch podwieszeń"),
    (
        "\"middle_ground\" takes for each side (before and after the middle) a count of samples (0 to 60) and as many heights over the rail heads, up to 10 m",
        "„middle_ground” przyjmuje dla każdej strony (przed środkiem i za nim) liczbę próbek (0 do 60) i tyle samo wysokości nad główką szyny, do 10 m",
    ),
    ("insulator kind \"{kind}\" isn't \"resin\" or \"ceramic\"", "rodzaj izolatora „{kind}” to nie „resin” ani „ceramic”"),
    ("connection card \"{card}\" isn't 0642, 0648, 0650 or 0652", "karta połączenia „{card}” to nie 0642, 0648, 0650 ani 0652"),
    // earthings
    ("unknown end \"{kind}\" of an earthing (anchor, plain, split or none)", "nieznany koniec uszynienia „{kind}” (anchor, plain, split albo none)"),
    ("unknown state of the wires \"{word}\" (new, worn, black or tarnished)", "nieznany stan lin „{word}” (new, worn, black albo tarnished)"),
    ("an earthing gives either \"from ... to\" or \"poles\", not both", "uszynienie podaje albo „from ... to”, albo „poles”, nie jedno i drugie"),
    ("an earthing section needs both \"from\" and \"to\"", "sekcja uszynienia wymaga „from” i „to”"),
    ("an earthing needs at least two poles", "uszynienie wymaga co najmniej dwóch słupów"),
    ("bad \"{key}\" value \"{word}\" of holder {pole}", "błędna wartość „{key}” uchwytu {pole}: „{word}”"),
    ("holder of pole \"{pole}\", which isn't on the earthing", "uchwyt na słupie „{pole}”, którego nie ma w uszynieniu"),
    // disconnectors and substations
    ("unknown state \"{word}\" of a disconnector (closed, open or earthed)", "nieznany stan odłącznika „{word}” (closed, open albo earthed)"),
    ("\"{key}\" needs a number of metres from the pole, up to a span either way", "„{key}” wymaga liczby metrów od słupa, najwyżej o przęsło w każdą stronę"),
    ("a disconnector needs a name (events switch it by the name)", "odłącznik wymaga nazwy (zdarzenia przełączają go po nazwie)"),
    (
        "a disconnector needs \"from <chain> <suspension>\" and \"to <chain> <suspension>\"",
        "odłącznik wymaga „from” i „to”, a po każdym odcinka sieci i podwieszenia",
    ),
    ("\"at\" needs three numbers", "„at” wymaga trzech liczb"),
    ("bad \"{key}\"", "błędne „{key}”"),
    ("bad \"{key}\" of outlet {name}", "błędne „{key}” zasilacza {name}"),
    ("a substation needs a name (the chains name it as their power source)", "podstacja wymaga nazwy (odcinki sieci wskazują ją jako źródło zasilania)"),
    ("a substation needs \"at <x> <y> <z>\"", "podstacja wymaga „at” i trzech współrzędnych"),
    // suspensions
    ("\"support\" needs exactly one node name", "„support” wymaga dokładnie jednej nazwy obiektu"),
    ("\"scheme\" needs two numbers: catalogue card and variant", "„scheme” wymaga dwóch liczb: karty katalogowej i wykonania"),
    ("\"insulators\" needs exactly one set name", "„insulators” wymaga dokładnie jednej nazwy zestawu"),
    ("\"override\" needs a role and a part", "„override” wymaga roli i części"),
    ("\"{key}\" needs exactly one texture name", "„{key}” wymaga dokładnie jednej nazwy tekstury"),
    ("\"{key}\" needs three numbers: a point in scenery coordinates", "„{key}” wymaga trzech liczb: punktu we współrzędnych scenerii"),
    (
        "\"spread\" needs three numbers: the point on the console in the plane of the cantilever",
        "„spread” wymaga trzech liczb: punktu na konsoli w płaszczyźnie wysięgnika",
    ),
    (
        "\"pole\" needs a pole type and three numbers: the pole axis at the rail head in scenery coordinates",
        "„pole” wymaga typu słupa i trzech liczb: osi słupa na poziomie główki szyny we współrzędnych scenerii",
    ),
    ("\"umbrella\" needs exactly one name", "„umbrella” wymaga dokładnie jednej nazwy"),
    (
        "\"pull_from\" needs exactly one name: the pull-off on the next track this one goes on from",
        "„pull_from” wymaga dokładnie jednej nazwy: odciągu na sąsiednim torze, od którego ten jest dalszym ciągiem",
    ),
    ("\"{key}\" takes no values", "„{key}” nie przyjmuje wartości"),
    ("\"arrester\" needs one number: metres below the default place, 0-5", "„arrester” (odgromnik) wymaga jednej liczby: metrów poniżej zwykłego miejsca, 0-5"),
    (
        "\"arrester_lead_at\" needs one number: metres from the pole to the clamp on the messenger, 0.3-10, negative - in the span on the other side of the pole",
        "„arrester_lead_at” wymaga jednej liczby: metrów od słupa do zacisku na linie nośnej, 0.3-10, ujemna – w przęśle po drugiej stronie słupa",
    ),
    (
        "\"arrester_earth_at\" needs one number: metres from the pole along the earthing rope, 0.1-5",
        "„arrester_earth_at” wymaga jednej liczby: metrów od słupa wzdłuż liny uszynienia, 0.1-5",
    ),
    ("\"dismantled_steady\" needs \"hang\" or \"off\"", "„dismantled_steady” wymaga „hang” albo „off”"),
    ("\"dismantled_insulators\" needs \"strut\", \"stay\" or \"both\"", "„dismantled_insulators” wymaga „strut”, „stay” albo „both”"),
    ("\"{key}\" needs one number of degrees, -75 to 75", "„{key}” wymaga jednej liczby stopni, od -75 do 75"),
    (
        "\"sign\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant, \"back\" and \"above\"",
        "„sign” wymaga wskaźnika (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), potem mogą być wariant tekstury, „back” i „above”",
    ),
    (
        "\"sign2\" needs an indicator (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), then optionally the texture variant and \"above\"",
        "„sign2” wymaga wskaźnika (we1, we2a, we3a, we4a-c, we8a-c, we9a-b), potem mogą być wariant tekstury i „above”",
    ),
    (
        "\"stay_hole\" needs one number: the hole of the stay end the pin goes through, from the eye, from 1",
        "„stay_hole” wymaga jednej liczby: otworu w końcówce odciągu, przez który przechodzi sworzeń, licząc od ucha, od 1",
    ),
    (
        "\"cord_band\" needs a part and a number from -3 to 3: the band on the strut the cord goes to and its distance from the head clamp (+ towards the pole), metres",
        "„cord_band” wymaga części i liczby od -3 do 3: obejmy na rurze wysięgnika, do której idzie linka, i jej odległości od uchwytu głowicy (+ w stronę słupa), w metrach",
    ),
    ("\"lean\" needs one number of degrees, up to 10", "„lean” wymaga jednej liczby stopni, najwyżej 10"),
    (
        "\"pole_lift\" needs one number of metres, up to 3: the pole raised (+) or lowered (-) against the rail head",
        "„pole_lift” wymaga jednej liczby metrów, najwyżej 3: słup podniesiony (+) albo obniżony (-) względem główki szyny",
    ),
    (
        "\"foundation_lift\" needs one number of metres, up to 3: the cast foundation raised (+) or lowered (-) against the pole",
        "„foundation_lift” wymaga jednej liczby metrów, najwyżej 3: fundament podniesiony (+) albo obniżony (-) względem słupa",
    ),
    (
        "\"stay_shift\" needs one number from -2.5 to 2.5: the top mount moved up (+) or down (-), metres",
        "„stay_shift” wymaga jednej liczby od -2.5 do 2.5: górne mocowanie przesunięte w górę (+) albo w dół (-), w metrach",
    ),
    (
        "\"strut_shift\" needs one number from -2.5 to 2.5: the bottom (strut) mount moved up (+) or down (-), metres",
        "„strut_shift” wymaga jednej liczby od -2.5 do 2.5: dolne mocowanie (rury) przesunięte w górę (+) albo w dół (-), w metrach",
    ),
    (
        "\"rope_shift\" needs one number from -2.5 to 2.5: the messenger moved along the cantilever, towards the pole (+), metres",
        "„rope_shift” wymaga jednej liczby od -2.5 do 2.5: lina nośna przesunięta wzdłuż wysięgnika, w stronę słupa (+), w metrach",
    ),
    (
        "\"turn_by_hand\" needs one number of degrees, up to 30: the cantilever turned on its hinge",
        "„turn_by_hand” wymaga jednej liczby stopni, najwyżej 30: wysięgnik obrócony na przegubie",
    ),
    (
        "\"stay_gap\" needs one number from 0 to 2.5: the stay clamp from the head clamp along the strut, metres",
        "„stay_gap” wymaga jednej liczby od 0 do 2.5: odległość uchwytu odciągu od uchwytu głowicy wzdłuż rury, w metrach",
    ),
    (
        "\"arms_spread\" needs one number from 0 to 2.5: half the spacing of the arms of the set along the track, metres",
        "„arms_spread” wymaga jednej liczby od 0 do 2.5: połowa rozstawu ramion zestawu wzdłuż toru, w metrach",
    ),
    (
        "\"cord_shift\" needs one number from -2.5 to 2.5: the cord clamp moved along the steady arm tube, towards the pole (+), metres",
        "„cord_shift” wymaga jednej liczby od -2.5 do 2.5: zacisk linki przesunięty wzdłuż rury ramienia odciągowego, w stronę słupa (+), w metrach",
    ),
    ("explicit points need \"at\" and either \"attach\" or \"pole\"", "punkty podane wprost wymagają „at” oraz „attach” albo „pole”"),
    ("\"attach\" and \"pole\" can't be used together", "„attach” i „pole” nie mogą wystąpić razem"),
    ("explicit points need a \"scheme\"", "punkty podane wprost wymagają „scheme”"),
    ("\"{key}\" needs a \"pole\"", "„{key}” wymaga „pole”"),
    ("no spans listed under \"messenger\" or \"contact\"", "nie podano żadnego przęsła w „messenger” ani „contact”"),
    ("more than two spans listed under \"messenger\"", "w „messenger” podano więcej niż dwa przęsła"),
    ("duplicate suspension name", "powtórzona nazwa podwieszenia"),
    // types of lines
    ("missing entry \"{key}\"", "brakuje wpisu „{key}”"),
    ("entry \"{key}\" is not a number", "wpis „{key}” nie jest liczbą"),
    ("entry \"{key}\" is not a number, it is left out", "wpis „{key}” nie jest liczbą; pominięto go"),
    ("wire \"{name}\" isn't listed in traction_tables.txt", "przewodu „{name}” nie ma w traction_tables.txt"),
    ("hanger table \"{name}\" isn't listed in traction_tables.txt", "tabeli wieszaków „{name}” nie ma w traction_tables.txt"),
    (
        "hanger wire \"{name}\" isn't listed in traction_tables.txt, the hangers have no wire data",
        "linki wieszaków „{name}” nie ma w traction_tables.txt; wieszaki nie mają danych linki",
    ),
    ("hanger wire \"{name}\" isn't listed in traction_tables.txt, L10 is used", "linki wieszaków „{name}” nie ma w traction_tables.txt; użyto L10"),
    ("entry \"catenary_wire_metal\" has to be copper, steel or bronze", "wpis „catenary_wire_metal” ma być copper, steel albo bronze"),
    ("\"{key}\" has to be 1 or 2", "„{key}” ma wynosić 1 albo 2"),
    ("\"{key}\" has to be greater than zero", "„{key}” ma być większe od zera"),
    ("entry \"y_length\" needs pairs of numbers: minimum span and Y length", "wpis „y_length” wymaga par liczb: najmniejsze przęsło i długość liny Y"),
    ("\"y_tension\" has to be lower than \"catenary_tension\"", "„y_tension” ma być mniejsze niż „catenary_tension”"),
];
