// SPDX-License-Identifier: MPL-2.0
//! What [`super::matching`] has to say of a scenery which has changed since a drive was saved, in Polish.

/// The sentences with their places: in the English one `{}`, in the Polish one the number of the place.
const SENTENCES: &[(&str, &str)] = &[
    (
        "the scenery isn't what it was when the drive was saved; everything the drive needs is where it was",
        "sceneria zmieniła się od zapisania jazdy; wszystko, czego jazda potrzebuje, jest na swoim miejscu",
    ),
    (
        "the track {} isn't where it was, or it is another one now",
        "toru {0} nie ma tam, gdzie był, albo jest to teraz inny tor",
    ),
    (
        "{} tracks stand where the track {} stood",
        "w miejscu toru {1} leży teraz kilka torów: {0}",
    ),
    (
        "the track {} goes on where it ended",
        "tor {0} biegnie dalej tam, gdzie się kończył",
    ),
    (
        "there are {} events {} in the scenery now",
        "w scenerii jest teraz kilka zdarzeń {1}: {0}",
    ),
    (
        "the roads with lanes aren't what they were",
        "drogi z pasami ruchu nie są już takie same",
    ),
    (
        "its scripts remember things of the scenery by their numbers",
        "jej skrypty pamiętają rzeczy ze scenerii po numerach",
    ),
    (
        "the new vehicle {} is in a train of the saved drive",
        "nowy pojazd {0} jest w pociągu z zapisanej jazdy",
    ),
    (
        "the new vehicle {} stands where a vehicle of the saved drive does",
        "nowy pojazd {0} stoi tam, gdzie pojazd z zapisanej jazdy",
    ),
    (
        "the vehicle {} was a {}, it is a {} now",
        "pojazd {0} był typu {1}, a teraz jest typu {2}",
    ),
    (
        "the event {} isn't in the scenery",
        "w scenerii nie ma zdarzenia {0}",
    ),
    (
        "the memory cell {} isn't in the scenery",
        "w scenerii nie ma komórki pamięci {0}",
    ),
    (
        "the model {} isn't in the scenery",
        "w scenerii nie ma modelu {0}",
    ),
    (
        "the sound {} isn't in the scenery",
        "w scenerii nie ma dźwięku {0}",
    ),
    (
        "the launcher {} isn't in the scenery",
        "w scenerii nie ma wyzwalacza {0}",
    ),
    (
        "the power source {} isn't in the scenery",
        "w scenerii nie ma źródła zasilania {0}",
    ),
    (
        "the wire {} isn't in the scenery",
        "w scenerii nie ma przewodu {0}",
    ),
    (
        "the moved part of a model {} isn't in the scenery",
        "w scenerii nie ma ruszonej części modelu {0}",
    ),
    (
        "the vehicle {} isn't in the scenery",
        "w scenerii nie ma pojazdu {0}",
    ),
    (
        "{} of the saved drive have nothing in the scenery to go to ({}), the first one is {}",
        "rzeczy z zapisanej jazdy bez odpowiednika w scenerii: {0} ({1}), pierwsza z nich to {2}",
    ),
    (
        "and {} other things like that",
        "i jeszcze tyle podobnych rzeczy: {0}",
    ),
];

/// What the kinds are called where they stand alone.
const KINDS: &[(&str, &str)] = &[
    ("memory cell", "komórka pamięci"),
    ("model", "model"),
    ("sound", "dźwięk"),
    ("launcher", "wyzwalacz"),
    ("power source", "źródło zasilania"),
    ("wire", "przewód"),
    ("moved part of a model", "ruszona część modelu"),
];

/// A remark or a reason of [`super::RestoreError::Changed`] in Polish; `None` for a text which is none of them.
pub fn in_polish(text: &str) -> Option<String> {
    SENTENCES.iter().find_map(|(english, polish)| {
        let values = values_of(english, text)?;
        let filled = values
            .iter()
            .enumerate()
            .fold((*polish).to_owned(), |filled, (place, value)| {
                let kind = KINDS.iter().find(|(kind, _)| kind == value);
                // only the sentence of what has nothing to go to names a kind by itself
                let value = kind.filter(|_| values.len() == 3 && place == 1);
                filled.replace(
                    &format!("{{{place}}}"),
                    value.map_or(values[place], |(_, polish)| polish),
                )
            });
        Some(filled)
    })
}

/// What stands in the places of a sentence, if the text is this sentence.
fn values_of<'t>(sentence: &str, text: &'t str) -> Option<Vec<&'t str>> {
    let mut pieces = sentence.split("{}");
    let mut rest = text.strip_prefix(pieces.next()?)?;
    let pieces: Vec<&str> = pieces.collect();
    let Some((last, inner)) = pieces.split_last() else {
        return rest.is_empty().then(Vec::new);
    };
    let mut values = Vec::new();
    for piece in inner {
        let (value, after) = rest.split_once(piece)?;
        values.push(value);
        rest = after;
    }
    values.push(rest.strip_suffix(last)?);
    Some(values)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remark_is_told_in_polish_with_its_names() {
        let polish = |text| in_polish(text).expect("it is known");
        assert_eq!(
            polish("the vehicle EP07-424 was a pkp/ep07_v1/4e, it is a pkp/ep09_v1/104e now"),
            "pojazd EP07-424 był typu pkp/ep07_v1/4e, a teraz jest typu pkp/ep09_v1/104e"
        );
        assert_eq!(
            polish("2 tracks stand where the track #1 stood"),
            "w miejscu toru #1 leży teraz kilka torów: 2"
        );
        assert_eq!(
            polish(
                "3 of the saved drive have nothing in the scenery to go to (memory cell), the first one is kom"
            ),
            "rzeczy z zapisanej jazdy bez odpowiednika w scenerii: 3 (komórka pamięci), pierwsza z nich to kom"
        );
        assert_eq!(
            polish("the model model isn't in the scenery"),
            "w scenerii nie ma modelu model"
        );
        assert_eq!(in_polish("something else"), None);
        assert_eq!(in_polish("the track "), None);
    }

    #[test]
    fn every_place_of_a_sentence_is_in_its_translation() {
        for (english, polish) in SENTENCES {
            let places = english.matches("{}").count();
            for place in 0..places {
                assert_eq!(polish.matches(&format!("{{{place}}}")).count(), 1, "{polish}");
            }
            assert_eq!(polish.matches('{').count(), places, "{polish}");
        }
    }
}
