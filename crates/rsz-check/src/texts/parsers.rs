// SPDX-License-Identifier: MPL-2.0
//! The messages of the parsers in Polish. Add yours here: its key, its English text as it is in the parser, and the Polish
//! one. README.md tells what may be in it.

pub(super) struct Said {
    /// The key of the message, or, for one which has none in its parser yet, the one it should get there.
    pub key: &'static str,
    /// The English text, by which a message without a key is recognised.
    pub english: &'static str,
    pub polish: &'static str,
}

const fn said(key: &'static str, english: &'static str, polish: &'static str) -> Said {
    Said { key, english, polish }
}

#[rustfmt::skip]
pub(super) const MESSAGES: &[Said] = &[
    // rsz-text
    said(
        "text.not-a-value",
        "expected {expected} for {what}, found \"{found}\"",
        "oczekiwano <expected>[[ (<what>)]], a jest „{found}”",
    ),
    said(
        "text.partly",
        "expected {expected} for {what}, only a part of \"{found}\" is one",
        "oczekiwano <expected>[[ (<what>)]], a pasuje tylko początek „{found}”",
    ),
    said(
        "text.other-word",
        "expected \"{expected}\", found \"{found}\"",
        "oczekiwano „{expected}”, a jest „{found}”",
    ),
    said(
        "text.ends-for-word",
        "expected \"{expected}\", but the text ends here",
        "oczekiwano „{expected}”, a tekst się tu kończy",
    ),
    said(
        "text.ends-for-value",
        "expected {expected} for {what}, but the text ends here",
        "oczekiwano <expected>[[ (<what>)]], a tekst się tu kończy",
    ),
    said(
        "text.ends-before",
        "the text ends before the \"{mark}\" which belongs here",
        "tekst kończy się przed „{mark}”, które powinno tu być",
    ),
    said(
        "text.quotes-open",
        "the quotes opened here are not closed",
        "otwarty tu cudzysłów nie jest zamknięty",
    ),
    said(
        "text.comment-open",
        "the comment opened here is not closed",
        "otwarty tu komentarz nie jest zamknięty",
    ),
    said(
        "text.set-open",
        "the set has no closing \"]\"",
        "zbiór nie ma zamykającego „]”",
    ),
    said(
        "text.set-too-long",
        "the set has more than {most} names",
        "zbiór ma więcej niż {most|nazwę|nazwy|nazw}",
    ),
    said(
        "text.include-open",
        "the include has no \"end\"",
        "include nie ma „end”",
    ),
    said(
        "text.include-too-long",
        "the include has too many parameters, probably it lacks its \"end\"",
        "include ma za dużo parametrów, pewnie brakuje mu „end”",
    ),
    said(
        "text.include-nameless",
        "the include names no file",
        "include nie podaje nazwy pliku",
    ),
    said(
        "text.include-failed",
        "cannot include \"{name}\": {reason}",
        "nie można dołączyć „{name}”[[: <reason>]]",
    ),
    said(
        "text.include-nested",
        "too many include directives inside of each other",
        "za dużo dyrektyw include zagnieżdżonych w sobie",
    ),
    // rsz-vehicle-def
    said(
        "vehicle.bad-value",
        "{section} {key}={text}: expected {expected}",
        "{section} {key}={text}: oczekiwano <expected>",
    ),
    said(
        "vehicle.bad-word",
        "{section} {key}={text}: expected one of {words}; taken as if it wasn't given",
        "{section} {key}={text}: oczekiwano jednego z: {words}; przyjęto, jakby tego nie podano",
    ),
    said(
        "vehicle.out-of-range",
        "{section} {key}={text} ignored: it has to be {expected}, {kept} kept",
        "{section} {key}={text} pominięto: wartość spoza zakresu, zostaje {kept}",
    ),
    said(
        "vehicle.unused",
        "{section} {key} isn't used: {because}",
        "{section} {key} jest bez znaczenia[[: <because>]]",
    ),
    said(
        "vehicle.given-twice",
        "{section} {key} is given twice; the first one counts",
        "{section} {key} podano dwa razy; liczy się pierwsza wartość",
    ),
    said(
        "vehicle.unknown-key",
        "{section} {key} is unknown here",
        "{section} {key}: nieznany klucz",
    ),
    said(
        "vehicle.unknown-key-similar",
        "{section} {key} is unknown here; is it {known}?",
        "{section} {key}: nieznany klucz; może chodzi o {known}?",
    ),
    said(
        "vehicle.no-pair",
        "{section} `{word}` is no Key=value",
        "{section} `{word}` nie ma postaci Klucz=wartość",
    ),
    said(
        "vehicle.no-sections",
        "the file describes no vehicle, for it has no {sections}",
        "plik nie opisuje pojazdu, bo nie ma w nim {sections}",
    ),
    said(
        "vehicle.section-again",
        "{section} is given again; what it says goes over what was said before",
        "{section} występuje ponownie; nowe wartości zastępują poprzednie",
    ),
    said(
        "vehicle.no-table",
        "`{word}` is no section, and no table is open; the line is left out",
        "`{word}` nie jest sekcją, a żadna tabela nie jest otwarta; wiersz pominięto",
    ),
    said(
        "vehicle.type-untreated",
        "Param. Type={kind} has no special treatment",
        "Param. Type={kind}: ten typ nie ma osobnej obsługi",
    ),
    said(
        "vehicle.stray",
        "`{word}` means nothing in {place}; passed over",
        "`{word}` nic nie znaczy[[ w <place>]]; pominięto",
    ),
    said(
        "vehicle.ends-before",
        "expected `{mark}`, but the text ends here",
        "oczekiwano `{mark}`, a tekst się tu kończy",
    ),
    said(
        "vehicle.ends-for-value",
        "expected {what}, but the text ends here",
        "oczekiwano wartości[[ (<what>)]], a tekst się tu kończy",
    ),
    said(
        "vehicle.no-models",
        "the file has no `models:`",
        "w pliku nie ma `models:`",
    ),
    said(
        "vehicle.nothing-moves",
        "nothing moves, for `animations:` is missing or empty",
        "nic się nie rusza, bo brakuje `animations:` albo jest puste",
    ),
    said(
        "vehicle.no-power",
        "`{key}` is left out, for the vehicle has no power",
        "`{key}` pominięto, bo pojazd nie ma mocy",
    ),
    said(
        "vehicle.sound-nowhere",
        "`{key}` has no place to sound at, for there is no {missing} before it",
        "dźwięk `{key}` nie ma swojego miejsca[[, bo przed nim brakuje <missing>]]",
    ),
    said(
        "vehicle.given-again",
        "`{key}` is given more than once; the last one counts",
        "`{key}` podano więcej niż raz; liczy się ostatni wpis",
    ),
    said(
        "vehicle.sound-open",
        "the sound which begins here has no `}` after it, so it takes the rest of the text",
        "dźwięk, który się tu zaczyna, nie ma zamykającego `}`, więc pochłania resztę tekstu",
    ),
    said(
        "vehicle.sound-placement",
        "placement: {found}: expected internal, engine, external, custom or general",
        "placement: {found}: oczekiwano internal, engine, external, custom albo general",
    ),
    said(
        "vehicle.sound-unknown-key",
        "`{key}` is unknown in a sound",
        "`{key}`: nieznany klucz w opisie dźwięku",
    ),
    said(
        "vehicle.pitch-alone",
        "`{key}` has no `{sound}` before it; it is left out",
        "przed `{key}` nie ma `{sound}`; wpis pominięto",
    ),
    said(
        "vehicle.no-number",
        "expected {what}, found `{found}`; taken as 0",
        "oczekiwano liczby[[ (<what>)]], a jest `{found}`; przyjęto 0",
    ),
    said(
        "vehicle.control-unknown-key",
        "`{key}` is unknown in a control",
        "`{key}`: nieznany klucz w opisie elementu kabiny",
    ),
    said(
        "vehicle.no-kind",
        "`{letter}` is no kind of vehicles",
        "`{letter}` nie oznacza żadnego rodzaju pojazdów",
    ),
    said(
        "vehicle.row-word",
        "{table} `{word}`: expected {expected}",
        "{table} `{word}`: oczekiwano <expected>",
    ),
    said(
        "vehicle.lamp-unknown-key",
        "`{key}` is unknown in a lamp",
        "`{key}`: nieznany klucz w opisie lampki",
    ),
    said(
        "vehicle.screen-unknown-key",
        "`{key}` is unknown in a screen; left out with its value",
        "`{key}`: nieznany klucz w opisie ekranu; pominięto go razem z wartością",
    ),
    said(
        "vehicle.no-distributor",
        "Brake: BrakeValve={name} is no known distributor; the brake will not work",
        "Brake: BrakeValve={name}: nieznany zawór rozrządczy; hamulec nie będzie działać",
    ),
    said(
        "vehicle.skin-line",
        "expected `skin=vehicle,group,picture`, found `{content}`; passed over",
        "oczekiwano `malowanie=pojazd,grupa,miniatura`, a jest `{content}`; pominięto",
    ),
    said(
        "vehicle.skin-line-end",
        "a line end is missing after `{value}`",
        "po `{value}` brakuje końca wiersza",
    ),
    // rsz-model
    said(
        "model.odd",
        "submodel \"{name}\": {what}",
        "submodel „{name}”: <what>",
    ),
    said(
        "model.odd-many",
        "submodel \"{name}\" (and {others} more): {what}",
        "submodel „{name}” (i jeszcze {others}): <what>",
    ),
    said(
        "model.flat-triangles",
        "submodel \"{name}\": {flat} of {count} triangles have no area and are left out",
        "submodel „{name}”: {flat|trójkąt nie ma pola i został pominięty|trójkąty nie mają pola i zostały pominięte|trójkątów nie ma pola i zostało pominiętych} (z {count})",
    ),
    said(
        "model.large-triangles",
        "submodel \"{name}\": {large} of {count} triangles have a side above 1 km and are left out",
        "submodel „{name}”: {large|trójkąt ma bok dłuższy niż 1 km i został pominięty|trójkąty mają bok dłuższy niż 1 km i zostały pominięte|trójkątów ma bok dłuższy niż 1 km i zostało pominiętych} (z {count})",
    ),
    said(
        "model.no-submodels",
        "there are no submodels",
        "w modelu nie ma submodeli",
    ),
    said(
        "material.unknown-key",
        "\"{key}\" isn't known, left out with its value",
        "„{key}”: nieznany klucz, pominięto go razem z wartością",
    ),
    said(
        "material.unknown-block",
        "the block of \"{key}\", which isn't known, is left out",
        "pominięto nieznany blok „{key}”",
    ),
    said(
        "material.block-open",
        "the block of \"{key}\" has no closing \"}\"",
        "blok „{key}” nie ma zamykającego „}”",
    ),
    said(
        "material.no-texture",
        "no texture is given for \"{key}\"",
        "nie podano tekstury dla „{key}”",
    ),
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
    // what this crate adds to a fault
    said(
        "detail.track-overturns",
        "limit {limit} km/h, but {vehicle} overturns at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "ograniczenie {limit} km/h, a <vehicle> wywraca się przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.track-climbs",
        "limit {limit} km/h, but {vehicle} climbs the rail at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "ograniczenie {limit} km/h, a <vehicle> wjeżdża na szynę przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.curve-overturns",
        "{vehicle} overturns at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "<vehicle> wywraca się przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.curve-climbs",
        "{vehicle} climbs the rail at {speed} km/h; radius {radius} m, cant {first} / {last} mm",
        "<vehicle> wjeżdża na szynę przy {speed} km/h; promień {radius} m, przechyłka {first} / {last} mm",
    ),
    said(
        "detail.cant",
        "cant {first} / {last} mm at its ends",
        "przechyłka na końcach: {first} / {last} mm",
    ),
    said(
        "detail.cant-most",
        "cant {first} / {last} mm at its ends, {most} mm at most",
        "przechyłka na końcach: {first} / {last} mm, najwyżej {most} mm",
    ),
    said(
        "detail.tight",
        "radius {radius} m, limit {limit} km/h",
        "promień {radius} m, ograniczenie {limit} km/h",
    ),
    said(
        "detail.gap",
        "{gap} cm to the track \"{other}\", {height} cm of it in height; at {place}",
        "{gap} cm do toru „{other}”, w tym {height} cm w pionie; miejsce: {place}",
    ),
    said(
        "detail.no-file",
        "there is no such file",
        "nie ma takiego pliku",
    ),
    said(
        "detail.first",
        "{what}, first in {place}",
        "<what>, pierwszy raz w {place}",
    ),
    said(
        "detail.event",
        "the event \"{name}\"",
        "zdarzenie „{name}”",
    ),
    said(
        "detail.section",
        "the section \"{name}\"",
        "odcinek „{name}”",
    ),
    said(
        "detail.track",
        "the track \"{name}\"",
        "tor „{name}”",
    ),
    said(
        "detail.cell",
        "the memory cell \"{name}\"",
        "komórka pamięci „{name}”",
    ),
    said(
        "detail.launcher",
        "the event launcher \"{name}\"",
        "wyzwalacz zdarzeń „{name}”",
    ),
    said(
        "detail.trainset",
        "the trainset \"{name}\"",
        "skład „{name}”",
    ),
    said(
        "detail.vehicle",
        "the vehicle \"{name}\"",
        "pojazd „{name}”",
    ),
    said(
        "detail.nameless",
        "a {what} without a name",
        "<what> bez nazwy",
    ),
    said(
        "detail.event-model",
        "the event \"{name}\"; a model has this name",
        "zdarzenie „{name}”; taką nazwę ma model",
    ),
    said(
        "detail.no-track",
        "\"{name}\" isn't a track",
        "„{name}” nie jest torem",
    ),
];
