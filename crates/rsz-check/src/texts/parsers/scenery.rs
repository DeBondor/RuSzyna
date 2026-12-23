// SPDX-License-Identifier: MPL-2.0
//! The messages about sceneries, tracks and textures. See [`super`].

use super::{Said, said};

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    // rsz-scenery
    said(
        "scenery.flat-triangles",
        "{flat} triangles of the node have no area, they are left out",
        "{flat|trójkąt obiektu nie ma pola i został pominięty|trójkąty obiektu nie mają pola i zostały pominięte|trójkątów obiektu nie ma pola i zostało pominiętych}",
    ),
    said(
        "scenery.far-triangles",
        "{far} triangles are farther than {most} m, they are left out",
        "{far|trójkąt leży|trójkąty leżą|trójkątów leży} dalej niż {most} m; pominięto",
    ),
    said(
        "scenery.no-vehicles",
        "a trainset without vehicles",
        "skład bez pojazdów",
    ),
    said(
        "scenery.trainset-open",
        "a trainset without \"endtrainset\"",
        "skład bez „endtrainset”",
    ),
    said(
        "scenery.trainset-inside",
        "a trainset begins before the previous one ends",
        "skład zaczyna się, zanim skończył się poprzedni",
    ),
    said(
        "scenery.event-type",
        "unknown type \"{kind}\" of the event \"{name}\"",
        "nieznany typ „{kind}” zdarzenia „{name}”",
    ),
    said(
        "scenery.event-word",
        "unknown word \"{word}\" in an event",
        "nieznane słowo „{word}” w zdarzeniu",
    ),
    said(
        "scenery.condition-word",
        "unknown word \"{word}\" in the condition of an event",
        "nieznane słowo „{word}” w warunku zdarzenia",
    ),
    said(
        "scenery.event-rest",
        "\"{word}\" at the end of the event \"{name}\" has no meaning",
        "„{word}” na końcu zdarzenia „{name}” nic nie znaczy",
    ),
    said(
        "scenery.no-statement",
        "unexpected \"{word}\" where a statement should begin",
        "niespodziewane „{word}” w miejscu, gdzie powinna zacząć się dyrektywa",
    ),
    said(
        "scenery.track-property",
        "unknown property of a track \"{word}\"",
        "nieznana właściwość toru „{word}”",
    ),
    said(
        "scenery.track-kind",
        "unknown kind of a track \"{word}\", the track is left out",
        "nieznany rodzaj toru „{word}”, tor pominięto",
    ),
    said(
        "scenery.track-surroundings",
        "unknown surroundings of a track \"{word}\"",
        "nieznane otoczenie toru „{word}”",
    ),
    said(
        "scenery.launcher-key",
        "unknown key \"{word}\" of an event launcher",
        "nieznany klucz „{word}” wyzwalacza zdarzeń",
    ),
    said(
        "scenery.launcher-end",
        "expected \"end\" of an event launcher, found \"{word}\"",
        "oczekiwano „end” wyzwalacza zdarzeń, a jest „{word}”",
    ),
    said(
        "scenery.animation-kind",
        "unknown kind \"{word}\" of an animation",
        "nieznany rodzaj animacji „{word}”",
    ),
    said(
        "scenery.terrain-kind",
        "unknown kind of a terrain file: {file}",
        "nieznany rodzaj pliku terenu: {file}",
    ),
    said(
        "scenery.last-vertices",
        "the last {count} vertices of the node don't make a triangle",
        "ostatnie wierzchołki obiektu ({count}) nie tworzą trójkąta",
    ),
    said(
        "scenery.odd-lines",
        "the lines have an odd number of points, the last one is left out",
        "linie mają nieparzystą liczbę punktów, ostatni pominięto",
    ),
    said(
        "scenery.vehicle-rest",
        "a word too many at the end of a vehicle",
        "zbędne słowo na końcu opisu pojazdu",
    ),
    said(
        "scenery.star",
        "\"*\" stands for 0 as {what}",
        "„*” oznacza tu 0[[ (<what>)]]",
    ),
    said(
        "scenery.scale",
        "a scale has to be above 0, {factor} is taken for 1",
        "skala musi być większa od 0; zamiast {factor} przyjęto 1",
    ),
    said(
        "scenery.setting-refused",
        "a scenery may not set \"{key}\", it is left out",
        "sceneria nie może zmieniać ustawienia „{key}”, wpis pominięto",
    ),
    said(
        "scenery.setting-unknown",
        "\"{key}\" isn't a setting of a scenery, it is left out",
        "„{key}” nie jest ustawieniem scenerii, wpis pominięto",
    ),
    said(
        "scenery.setting-value",
        "\"{value}\" isn't a value of \"{key}\", it is left out",
        "„{value}” nie jest wartością ustawienia „{key}”, wpis pominięto",
    ),
    said(
        "scenery.disconnector",
        "expected the state of a disconnector, closed, open or earthed, found \"{found}\"",
        "oczekiwano stanu odłącznika (closed, open albo earthed), a jest „{found}”",
    ),
    said(
        "scenery.lights",
        "an event sets 8 lights at most, the others are left out",
        "zdarzenie ustawia najwyżej 8 świateł, resztę pominięto",
    ),
    said(
        "scenery.flat-triangle",
        "1 triangle of the node has no area, it is left out",
        "trójkąt obiektu nie ma pola i został pominięty",
    ),
    said(
        "scenery.far-triangle",
        "1 triangle is farther than {most} m, it is left out",
        "trójkąt leży dalej niż {most} m; pominięto",
    ),
    said(
        "scenery.far-line",
        "a line is farther than {most} m, it is left out",
        "linia leży dalej niż {most} m; pominięto",
    ),
    said(
        "scenery.last-trainset-open",
        "the last trainset has no \"endtrainset\"",
        "ostatni skład nie ma „endtrainset”",
    ),
    said(
        "scenery.blocks-open",
        "at the end of the scenery {origins} \"origin\" and {scales} \"scale\" blocks are still open",
        "na końcu scenerii pozostały otwarte bloki: origin {origins}, scale {scales}",
    ),
    said(
        "scenery.origins-deep",
        "too many \"origin\" blocks inside of each other",
        "za dużo bloków „origin” zagnieżdżonych w sobie",
    ),
    said(
        "scenery.scales-deep",
        "too many \"scale\" blocks inside of each other",
        "za dużo bloków „scale” zagnieżdżonych w sobie",
    ),
    said(
        "scenery.origin-end",
        "\"endorigin\" without an \"origin\"",
        "„endorigin” bez „origin”",
    ),
    said(
        "scenery.scale-end",
        "\"endscale\" without a \"scale\"",
        "„endscale” bez „scale”",
    ),
    said(
        "scenery.assignment-alone",
        "\"assignment\" outside of a trainset",
        "„assignment” poza składem",
    ),
    said(
        "scenery.reversed-place",
        "\"reversed\" belongs after the head of a trainset, before its vehicles",
        "„reversed” ma stać za nagłówkiem składu, przed jego pojazdami",
    ),
    said(
        "scenery.trainset-end",
        "\"endtrainset\" without a \"trainset\"",
        "„endtrainset” bez „trainset”",
    ),
    said(
        "scenery.catenary-nameless",
        "\"catenary\" without a file",
        "„catenary” bez nazwy pliku",
    ),
    said(
        "scenery.model-scale",
        "a model can't be scaled by {factor}, its scale stays",
        "nie można przeskalować modelu przez {factor}, jego skala pozostaje",
    ),
    said(
        "scenery.light-colour",
        "expected the colour of a light as RRGGBB, found \"{found}\"",
        "oczekiwano koloru światła w postaci RRGGBB, a jest „{found}”",
    ),
    said(
        "scenery.cell-end",
        "expected \"endmemcell\", found \"{found}\"",
        "oczekiwano „endmemcell”, a jest „{found}”",
    ),
    said(
        "scenery.atmo",
        "expected a number in \"atmo\", found \"{found}\"",
        "oczekiwano liczby w „atmo”, a jest „{found}”",
    ),
    said(
        "scenery.time",
        "expected the time as hour:minute, found \"{found}\"",
        "oczekiwano czasu w postaci godzina:minuta, a jest „{found}”",
    ),
    said(
        "scenery.cameras",
        "a scenery can set {most} cameras, this one is left out",
        "sceneria może ustawić {most|kamerę|kamery|kamer}; tę pominięto",
    ),
    said(
        "scenery.terrain-node",
        "expected \"node\", found \"{found}\"",
        "oczekiwano „node”, a jest „{found}”",
    ),
    said(
        "scenery.terrain-other",
        "a node of another kind in a file of shapes",
        "obiekt innego rodzaju w pliku kształtów",
    ),
    said(
        "scenery.tributary",
        "a tributary is taken for a river along its first path",
        "dopływ potraktowano jak rzekę wzdłuż pierwszej drogi",
    ),
    said(
        "scenery.velocity-straight",
        "\"velocitystraight\" is only for a switch",
        "„velocitystraight” dotyczy tylko zwrotnic",
    ),
    said(
        "scenery.blend-end",
        "a track has no end {end} to blend, they are 1, 2 and 3",
        "tor nie ma końca {end} do przejścia; są końce 1, 2 i 3",
    ),
    said(
        "scenery.sleepers",
        "sleepers can't be {spacing} m apart, they are left out",
        "odstęp podkładów nie może wynosić {spacing} m; podkłady pominięto",
    ),
    said(
        "scenery.path-parts",
        "a path can't have {count} parts",
        "droga nie może mieć tylu części: {count}",
    ),
    said(
        "scenery.path-none",
        "the track has no path {path} to give parts of",
        "tor nie ma drogi {path}, której części podano",
    ),
    said(
        "scenery.line-word",
        "\"{word}\" isn't known in a power line",
        "„{word}”: nieznane słowo w opisie linii energetycznej",
    ),
    said(
        "scenery.line-conductor",
        "the conductor of the power line is missing",
        "brakuje przewodu linii energetycznej",
    ),
    said(
        "scenery.line-short",
        "a power line takes two points or more",
        "linia energetyczna wymaga co najmniej dwóch punktów",
    ),
    said(
        "scenery.pole-word",
        "\"{word}\" isn't known in a pole",
        "„{word}”: nieznane słowo w opisie słupa",
    ),
    said(
        "scenery.pole-code",
        "the code of the pole is missing",
        "brakuje oznaczenia słupa",
    ),
    said(
        "scenery.flag-value",
        "unknown value of {key} in \"{entry}\", expected tak or nie",
        "nieznana wartość {key} w „{entry}”, oczekiwano tak albo nie",
    ),
    said(
        "scenery.flag-station",
        "unknown flag \"{entry}\" in station ware \"{ware}\"",
        "nieznany znacznik „{entry}” w wyposażeniu stacji „{ware}”",
    ),
    said(
        "scenery.flags-open",
        "row \"Flagi\" of {train} without the closing bracket",
        "wiersz „Flagi” pociągu {train} bez nawiasu zamykającego",
    ),
    said(
        "scenery.flag-train",
        "unknown flag \"{entry}\" in row \"Flagi\" of {train}",
        "nieznany znacznik „{entry}” w wierszu „Flagi” pociągu {train}",
    ),
    said(
        "scenery.terrain-twice",
        "the terrain {file} is there already",
        "teren {file} już jest",
    ),
    said(
        "scenery.terrain-second",
        "the terrain {file} is left out, the ground comes from an .sbt file already",
        "teren {file} pominięto, bo grunt pochodzi już z pliku .sbt",
    ),
    said(
        "scenery.terrain-text",
        "{file} can't be used, so the ground is read from the text: {reason}",
        "nie można użyć {file}, więc grunt odczytano z tekstu (powód: {reason})",
    ),
    said(
        "scenery.terrain-lost",
        "{file} can't be used, its ground will be missing: {reason}",
        "nie można użyć {file}, więc zabraknie jego gruntu (powód: {reason})",
    ),
    // rsz-track
    said(
        "track.not-numbers",
        "track \"{name}\": its points aren't numbers; expected x, y and z in metres",
        "tor „{name}”: jego punkty nie są liczbami; oczekiwano x, y i z w metrach",
    ),
    said(
        "track.no-length",
        "track \"{name}\": it has no length; expected two different ends",
        "tor „{name}”: ma długość 0; oczekiwano dwóch różnych końców",
    ),
    said(
        "track.no-shape",
        "track \"{name}\": its shape can't be measured; expected control points along the track",
        "tor „{name}”: nie da się zmierzyć jego kształtu; oczekiwano punktów kontrolnych wzdłuż toru",
    ),
    said(
        "track.loose-pieces",
        "track \"{name}\": the pieces of path {path} don't join its ends and one another; the path itself is used",
        "tor „{name}”: odcinki drogi {path} nie łączą się z jej końcami i ze sobą; użyto samej drogi",
    ),
    said(
        "track.no-buckle",
        "buckle: the track is too short for it, or isn't a plain rail one",
        "buckle: tor jest na to za krótki albo nie jest zwykłym torem kolejowym",
    ),
    // rsz-texture
    said(
        "texture.unknown",
        "not a texture this program reads (dds, ktx2, ktx, tga, png, jpg, bmp or tex): it begins with {bytes}",
        "to nie jest tekstura żadnego z czytanych rodzajów (dds, ktx2, ktx, tga, png, jpg, bmp, tex); zaczyna się od {bytes}",
    ),
    said(
        "texture.header-short",
        "the {kind} file ends within its header",
        "plik {kind} kończy się w środku nagłówka",
    ),
    said(
        "texture.bad-header",
        "the header of the {kind} file is broken: {what}",
        "nagłówek pliku {kind} jest uszkodzony ({what})",
    ),
    said(
        "texture.unsupported",
        "{kind}: {what} isn't supported",
        "{kind}: nieobsługiwany rodzaj ({what})",
    ),
    said(
        "texture.empty",
        "the image is {width}x{height}",
        "obraz ma wymiary {width}x{height}",
    ),
    said(
        "texture.too-large",
        "the image is {size}, more than the {limit} texels allowed",
        "obraz ma wymiary {size}, więcej niż dozwolone {limit|teksel|teksele|tekseli}",
    ),
    said(
        "texture.data-short",
        "{size} texels need {needed} bytes, the file has {found}",
        "na {size} tekseli potrzeba {needed|bajtu|bajtów|bajtów}, a plik ma {found}",
    ),
    said(
        "texture.coded",
        "the {kind} data is broken: {what}",
        "dane pliku {kind} są uszkodzone ({what})",
    ),
    said(
        "texture.levels-missing",
        "the header promises {declared} mip levels, the file holds {held}",
        "nagłówek zapowiada {declared|mipmapę|mipmapy|mipmap}, a w pliku jest {held}",
    ),
    said(
        "texture.too-many-levels",
        "the header gives {declared} mip levels, an image of this size has {possible}",
        "nagłówek podaje {declared|mipmapę|mipmapy|mipmap}, a obraz tej wielkości może mieć {possible}",
    ),
    said(
        "texture.texels-missing",
        "the texels need {needed} bytes, the file has {found}",
        "teksele zajmują {needed|bajt|bajty|bajtów}, a plik ma {found}",
    ),
    said(
        "texture.cannot-flip",
        "{format} can't be turned over, it is taken as stored",
        "tekstury {format} nie da się odwrócić, zostaje tak, jak jest zapisana",
    ),
];
