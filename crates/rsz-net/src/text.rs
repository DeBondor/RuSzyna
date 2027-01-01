// SPDX-License-Identifier: MPL-2.0
//! What this crate has to say to the player: a translation key and what goes into the sentence.

use std::fmt::Write;

/// A language the sentences are present in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Language {
    Polish,
    English,
}

/// A sentence for the player: the key of the translation, and the values for its `{name}` places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sentence {
    pub key: &'static str,
    pub values: Vec<(&'static str, String)>,
}

impl Sentence {
    /// A sentence without values.
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            values: Vec::new(),
        }
    }

    /// Fills in one of the places of the sentence.
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.values.push((name, value.to_string()));
        self
    }

    /// The sentence with the values in it. A key which isn't in the table gives the key itself.
    pub fn render(&self, language: Language) -> String {
        let Some((_, polish, english)) = SENTENCES.iter().find(|(key, ..)| *key == self.key) else {
            return self.key.to_owned();
        };
        let mut rest = match language {
            Language::Polish => *polish,
            Language::English => *english,
        };
        let mut result = String::new();
        // one pass over the pattern, so that a value which holds a `{name}` itself (the name of a player) stays as it is
        while let Some(start) = rest.find('{') {
            let (before, after) = rest.split_at(start);
            result.push_str(before);
            let Some(end) = after.find('}') else {
                rest = after;
                break;
            };
            let name = &after[1..end];
            if let Some((_, value)) = self.values.iter().find(|(known, _)| *known == name) {
                result.push_str(value);
            } else {
                let _ = write!(result, "{{{name}}}");
            }
            rest = &after[end + 1..];
        }
        result.push_str(rest);
        result
    }
}

/// All the sentences of the crate: key, Polish, English. For the table of translations of the game.
pub const SENTENCES: &[(&str, &str, &str)] = &[
    (
        "net.code.character",
        "Ten kod zawiera znak, który nigdy w nim nie występuje: {character}. Sprawdź go lub skopiuj ponownie.",
        "This code contains a character that is never used: {character}. Check it or copy it again.",
    ),
    (
        "net.code.length",
        "Kod ma {expected} znaków, wpisano {found}. Skopiuj cały kod.",
        "The code has {expected} characters, you entered {found}. Copy the whole code.",
    ),
    (
        "net.code.check",
        "W kodzie jest literówka.",
        "There is a typing error in the code.",
    ),
    (
        "net.link.wrong",
        "To nie jest zaproszenie do sesji RuSzyny.",
        "This is not an invitation to a session of RuSzyna.",
    ),
    (
        "net.refused.version",
        "Gospodarz ma inną wersję gry ({host_build}, protokół {host}), a Ty {own_build} (protokół {own}). Wszyscy muszą mieć tę samą.",
        "The host has another version of the game ({host_build}, protocol {host}), yours is {own_build} (protocol {own}). Everybody needs the same one.",
    ),
    (
        "net.refused.content",
        "Twoje pliki różnią się od plików gospodarza: {differences}.",
        "Your files differ from the host's: {differences}.",
    ),
    ("net.refused.full", "Sesja jest pełna.", "The session is full."),
    (
        "net.refused.password",
        "Hasło jest błędne.",
        "The password is wrong.",
    ),
    (
        "net.refused.password_needed",
        "Ta sesja wymaga hasła.",
        "This session needs a password.",
    ),
    (
        "net.refused.too_many_tries",
        "Za dużo błędnych haseł. Spróbuj ponownie za kilka minut.",
        "Too many wrong passwords. Try again in some minutes.",
    ),
    (
        "net.refused.banned",
        "Gospodarz nie wpuszcza Cię do tej sesji.",
        "The host keeps you out of this session.",
    ),
    (
        "net.refused.kicked",
        "Usunięto Cię z sesji.",
        "You were removed from the session.",
    ),
    (
        "net.refused.kicked_because",
        "Usunięto Cię z sesji: {reason}",
        "You were removed from the session: {reason}",
    ),
    (
        "net.refused.declined",
        "Gospodarz Cię nie wpuścił.",
        "The host hasn't let you in.",
    ),
    (
        "net.refused.unavailable",
        "Gospodarz nie może teraz nikogo przyjąć. Spróbuj za chwilę.",
        "The host can't take anybody in at the moment. Try again in a while.",
    ),
    (
        "net.refused.misbehaviour",
        "Gospodarz zamknął połączenie, bo dostał coś, czego nie rozumie.",
        "The host has closed the connection, because it got something it doesn't understand.",
    ),
    (
        "net.refused.closing",
        "Gospodarz zakończył sesję.",
        "The host has ended the session.",
    ),
    (
        "net.ended.host_nonsense",
        "Gospodarz przysłał coś, czego ta gra nie rozumie, więc połączenie zamknięto.",
        "The host sent something this game doesn't understand, so the connection was closed.",
    ),
    (
        "net.ended.unreachable",
        "Nie udało się połączyć z gospodarzem.",
        "The host couldn't be reached.",
    ),
    (
        "net.ended.no_answer",
        "Żadna gra nie odpowiada na ten kod. Gospodarz mógł ją zamknąć albo utworzyć nowy kod.",
        "No game answers to this code. The host may have closed it or made a new code.",
    ),
    (
        "net.ended.no_directory",
        "Nie można połączyć się z usługą, która pomaga odnaleźć gospodarza. Sprawdź połączenie z internetem.",
        "The service used to find the host cannot be reached. Check your internet connection.",
    ),
    (
        "net.ended.lost",
        "Połączenie z gospodarzem zostało przerwane i nie udało się go przywrócić. Sesja może nadal trwać: możesz dołączyć ponownie.",
        "The connection with the host was lost and couldn't be restored. The session may still be running: you can join it again.",
    ),
    (
        "net.ended.replaced",
        "Dołączono do tej sesji z innej uruchomionej gry i to ona ma teraz twoje miejsce.",
        "You have joined this session from another running game, and your place is there now.",
    ),
    (
        "net.ended.another_session",
        "Gospodarz zaczął nową sesję. Dołącz do niej jeszcze raz.",
        "The host has begun another session. Join it again.",
    ),
    (
        "net.open.socket",
        "Nie udało się otworzyć portu sieciowego: {reason}",
        "The network port couldn't be opened: {reason}",
    ),
    ("net.content.missing", "brakuje: {name}", "missing: {name}"),
    (
        "net.content.missing_version",
        "brakuje: {name} {version}",
        "missing: {name} {version}",
    ),
    (
        "net.content.extra",
        "gospodarz nie ma: {name}",
        "the host doesn't have: {name}",
    ),
    (
        "net.content.version",
        "{name}: u gospodarza {host}, u Ciebie {own}",
        "{name}: the host has {host}, you have {own}",
    ),
    (
        "net.content.changed",
        "{name}: inna zawartość plików",
        "{name}: the files are different",
    ),
    ("net.content.more", "i jeszcze {count}", "and {count} more"),
    (
        "net.take.taken",
        "Ten pociąg prowadzi ktoś inny.",
        "Somebody else drives this train.",
    ),
    (
        "net.take.unknown",
        "Nie ma już takiego pojazdu.",
        "There is no such vehicle any more.",
    ),
    (
        "net.take.no_cab",
        "W tym pojeździe nie ma kabiny.",
        "There is no cab in this vehicle.",
    ),
    (
        "net.take.not_allowed",
        "Twoja rola nie pozwala prowadzić pociągu.",
        "Your role doesn't let you drive a train.",
    ),
    (
        "net.take.full",
        "W tej kabinie nie ma już miejsca.",
        "There is no room left in this cab.",
    ),
    (
        "net.take.too_often",
        "Za dużo próśb naraz. Spróbuj za chwilę.",
        "Too many requests at once. Try again in a moment.",
    ),
    (
        "net.take.not_ready",
        "Pociągu nie udało się przekazać. Spróbuj jeszcze raz.",
        "The train couldn't be handed over. Try again.",
    ),
    (
        "net.order.not_allowed",
        "Twoja rola na to nie pozwala.",
        "Your role doesn't allow that.",
    ),
    (
        "net.order.too_often",
        "Za dużo poleceń naraz. Spróbuj za chwilę.",
        "Too many orders at once. Try again in a moment.",
    ),
    (
        "net.order.occupied",
        "Nie można: stoi tam pojazd albo droga przebiegu jest utwierdzona.",
        "Not possible: a vehicle stands there, or the route is locked.",
    ),
    (
        "net.order.impossible",
        "Tego nie da się zrobić.",
        "That can't be done.",
    ),
    (
        "net.order.taken",
        "Tym pociągiem jedzie ktoś inny.",
        "Somebody else drives that train.",
    ),
    (
        "net.ended.channel",
        "Gospodarz ma inną wersję gry ({host_build}), a Ty {own_build}. Wszyscy muszą mieć tę samą.",
        "The host has another version of the game ({host_build}), yours is {own_build}. Everybody needs the same one.",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_languages_have_the_same_places() {
        let places = |text: &str| {
            let mut names: Vec<String> = text
                .split('{')
                .skip(1)
                .map(|rest| rest.split('}').next().unwrap().to_owned())
                .collect();
            names.sort();
            names
        };
        let mut keys: Vec<_> = SENTENCES.iter().map(|(key, ..)| key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), SENTENCES.len());
        for (key, polish, english) in SENTENCES {
            assert!(!polish.is_empty() && !english.is_empty(), "{key}");
            assert_eq!(places(polish), places(english), "{key}");
        }
    }

    #[test]
    fn a_value_is_not_a_pattern() {
        let sentence = Sentence::new("net.refused.kicked_because").with("reason", "{reason} {x");
        assert_eq!(
            sentence.render(Language::English),
            "You were removed from the session: {reason} {x"
        );
        assert_eq!(Sentence::new("no.such").render(Language::Polish), "no.such");
    }
}
