// SPDX-License-Identifier: MPL-2.0
//! The texts for players and authors, in Polish and English. `{target}` stands for what isn't there or isn't right.

use rsz_addon::Language;
use rsz_text::Severity;

use crate::fault::{Fault, Hint, Kind};

/// A text of a key: `check.<kind>.title`, `check.<kind>.repair`, `check.advice.<n>` or one of the words of the reports.
pub fn text(key: &str, language: Language) -> Option<&'static str> {
    let inner = key.strip_prefix("check.")?;
    let pick = |(english, polish): (&'static str, &'static str)| match language {
        Language::English => english,
        Language::Polish => polish,
    };
    if let Some((_, texts)) = WORDS.iter().find(|(known, _)| *known == inner) {
        return Some(pick(*texts));
    }
    let (name, part) = inner.rsplit_once('.')?;
    if name == "advice" {
        let (_, texts) = ADVICE.get(part.parse::<usize>().ok()?)?;
        return Some(pick(*texts));
    }
    let (_, title, repair) = KINDS.iter().find(|(kind, _, _)| kind.key() == name)?;
    match part {
        "title" => Some(pick(*title)),
        "repair" => Some(pick(*repair)),
        _ => None,
    }
}

/// Every key of this crate, to check other translations against.
pub fn keys() -> impl Iterator<Item = String> {
    let kinds = KINDS
        .iter()
        .flat_map(|(kind, _, _)| ["title", "repair"].map(|part| format!("check.{}.{part}", kind.key())));
    let advice = (0..ADVICE.len()).map(|number| format!("check.advice.{number}"));
    let words = WORDS.iter().map(|(key, _)| format!("check.{key}"));
    kinds.chain(advice).chain(words)
}

/// A text which is known to exist; an unknown key is shown as it is.
pub(crate) fn word(key: &'static str, language: Language) -> &'static str {
    let found = WORDS.iter().find(|(known, _)| *known == key);
    found.map_or(key, |(_, (english, polish))| match language {
        Language::English => english,
        Language::Polish => polish,
    })
}

pub(crate) fn severity(severity: Severity, language: Language) -> &'static str {
    word(
        match severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
            Severity::Info => "info",
        },
        language,
    )
}

/// What is wrong, in one sentence.
pub fn title(kind: Kind, target: &str, language: Language) -> String {
    let template = text(&format!("check.{}.title", kind.key()), language).unwrap_or("{target}");
    template.replace("{target}", target)
}

/// How to repair it.
pub fn repair(fault: &Fault, language: Language) -> String {
    let english = language == Language::English;
    let mut advice = match &fault.hint {
        Some(Hint::Similar(name)) if english => format!("Perhaps \"{name}\" was meant. "),
        Some(Hint::Similar(name)) => format!("Może chodziło o „{name}”. "),
        Some(Hint::Elsewhere(path)) if english => {
            format!("There is a file of this name elsewhere: {path}. ")
        }
        Some(Hint::Elsewhere(path)) => format!("Plik o tej nazwie jest gdzie indziej: {path}. "),
        None => String::new(),
    };
    let number = matches!(fault.kind, Kind::Text)
        .then(|| ADVICE.iter().position(|(sign, _)| fault.target.contains(sign)));
    let key = match number.flatten() {
        Some(number) => format!("check.advice.{number}"),
        None => format!("check.{}.repair", fault.kind.key()),
    };
    advice.push_str(
        &text(&key, language)
            .unwrap_or_default()
            .replace("{target}", &fault.target),
    );
    advice
}

type Pair = (&'static str, &'static str);

/// The words of the reports.
const WORDS: &[(&str, Pair)] = &[
    ("error", ("error", "błąd")),
    ("warning", ("warning", "ostrzeżenie")),
    ("info", ("note", "uwaga")),
    ("files", ("files", "pliki")),
    ("places", ("places", "miejsca")),
    ("used_by", ("needed by", "potrzebne dla")),
    ("repair", ("What to do", "Co zrobić")),
    ("found_in", ("The parser says", "Komunikat czytnika")),
    ("more", ("and more", "i więcej")),
    (
        "clean",
        ("Nothing wrong was found.", "Nie znaleziono żadnych błędów."),
    ),
    (
        "stopped",
        (
            "The check was stopped, this isn't everything.",
            "Sprawdzanie przerwano, to nie wszystko.",
        ),
    ),
    (
        "left_out",
        (
            "There were too many faults, some are left out:",
            "Błędów było za dużo, część pominięto:",
        ),
    ),
    ("checked", ("Checked", "Sprawdzono")),
    ("vehicles", ("vehicles", "pojazdy")),
    ("models", ("models", "modele")),
    ("materials", ("materials", "materiały")),
    ("textures", ("textures", "tekstury")),
    ("sceneries", ("sceneries", "scenerie")),
    ("installation", ("The MaSzyna installation", "Instalacja MaSzyny")),
    ("addon", ("The add-on", "Dodatek")),
    ("total", ("In all", "Razem")),
    ("hidden", ("groups not shown", "grup nie pokazano")),
];

/// Advice for what the parsers say, by a part of the message; the first which fits counts.
const ADVICE: &[(&str, Pair)] = &[
    (
        "inside of itself",
        (
            "The file includes itself, directly or through another one. Take one of the includes out.",
            "Plik dołącza sam siebie, wprost lub przez inny plik. Usuń jedno z dołączeń.",
        ),
    ),
    (
        "the include",
        (
            "Look for the \"end\" of the include directive: its form is include file parameters end.",
            "Sprawdź „end” dyrektywy include: jej postać to include plik parametry end.",
        ),
    ),
    (
        "ends",
        (
            "The closing word is missing, or a word before it swallowed it. Compare the end of the file with a similar one.",
            "Brakuje słowa zamykającego albo pochłonęło je coś przed nim. Porównaj koniec pliku z podobnym plikiem.",
        ),
    ),
    ("no closing", ("Close the bracket.", "Zamknij nawias.")),
    (
        "number",
        (
            "Write a number here. The decimal separator is a dot. If the number is there, count the words before it: one is missing or there is one too many.",
            "Wpisz tu liczbę. Część dziesiętną oddziela kropka. Jeśli liczba jest, policz słowa przed nią: któregoś brakuje lub jest za dużo.",
        ),
    ),
    (
        "expected",
        (
            "Something else was expected here. Check the spelling and the order of the words in this line and just before it.",
            "Oczekiwano tu czegoś innego. Sprawdź pisownię i kolejność słów w tym wierszu i tuż przed nim.",
        ),
    ),
    (
        "unknown",
        (
            "The word isn't known and is passed over. Check its spelling; a comment needs // before it.",
            "Nieznane słowo jest pomijane. Sprawdź jego pisownię; komentarz musi zaczynać się od //.",
        ),
    ),
    (
        "isn't used",
        (
            "The value has no effect. It can be left out.",
            "Ta wartość nic nie zmienia. Można ją usunąć.",
        ),
    ),
];

/// Of each kind the title and the advice.
const KINDS: &[(Kind, Pair, Pair)] = &[
    (
        Kind::MissingModel,
        ("The model \"{target}\" isn't there", "Brak modelu „{target}”"),
        (
            "Add the .e3d or .t3d file, or correct the name. Names of scenery models are looked for in models/, those of vehicles in the folder of the vehicle.",
            "Dodaj plik .e3d lub .t3d albo popraw nazwę. Modele scenerii są szukane w models/, a modele pojazdów w folderze pojazdu.",
        ),
    ),
    (
        Kind::MissingTexture,
        (
            "There is no texture or material \"{target}\"",
            "Brak tekstury lub materiału „{target}”",
        ),
        (
            "Add the texture or the .mat file, or correct the name. They are looked for in the folder of the vehicle, by the name alone and in textures/.",
            "Dodaj teksturę lub plik .mat albo popraw nazwę. Są szukane w folderze pojazdu, pod samą nazwą i w textures/.",
        ),
    ),
    (
        Kind::MissingSound,
        ("The sound \"{target}\" isn't there", "Brak dźwięku „{target}”"),
        (
            "Add the sound (.ogg, .flac, .wav, .opus or .mp3), or correct the name. It is looked for in the folder of the vehicle and in sounds/.",
            "Dodaj dźwięk (.ogg, .flac, .wav, .opus lub .mp3) albo popraw nazwę. Jest szukany w folderze pojazdu i w sounds/.",
        ),
    ),
    (
        Kind::MissingScript,
        ("The script \"{target}\" isn't there", "Brak skryptu „{target}”"),
        (
            "Add the script, or correct its name; the screen stays dark without it.",
            "Dodaj skrypt albo popraw jego nazwę; bez niego ekran pozostanie ciemny.",
        ),
    ),
    (
        Kind::MissingInclude,
        (
            "The included file \"{target}\" isn't there",
            "Brak dołączanego pliku „{target}”",
        ),
        (
            "Add the file, or correct its name. The name counts from the folder of the scenery or of the vehicle.",
            "Dodaj plik albo popraw jego nazwę. Nazwa jest liczona od folderu scenerii lub pojazdu.",
        ),
    ),
    (
        Kind::MissingVehicle,
        ("There is no vehicle \"{target}\"", "Brak pojazdu „{target}”"),
        (
            "Install the vehicle, or take another one: the scenery starts without it. The game looks for dynamic/{target}.fiz.",
            "Zainstaluj pojazd albo wybierz inny: sceneria uruchomi się bez niego. Gra szuka pliku dynamic/{target}.fiz.",
        ),
    ),
    (
        Kind::MissingAppearance,
        (
            "The vehicle \"{target}\" has no .mmd file",
            "Pojazd „{target}” nie ma pliku .mmd",
        ),
        (
            "Add the .mmd file of the same name; without it the vehicle can't be seen or heard.",
            "Dodaj plik .mmd o tej samej nazwie; bez niego pojazdu nie widać ani nie słychać.",
        ),
    ),
    (
        Kind::MissingSkin,
        ("There is no skin \"{target}\"", "Brak malowania „{target}”"),
        (
            "Add the texture or the .mat file in the folder of the vehicle, or correct the name.",
            "Dodaj teksturę lub plik .mat w folderze pojazdu albo popraw nazwę.",
        ),
    ),
    (
        Kind::MissingTimetable,
        (
            "The timetable \"{target}\" isn't there",
            "Brak rozkładu jazdy „{target}”",
        ),
        (
            "Add the .txt file in scenery/, or write none if the train has no timetable.",
            "Dodaj plik .txt w scenery/ albo wpisz none, jeśli pociąg nie ma rozkładu.",
        ),
    ),
    (
        Kind::MissingProfile,
        (
            "The profile of the rails \"{target}\" isn't there",
            "Brak profilu szyn „{target}”",
        ),
        (
            "Add models/tory/railprofile_{target}.txt, or correct the name; the usual profile takes its place.",
            "Dodaj models/tory/railprofile_{target}.txt albo popraw nazwę; zastępuje go zwykły profil.",
        ),
    ),
    (
        Kind::MissingTerrain,
        ("The terrain \"{target}\" isn't there", "Brak terenu „{target}”"),
        (
            "Add the file of the terrain, or take the directive out.",
            "Dodaj plik terenu albo usuń dyrektywę.",
        ),
    ),
    (
        Kind::MissingAnimation,
        (
            "The animation \"{target}\" isn't there",
            "Brak animacji „{target}”",
        ),
        (
            "Add the .vmd file in models/, or correct the name.",
            "Dodaj plik .vmd w models/ albo popraw nazwę.",
        ),
    ),
    (
        Kind::MissingPicture,
        (
            "The picture \"{target}\" isn't there",
            "Brak miniatury „{target}”",
        ),
        (
            "Only the launcher shows it. Add the picture, or take its name out.",
            "Pokazuje ją tylko program startowy. Dodaj obrazek albo usuń jego nazwę.",
        ),
    ),
    (
        Kind::MissingDocument,
        (
            "The document \"{target}\" isn't there",
            "Brak dokumentu „{target}”",
        ),
        (
            "Add the document, or take the line with //$f out.",
            "Dodaj dokument albo usuń wiersz z //$f.",
        ),
    ),
    (
        Kind::MissingShader,
        ("There is no shader \"{target}\"", "Brak shadera „{target}”"),
        (
            "Correct the name of the shader, or leave it out: the usual one is chosen by the textures.",
            "Popraw nazwę shadera albo ją usuń: zwykły zostanie dobrany do tekstur.",
        ),
    ),
    (
        Kind::MissingSubmodel,
        (
            "There is no submodel \"{target}\" in the model",
            "W modelu brak submodelu „{target}”",
        ),
        (
            "Correct the name, or take the entry out. The control or the lamp can't be seen in the cab.",
            "Popraw nazwę albo usuń wpis. Tego elementu lub lampki nie widać w kabinie.",
        ),
    ),
    (
        Kind::MissingTrack,
        ("There is no track \"{target}\"", "Brak toru „{target}”"),
        (
            "Correct the name of the track. A vehicle without its track is left out, an event without it is off.",
            "Popraw nazwę toru. Pojazd bez toru jest pomijany, a zdarzenie bez toru wyłączane.",
        ),
    ),
    (
        Kind::MissingEvent,
        ("There is no event \"{target}\"", "Brak zdarzenia „{target}”"),
        (
            "Correct the name, or add the event. Nothing happens in this place.",
            "Popraw nazwę albo dodaj zdarzenie. W tym miejscu nic się nie dzieje.",
        ),
    ),
    (
        Kind::MissingCell,
        (
            "There is no memory cell \"{target}\"",
            "Brak komórki pamięci „{target}”",
        ),
        (
            "Correct the name, or add the node of the memory cell. The event is off without it.",
            "Popraw nazwę albo dodaj komórkę pamięci. Bez niej zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingModelNode,
        (
            "There is no model named \"{target}\" in the scenery",
            "W scenerii brak modelu o nazwie „{target}”",
        ),
        (
            "Correct the name in the event, or name the model. The event is off without it.",
            "Popraw nazwę w zdarzeniu albo nazwij model. Bez niego zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingSoundNode,
        (
            "There is no sound named \"{target}\" in the scenery",
            "W scenerii brak dźwięku o nazwie „{target}”",
        ),
        (
            "Correct the name in the event, or add the sound. The event is off without it.",
            "Popraw nazwę w zdarzeniu albo dodaj dźwięk. Bez niego zdarzenie jest wyłączone.",
        ),
    ),
    (
        Kind::MissingPowerSource,
        (
            "There is no power source \"{target}\"",
            "Brak źródła zasilania „{target}”",
        ),
        (
            "Correct the name, or add the node tractionpowersource. The line may have no voltage.",
            "Popraw nazwę albo dodaj tractionpowersource. Sieć może nie mieć napięcia.",
        ),
    ),
    (
        Kind::MissingWire,
        (
            "There is no span of the overhead line \"{target}\"",
            "Brak przęsła sieci trakcyjnej „{target}”",
        ),
        (
            "Correct the name after \"parallel\", or take it out.",
            "Popraw nazwę po „parallel” albo ją usuń.",
        ),
    ),
    (
        Kind::MissingNode,
        (
            "There is nothing named \"{target}\"",
            "Nie ma niczego o nazwie „{target}”",
        ),
        (
            "Correct the name in the event: it is to be that of a model, a track or a span of the overhead line.",
            "Popraw nazwę w zdarzeniu: ma to być nazwa modelu, toru lub przęsła sieci.",
        ),
    ),
    (
        Kind::BrokenModel,
        (
            "The model can't be read: {target}",
            "Nie można odczytać modelu: {target}",
        ),
        (
            "The file is damaged or made by another program. Export it again, or put the original back.",
            "Plik jest uszkodzony lub pochodzi z innego programu. Wyeksportuj go ponownie albo przywróć oryginał.",
        ),
    ),
    (
        Kind::BrokenTexture,
        (
            "The texture can't be read: {target}",
            "Nie można odczytać tekstury: {target}",
        ),
        (
            "Open it in a graphics program and save it anew, best as .dds.",
            "Otwórz ją w programie graficznym i zapisz ponownie, najlepiej jako .dds.",
        ),
    ),
    (
        Kind::OddTexture,
        (
            "Something is odd about the texture: {target}",
            "Coś jest nie tak z teksturą: {target}",
        ),
        (
            "It works, but saving it anew with all its mip levels makes it right.",
            "Działa, ale ponowny zapis z kompletem mipmap to naprawi.",
        ),
    ),
    (
        Kind::UnsupportedTexture,
        (
            "RuSzyna doesn't read textures of this kind: {target}",
            "RuSzyna nie czyta tekstur tego rodzaju: {target}",
        ),
        ("Save the texture as .dds.", "Zapisz teksturę jako .dds."),
    ),
    (
        Kind::EmptyMaterial,
        ("The material is empty", "Materiał jest pusty"),
        (
            "Name a texture in it (texture_diffuse: name), or delete the file so that the texture of the same name is used.",
            "Podaj w nim teksturę (texture_diffuse: nazwa) albo usuń plik, żeby użyta była tekstura o tej samej nazwie.",
        ),
    ),
    (
        Kind::BrokenTimetable,
        (
            "The timetable can't be read to its end: {target}",
            "Nie można odczytać całego rozkładu: {target}",
        ),
        (
            "Compare the table with one which works: the frame, the rows of the stops and the bottom line have to be there.",
            "Porównaj tabelę z działającą: musi mieć ramkę, wiersze przystanków i dolną linię.",
        ),
    ),
    (
        Kind::Unreadable,
        (
            "The file can't be read: {target}",
            "Nie można odczytać pliku: {target}",
        ),
        (
            "Check whether another program holds the file and whether the disk is sound.",
            "Sprawdź, czy pliku nie blokuje inny program i czy dysk jest sprawny.",
        ),
    ),
    (
        Kind::HiddenFile,
        (
            "The game can't see the file: {target}",
            "Gra nie widzi pliku: {target}",
        ),
        ("Rename or remove the file.", "Zmień nazwę pliku albo go usuń."),
    ),
    (
        Kind::Text,
        ("{target}", "{target}"),
        (
            "Compare this line with that of a similar file which works.",
            "Porównaj ten wiersz z podobnym, działającym plikiem.",
        ),
    ),
    (
        Kind::RepeatedEvent,
        (
            "There is more than one event \"{target}\"",
            "Jest więcej niż jedno zdarzenie „{target}”",
        ),
        (
            "Rename one of them. Often the same file is included twice with the same name.",
            "Zmień nazwę jednego z nich. Często to ten sam plik dołączony dwa razy pod jedną nazwą.",
        ),
    ),
    (
        Kind::RepeatedName,
        (
            "The name \"{target}\" is used more than once",
            "Nazwa „{target}” jest użyta więcej niż raz",
        ),
        (
            "Rename one of them: events and other files find only the last. \
             Often the same file is included twice with the same name.",
            "Zmień jedną z nazw: zdarzenia i inne pliki znajdują tylko ostatni obiekt. \
             Często to ten sam plik dołączony dwa razy pod jedną nazwą.",
        ),
    ),
    (
        Kind::ComparisonOff,
        (
            "The event \"{target}\" compares a memory cell which isn't there",
            "Zdarzenie „{target}” porównuje komórkę pamięci, której nie ma",
        ),
        (
            "Correct the name of the memory cell, or add it.",
            "Popraw nazwę komórki pamięci albo ją dodaj.",
        ),
    ),
    (
        Kind::IdleTrackTest,
        (
            "The event \"{target}\" tests no track, so its test always passes",
            "Zdarzenie „{target}” nie sprawdza żadnego toru, więc warunek jest zawsze spełniony",
        ),
        (
            "Put the name of the track to test in the place of the target of the event.",
            "W miejscu celu zdarzenia wpisz nazwę sprawdzanego toru.",
        ),
    ),
    (
        Kind::SectionLoop,
        (
            "The section \"{target}\" would be inside of itself",
            "Odcinek „{target}” zawierałby sam siebie",
        ),
        (
            "Take it out of one of the areas.",
            "Usuń go z jednego z obszarów.",
        ),
    ),
    (
        Kind::OutsideWorld,
        ("{target} is outside of the world", "{target} jest poza światem"),
        (
            "Check its place and the origin around it.",
            "Sprawdź położenie i otaczające je origin.",
        ),
    ),
    (
        Kind::LoadNotTaken,
        (
            "The vehicle doesn't take the load \"{target}\"",
            "Pojazd nie przyjmuje ładunku „{target}”",
        ),
        (
            "Take one of the loads in LoadAccepted of its .fiz file, or leave the load out; the vehicle is empty now.",
            "Wybierz ładunek z LoadAccepted w pliku .fiz pojazdu albo go usuń; teraz pojazd jest pusty.",
        ),
    ),
    (
        Kind::HalfVehicle,
        (
            "Nothing uses the file: {target}",
            "Nic nie używa tego pliku: {target}",
        ),
        (
            "It is no vehicle without its pair, and no other file includes it. It may be left over.",
            "Bez pary nie jest pojazdem i żaden plik go nie dołącza. Może to być pozostałość.",
        ),
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_and_word_has_both_languages() {
        for kind in Kind::ALL {
            assert_eq!(
                KINDS.iter().filter(|(known, _, _)| known == kind).count(),
                1,
                "{kind:?}"
            );
        }
        for key in keys() {
            for language in [Language::English, Language::Polish] {
                assert!(!text(&key, language).unwrap().is_empty(), "{key}");
            }
        }
        assert_eq!(text("check.nothing.title", Language::Polish), None);
        assert_eq!(text("other", Language::Polish), None);
    }

    #[test]
    fn advice_follows_the_message_and_the_hint() {
        let at = rsz_text::Location::new("a.mmd", 3);
        let fault = Fault::new(Kind::Text, at.clone(), "expected a number for x, found \"a\"");
        assert!(repair(&fault, Language::English).starts_with("Write a number"));
        let mut fault = Fault::new(Kind::MissingTrack, at, "tor1");
        fault.hint = Some(Hint::Similar("tor_1".into()));
        assert!(repair(&fault, Language::Polish).starts_with("Może chodziło o „tor_1”."));
        assert_eq!(
            title(fault.kind, &fault.target, Language::Polish),
            "Brak toru „tor1”"
        );
    }
}
