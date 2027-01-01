// SPDX-License-Identifier: MPL-2.0
//! The messages about roads with their bays and bridges, junctions, the points of the traffic, power lines and their poles and towers.
//! See [`super`].

use super::{Fault, Said, said};

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    said("road.fault", "road \"{name}\": {fault}", "droga „{name}”: <fault>"),
    said("junction.fault", "junction \"{name}\": {fault}", "skrzyżowanie „{name}”: <fault>"),
    said("crossing.fault", "crossing \"{name}\": {fault}", "przejazd „{name}”: <fault>"),
    said("spawn.fault", "spawn \"{name}\": {fault}", "źródło pojazdów „{name}”: <fault>"),
    said("despawn.fault", "despawn \"{name}\": {fault}", "ujście pojazdów „{name}”: <fault>"),
    said("crosswalk.fault", "crosswalk \"{name}\": {fault}", "przejście dla pieszych „{name}”: <fault>"),
    said("powerline.fault", "powerline \"{name}\": {fault}", "linia energetyczna „{name}”: <fault>"),
    said("powerpole.fault", "powerpole \"{name}\": {fault}", "słup „{name}”: <fault>"),
    said("track.fault", "track \"{name}\": {fault}", "tor „{name}”: <fault>"),
    said(
        "isolated.no-track",
        "isolated \"{name}\": there is no track \"{track}\" before this place",
        "odcinek izolowany „{name}”: przed tym miejscem nie ma toru „{track}”",
    ),
    said(
        "area.of-itself",
        "area \"{name}\": \"{part}\" can't be a part of itself",
        "obszar „{name}”: „{part}” nie może być częścią samego siebie",
    ),
];

/// What is wrong with a thing beside the line.
#[rustfmt::skip]
pub(super) const FAULTS: &[Fault] = &[
    // tracks
    ("there is no event \"{name}\"", "nie ma zdarzenia „{name}”"),
    ("there is no memory cell \"{name}\"", "nie ma komórki pamięci „{name}”"),
    // any value
    ("expected {what}, but the entry ends", "wpis kończy się za wcześnie; brakuje: <what>"),
    ("expected a number for {what}, found \"{found}\"", "oczekiwano liczby (<what>), a jest „{found}”"),
    ("unknown property \"{word}\"", "nieznana właściwość „{word}”"),
    // roads
    ("unknown environment \"{word}\", flat is taken", "nieznane otoczenie „{word}”; przyjęto flat"),
    ("expected left, right or both for {of}, found \"{found}\"", "oczekiwano left, right albo both (<of>), a jest „{found}”"),
    ("expected none, shoulder or sidewalk for a side, found \"{found}\"", "oczekiwano none, shoulder albo sidewalk dla pobocza, a jest „{found}”"),
    ("expected white, orange or none for the markings, found \"{found}\"", "oczekiwano white, orange albo none dla oznakowania, a jest „{found}”"),
    ("expected gap, painted or island for a median, found \"{found}\"", "oczekiwano gap, painted albo island dla pasa rozdzielającego, a jest „{found}”"),
    ("expected paved or dirt for the surface, found \"{found}\"", "oczekiwano paved albo dirt dla nawierzchni, a jest „{found}”"),
    ("\"{word}\" isn't a barrier, it is left out", "„{word}” to nie jest opis bariery; pominięto"),
    ("\"{word}\" isn't a bus bay, it is left out", "„{word}” to nie jest opis zatoki autobusowej; pominięto"),
    ("\"{word}\" isn't a bridge, it is left out", "„{word}” to nie jest opis mostu; pominięto"),
    ("there are no lanes, a single one is taken", "nie ma żadnego pasa ruchu; przyjęto jeden"),
    ("there are no lanes at the end, a single one is taken", "na końcu nie ma żadnego pasa ruchu; przyjęto jeden"),
    (
        "it gains more than two lanes at once: those past the second can't be got onto",
        "przybywa naraz więcej niż dwa pasy ruchu; na te za drugim nie da się wjechać",
    ),
    ("it has lanes which lead nowhere, as their direction ends within it", "ma pasy ruchu donikąd, bo ich kierunek kończy się na tej drodze"),
    ("there is no lane \"{name}\"", "nie ma pasa ruchu „{name}”"),
    ("expected width or velocity of a lane, found \"{found}\"", "oczekiwano width albo velocity pasa ruchu, a jest „{found}”"),
    ("there are no lanes \"{first}\" and \"{second}\"", "nie ma pasów ruchu „{first}” i „{second}”"),
    ("lanes \"{first}\" and \"{second}\" aren't neighbours", "pasy ruchu „{first}” i „{second}” nie sąsiadują ze sobą"),
    ("expected both, none, ab or ba for lanes, found \"{found}\"", "oczekiwano both, none, ab albo ba dla pasów ruchu, a jest „{found}”"),
    // junctions
    ("there is no arm {number}", "nie ma wlotu {number}"),
    ("there are {arms} arms, expected 2 to 4", "liczba wlotów: {arms}, a ma być od 2 do 4"),
    (
        "expected none, main, yield or stop for the right of way, found \"{found}\"",
        "oczekiwano none, main, yield albo stop dla pierwszeństwa, a jest „{found}”",
    ),
    ("there is no lane {lane} leading in", "nie ma pasa wjazdowego {lane}"),
    // the points of the traffic
    ("expected a vehicle, found a node of the type \"{kind}\"", "oczekiwano pojazdu, a jest obiekt typu „{kind}”"),
    ("a vehicle isn't closed with \"enddynamic\"", "pojazd nie jest zamknięty słowem „enddynamic”"),
    ("it isn't on a lane of a road, there is nowhere to put its vehicles", "nie leży na pasie ruchu żadnej drogi, więc nie ma gdzie postawić pojazdów"),
    (
        "it lies on a piece of road which gains or loses lanes, the vehicles stop before that piece",
        "leży na odcinku drogi, na którym zmienia się liczba pasów ruchu; pojazdy zatrzymują się przed tym odcinkiem",
    ),
    // power lines
    ("point {count} isn't three numbers", "punkt {count} nie jest trzema liczbami"),
    ("the pole of point {count} is missing", "brakuje słupa punktu {count}"),
    ("colour isn't three numbers", "kolor nie jest trzema liczbami"),
    ("\"{word}\" isn't known", "nieznane słowo „{word}”"),
    ("the conductor is missing", "brakuje przewodu"),
    ("a line takes two points or more", "linia wymaga co najmniej dwóch punktów"),
    ("the code of the conductor is missing", "brakuje oznaczenia przewodu"),
    ("the value of \"{key}\" of conductor {code} isn't a number", "wartość „{key}” przewodu {code} nie jest liczbą"),
    (
        "conductor {code} is incomplete: diameter, mass, cores, section, modulus, expansion, stress and temperature, all above 0, the cores a whole number",
        "przewód {code} jest niepełny: wymaga diameter, mass, cores, section, modulus, expansion, stress i temperature, wszystkich większych od 0, a cores ma być liczbą całkowitą",
    ),
    (
        "it is drawn to pole \"{pole}\", {moved} m from the point written for it",
        "dociągnięto ją do słupa „{pole}”, {moved} m od podanego punktu",
    ),
    // poles and towers
    ("the place and the yaw aren't four numbers", "położenie i obrót nie są czterema liczbami"),
    ("{what} is missing", "brakuje: <what>"),
    ("{what} isn't a number", "to nie jest liczba: <what>"),
    ("the family is spun, zn, lighting, steel or lattice, not \"{name}\"", "rodzina słupa to spun, zn, lighting, steel albo lattice, a nie „{name}”"),
    ("the fitting is clamp or crossarm, not \"{kind}\"", "osprzęt to clamp albo crossarm, a nie „{kind}”"),
    ("the {key} of the lamp {code} isn't a number", "wartość „{key}” lampy {code} nie jest liczbą"),
    ("the pole {code} isn't in the catalogue", "słupa {code} nie ma w katalogu"),
    ("the pole {code} stands on a flange: it isn't set in the ground", "słup {code} stoi na kołnierzu, więc nie wkopuje się go w ziemię"),
    ("how deep the pole {code} is set isn't known", "nie wiadomo, jak głęboko wkopany jest słup {code}"),
    (
        "the lattice tower {code} takes no fitting, no lamp and no depth: it has its own arms and foundations",
        "słup kratowy {code} nie przyjmuje osprzętu, lampy ani głębokości: ma własne poprzeczniki i fundamenty",
    ),
    ("the clamp {code} isn't in the catalogue", "uchwytu {code} nie ma w katalogu"),
    ("the crossarm {code} isn't in the catalogue", "poprzecznika {code} nie ma w katalogu"),
    ("the photometry isn't in the catalogue", "w katalogu nie ma danych fotometrycznych"),
    ("the arm {arm} or the luminaire {code} isn't in the catalogue", "w katalogu nie ma wysięgnika {arm} albo oprawy {code}"),
    (
        "the pole {code} set {depth} m deep has its fittings lower than {least} m over the ground",
        "osprzęt słupa {code} wkopanego na {depth} m jest niżej niż {least} m nad ziemią",
    ),
    ("the clearance {over} isn't in the catalogue", "w katalogu nie ma odstępu {over}"),
    (
        "the luminaire {code} is set at {low} to {high} degrees on its arm, not {tilt}",
        "oprawę {code} ustawia się na wysięgniku pod kątem od {low} do {high} stopni, a nie {tilt}",
    ),
    (
        "the luminaire {code} on the arm {arm} is tilted {sum} degrees, more than {most}",
        "oprawa {code} na wysięgniku {arm} jest pochylona o {sum} stopni, więcej niż {most}",
    ),
    (
        "the luminaire {code} is rolled {roll} and turned {turn} degrees, more than the {most} of its mounting",
        "oprawa {code} jest przechylona o {roll} i obrócona o {turn} stopni, więcej niż {most} dopuszczalne przy jej mocowaniu",
    ),
];
