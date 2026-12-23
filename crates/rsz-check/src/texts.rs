// SPDX-License-Identifier: MPL-2.0
//! The texts for players and authors, in Polish and English. `{target}` stands for what isn't there or isn't right.

use rsz_addon::Language;
use rsz_text::{Phrase, Severity};

use crate::fault::{Fault, Hint, Kind};

mod kinds;
mod parsers;
mod phrases;
mod terms;

use kinds::KINDS;
pub(crate) use phrases::counted;
pub use phrases::{message, message_keys};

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

/// A word of the reports with a number before it, in the form the number needs.
pub(crate) fn count(key: &'static str, number: usize, language: Language) -> String {
    counted(word(key, language), number as u64)
}

/// The target of a fault of this kind isn't a name but what a parser says.
fn has_message(kind: Kind) -> bool {
    matches!(
        kind,
        Kind::Text
            | Kind::Package
            | Kind::BrokenModel
            | Kind::BrokenTexture
            | Kind::OddTexture
            | Kind::UnsupportedTexture
            | Kind::BrokenTimetable
            | Kind::Unreadable
    )
}

/// What is wrong, in one sentence. What a parser says is put into the language as [`message`] does; [`title_of`] is surer.
pub fn title(kind: Kind, target: &str, language: Language) -> String {
    titled(kind, target, None, language)
}

/// What is wrong with it, in one sentence.
pub fn title_of(fault: &Fault, language: Language) -> String {
    titled(fault.kind, &fault.target, fault.phrase.as_ref(), language)
}

fn titled(kind: Kind, target: &str, phrase: Option<&Phrase>, language: Language) -> String {
    let template = text(&format!("check.{}.title", kind.key()), language).unwrap_or("{target}");
    template.replace("{target}", &target_in(kind, target, phrase, language))
}

fn target_in(kind: Kind, target: &str, phrase: Option<&Phrase>, language: Language) -> String {
    if has_message(kind) {
        message(target, phrase, language)
    } else {
        target.to_owned()
    }
}

/// The name which is missing or wrong, or what the parser says, in the language.
pub fn target_of(fault: &Fault, language: Language) -> String {
    target_in(fault.kind, &fault.target, fault.phrase.as_ref(), language)
}

/// More about the fault in the language, in half a sentence; empty when there is nothing more to say.
pub fn detail_of(fault: &Fault, language: Language) -> String {
    message(&fault.detail, None, language)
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
            .replace("{target}", &target_of(fault, language)),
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
    ("tracks", ("tracks", "tory")),
    // with the number before them
    ("count.places", ("{n|place|places}", "{n|miejsce|miejsca|miejsc}")),
    ("count.files", ("{n|file|files}", "{n|plik|pliki|plików}")),
    ("count.errors", ("{n|error|errors}", "{n|błąd|błędy|błędów}")),
    (
        "count.warnings",
        ("{n|warning|warnings}", "{n|ostrzeżenie|ostrzeżenia|ostrzeżeń}"),
    ),
    ("count.infos", ("{n|note|notes}", "{n|uwaga|uwagi|uwag}")),
    (
        "count.vehicles",
        ("{n|vehicle|vehicles}", "{n|pojazd|pojazdy|pojazdów}"),
    ),
    ("count.models", ("{n|model|models}", "{n|model|modele|modeli}")),
    (
        "count.materials",
        ("{n|material|materials}", "{n|materiał|materiały|materiałów}"),
    ),
    (
        "count.textures",
        ("{n|texture|textures}", "{n|tekstura|tekstury|tekstur}"),
    ),
    (
        "count.sceneries",
        ("{n|scenery|sceneries}", "{n|sceneria|scenerie|scenerii}"),
    ),
    ("count.tracks", ("{n|track|tracks}", "{n|tor|tory|torów}")),
    (
        "count.more_places",
        (
            "and {n|more place|more places}",
            "i jeszcze {n|miejsce|miejsca|miejsc}",
        ),
    ),
    (
        "count.more_groups",
        (
            "{n|more group isn't shown|more groups aren't shown}",
            "{n|grupy nie pokazano|grup nie pokazano|grup nie pokazano}",
        ),
    ),
    ("installation", ("The MaSzyna installation", "Instalacja MaSzyny")),
    ("addon", ("The add-on", "Dodatek")),
    ("total", ("In all", "Razem")),
    ("hidden", ("groups not shown", "grup nie pokazano")),
];

/// Advice for what the parsers say, by a part of the message; the first which fits counts.
const ADVICE: &[(&str, Pair)] = &[
    (
        "it has no length",
        (
            "Give both ends of the track their own coordinates, or take the track out.",
            "Podaj różne współrzędne obu końców toru albo usuń tor.",
        ),
    ),
    (
        "its points aren't numbers",
        (
            "Write the coordinates of the track as numbers; the decimal separator is a dot.",
            "Wpisz współrzędne toru jako liczby; część dziesiętną oddziela kropka.",
        ),
    ),
    (
        "includes itself",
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
        "takes the rest of the text",
        (
            "Write } after the last entry of the sound. It has to stand apart: in \"a.wav}\" it is a part of the name.",
            "Wpisz } po ostatnim wpisie dźwięku. Musi stać osobno: w „a.wav}” jest częścią nazwy pliku.",
        ),
    ),
    (
        "comment opened",
        (
            "Write */ where the comment ends; without it the rest of the file is a comment.",
            "Wpisz */ na końcu komentarza; bez tego komentarzem jest cała reszta pliku.",
        ),
    ),
    (
        "quotes opened",
        ("Write the closing quotation mark.", "Wpisz zamykający cudzysłów."),
    ),
    (
        "without vehicles",
        (
            "Put a vehicle between trainset and endtrainset, or take both out.",
            "Wstaw pojazd między trainset a endtrainset albo usuń oba słowa.",
        ),
    ),
    (
        "aren't numbers",
        (
            "The model works, but its lighting may be wrong. Exporting it again mostly repairs it.",
            "Model działa, ale może być źle oświetlony. Zwykle pomaga ponowny eksport.",
        ),
    ),
    (
        "scaled by its transform",
        (
            "The model works. Apply the scale in the program it was made in, so that the light falls on it rightly.",
            "Model działa. Zastosuj skalę w programie, w którym powstał, a będzie poprawnie oświetlony.",
        ),
    ),
    (
        "have no area",
        (
            "They can't be seen, so nothing is lost. Delete them in the program the model was made in.",
            "I tak ich nie widać, więc nic nie ginie. Usuń je w programie, w którym powstał model.",
        ),
    ),
    (
        "one counts",
        ("Leave one of the entries.", "Zostaw jeden z wpisów."),
    ),
    (
        "is given again",
        ("Leave one of the entries.", "Zostaw jeden z wpisów."),
    ),
    (
        "means nothing",
        (
            "The word is passed over here. Check its spelling and whether it is in the right section; often the entry before it has a value too many.",
            "To słowo jest tu pomijane. Sprawdź jego pisownię i to, czy jest we właściwej sekcji; często wpis przed nim ma o jedną wartość za dużo.",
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
        for (message, advice) in [
            ("Brake: BCN is given twice; the first one counts", "Leave one"),
            (
                "`horn1:` is given more than once; the last one counts",
                "Leave one",
            ),
            (
                "Load: is given again; what it says goes over what was said before",
                "Leave one",
            ),
            ("no texture is given for \"texture1:\"", "Compare this line"),
            ("the include has no \"end\"", "Look for the \"end\""),
            (
                "track \"t1\": it has no length; expected two different ends",
                "Give both ends",
            ),
            (
                "the sound which begins here has no `}` after it, so it takes the rest of the text",
                "Write }",
            ),
        ] {
            let fault = Fault::new(Kind::Text, at.clone(), message);
            let told = repair(&fault, Language::English);
            assert!(told.starts_with(advice), "{message}: {told}");
        }
        let mut fault = Fault::new(Kind::MissingTrack, at, "tor1");
        fault.hint = Some(Hint::Similar("tor_1".into()));
        assert!(repair(&fault, Language::Polish).starts_with("Może chodziło o „tor_1”."));
        assert_eq!(
            title(fault.kind, &fault.target, Language::Polish),
            "Brak toru „tor1”"
        );
    }
}
