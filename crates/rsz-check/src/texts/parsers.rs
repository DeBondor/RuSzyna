// SPDX-License-Identifier: MPL-2.0
//! The messages of the parsers in Polish. Add yours here: its key, its English text as it is in the parser, and the Polish
//! one. README.md tells what may be in it.

mod catenary;
mod details;
mod roads;
mod scenery;
mod track;

/// All messages: those of `rsz-text`, `rsz-vehicle-def` and `rsz-model` are here, the others in the files of the folder.
pub(super) fn messages() -> impl Iterator<Item = &'static Said> {
    [
        MESSAGES,
        scenery::MESSAGES,
        track::MESSAGES,
        catenary::MESSAGES,
        roads::MESSAGES,
        details::MESSAGES,
    ]
    .into_iter()
    .flatten()
}

/// What is wrong with a thing, which stands in a message as `<fault>`: its English text and the Polish one.
pub(super) type Fault = (&'static str, &'static str);

/// All of these, of the overhead line and of what stands beside the line.
pub(super) fn faults() -> impl Iterator<Item = &'static Fault> {
    catenary::FAULTS.iter().chain(roads::FAULTS)
}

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
const MESSAGES: &[Said] = &[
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
    said(
        "vehicle.anti-slip",
        "Cntrl. ASB={value}: expected one of Manual, Automatic, Yes",
        "Cntrl. ASB={value}: oczekiwano Manual, Automatic albo Yes",
    ),
    said(
        "vehicle.table-end",
        "{word} without the table it ends",
        "{word} bez tabeli, którą kończy",
    ),
    said(
        "vehicle.row-left-out",
        "{table} row of {count} words left out: expected {expected}",
        "{table} pominięto wiersz, w którym liczba słów to {count}; oczekiwano: {expected}",
    ),
    said(
        "vehicle.control-kind",
        "expected how the control moves, rot, rotvar, mov, movvar, wip or dgt, found `{found}`; it stays still",
        "oczekiwano sposobu ruchu elementu (rot, rotvar, mov, movvar, wip albo dgt), a jest `{found}`; element się nie rusza",
    ),
    said(
        "vehicle.unknown-in",
        "`{key}` is unknown in `{place}`",
        "`{key}`: nieznany klucz w `{place}`",
    ),
    said(
        "vehicle.coupling-rule",
        "expected a coupling and a vehicle, found `{value}`; the rule is left out",
        "oczekiwano sprzęgu i pojazdu, a jest `{value}`; regułę pominięto",
    ),
    said(
        "vehicle.photo-rest",
        "there is more after the author of the photos; it is lost",
        "po autorze zdjęć jest coś jeszcze; ta część przepada",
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
    said(
        "material.numbers",
        "expected up to four numbers for \"{key}\", found \"{rest}\"",
        "oczekiwano najwyżej czterech liczb dla „{key}”, a jest „{rest}”",
    ),
    said(
        "material.number",
        "expected a number for \"{key}\", left out",
        "oczekiwano liczby dla „{key}”; wpis pominięto",
    ),
    said(
        "model.numverts",
        "expected \"numverts:\", found \"{key}\"",
        "oczekiwano „numverts:”, a jest „{key}”",
    ),
    said(
        "model.taken-word",
        "expected \"{expected}\", found \"{word}\", taken for it",
        "oczekiwano „{expected}”, a jest „{word}”; tak je potraktowano",
    ),
    said(
        "model.no-beginning",
        "expected \"{expected}\", found \"{word}\"; all up to the next submodel is left out",
        "oczekiwano „{expected}”, a jest „{word}”; pominięto wszystko do następnego submodelu",
    ),
    said(
        "model.too-many",
        "too many submodels, the rest is left out",
        "za dużo submodeli, resztę pominięto",
    ),
    said(
        "model.refused",
        "\"{key}\" can't be {value}, left out",
        "„{key}” nie może mieć wartości {value}; wpis pominięto",
    ),
];
