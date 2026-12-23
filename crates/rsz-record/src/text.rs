// SPDX-License-Identifier: MPL-2.0
//! The texts for the player, by keys, in Polish and in English.

use serde::{Deserialize, Serialize};

/// A language the texts are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    /// Polish.
    #[default]
    #[serde(rename = "pl")]
    Polish,
    /// English.
    #[serde(rename = "en")]
    English,
}

impl Language {
    /// Its two letters.
    pub fn code(self) -> &'static str {
        match self {
            Self::Polish => "pl",
            Self::English => "en",
        }
    }

    /// A number with so many digits after the point, which is a comma in Polish.
    pub fn number(self, value: f64, digits: usize) -> String {
        let text = format!("{value:.digits$}");
        // no "-0"
        let text = match text.strip_prefix('-') {
            Some(rest) if rest.chars().all(|sign| matches!(sign, '0' | '.')) => rest.to_owned(),
            _ => text,
        };
        match self {
            Self::Polish => text.replace('.', ","),
            Self::English => text,
        }
    }
}

/// The text of a key with `values` put into its places, as `{speed}`. A key which isn't there gives itself.
pub fn text(language: Language, key: &str, values: &[(&str, String)]) -> String {
    let Some((_, english, polish)) = TEXTS.iter().find(|(known, _, _)| *known == key) else {
        return key.to_owned();
    };
    let mut rest = match language {
        Language::Polish => *polish,
        Language::English => *english,
    };
    let mut out = String::new();
    // in one go, so that braces in a value stay what they are
    while let Some((before, after)) = rest.split_once('{') {
        out.push_str(before);
        let Some((name, after)) = after.split_once('}') else {
            rest = after;
            break;
        };
        if let Some((_, value)) = values.iter().find(|(known, _)| *known == name) {
            out.push_str(value);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// All keys, each with its English and its Polish text.
pub const TEXTS: &[(&str, &str, &str)] = &[
    // the rules of the score
    (
        "rule.start",
        "Every drive starts with 100 points. Mistakes take points away; what the computer drives and what others do costs nothing.",
        "Każda jazda zaczyna się od 100 punktów. Błędy odejmują punkty; za to, co prowadzi komputer i co robią inni, nic nie tracisz.",
    ),
    (
        "rule.derailed",
        "A train which leaves the rails gets 0 points.",
        "Pociąg, który się wykolei, dostaje 0 punktów.",
    ),
    (
        "rule.signals",
        "A signal passed at stop costs 40 points. The stop of an automatic block, which may be passed slowly, is free.",
        "Sygnał „Stój” minięty bez zezwolenia kosztuje 40 punktów. Stój blokady samoczynnej, które wolno minąć powoli, nic nie kosztuje.",
    ),
    (
        "rule.speeding",
        "Every 10 seconds more than 5 km/h above the limit of the track or of the timetable cost 1 point, 40 at most.",
        "Każde 10 sekund jazdy o ponad 5 km/h szybciej, niż pozwala tor lub rozkład, kosztuje 1 punkt, najwyżej 40.",
    ),
    (
        "rule.emergency",
        "An emergency braking costs 5 points: little, for sometimes it is right. Radio-stop and the alarm chain are free.",
        "Hamowanie nagłe kosztuje 5 punktów: niewiele, bo czasem jest słuszne. Radio-stop i hamulec bezpieczeństwa nic nie kosztują.",
    ),
    (
        "rule.vigilance",
        "A braking by the vigilance device or the cab signalling, not acknowledged in time, costs 5 points.",
        "Hamowanie wdrożone przez czuwak lub SHP, gdy nie potwierdzisz na czas, kosztuje 5 punktów.",
    ),
    (
        "rule.couplings",
        "A coupling at more than 5 km/h costs 5 points.",
        "Najazd na sprzęg z prędkością ponad 5 km/h kosztuje 5 punktów.",
    ),
    (
        "rule.comfort",
        "Every jolt and every hard braking costs 1 point, 10 at most.",
        "Każde szarpnięcie i każde ostre hamowanie kosztuje 1 punkt, najwyżej 10.",
    ),
    (
        "rule.punctuality",
        "Stops reached 6 minutes late or more, left too early or not made cost up to 20 points: as great a part of them as of the stops.",
        "Postoje osiągnięte z opóźnieniem 6 minut lub większym, opuszczone za wcześnie albo pominięte kosztują do 20 punktów: taką ich część, jaką stanowią wśród postojów.",
    ),
    (
        "rule.none",
        "A drive shorter than 100 m has no score.",
        "Jazda krótsza niż 100 m nie ma oceny.",
    ),
    // what happened
    (
        "event.signal",
        "Passed the signal {name} at stop",
        "Minięty sygnał „Stój” na semaforze {name}",
    ),
    (
        "event.speeding",
        "Too fast by up to {speed} km/h for {seconds} s",
        "Przekroczona prędkość, najwyżej o {speed} km/h, przez {seconds} s",
    ),
    (
        "event.emergency",
        "Emergency braking at {speed} km/h",
        "Hamowanie nagłe przy {speed} km/h",
    ),
    (
        "event.vigilance",
        "Braked by the train protection, not acknowledged in time",
        "Hamowanie wdrożone przez czuwak lub SHP, brak potwierdzenia na czas",
    ),
    ("event.jolt", "Jolt, {jerk} m/s³", "Szarpnięcie, {jerk} m/s³"),
    (
        "event.hard_braking",
        "Hard braking, {deceleration} m/s²",
        "Ostre hamowanie, {deceleration} m/s²",
    ),
    (
        "event.coupling",
        "Coupled at {speed} km/h",
        "Najazd na sprzęg z prędkością {speed} km/h",
    ),
    (
        "event.derailed",
        "Derailed at {speed} km/h",
        "Wykolejenie przy {speed} km/h",
    ),
    (
        "event.horn",
        "No horn where it was asked for",
        "Brak sygnału „Baczność” w miejscu, gdzie był wymagany",
    ),
    (
        "event.left_early",
        "Left {name} before the departure",
        "Odjazd ze stacji {name} przed czasem",
    ),
    (
        "event.missed",
        "Didn't stop at {name}",
        "Pominięty postój: {name}",
    ),
    // the page
    ("report.title", "Report of a drive", "Raport z jazdy"),
    ("report.score", "Score", "Ocena"),
    ("report.of_100", "of 100", "na 100"),
    (
        "report.no_score",
        "none, the drive was too short",
        "brak, jazda była za krótka",
    ),
    (
        "report.cut_short",
        "The recording was cut short: its last seconds may be missing.",
        "Zapis został przerwany: może brakować ostatnich sekund.",
    ),
    ("report.scenery", "Scenery", "Sceneria"),
    ("report.date", "Date", "Data"),
    ("report.train", "Train", "Pociąg"),
    ("report.vehicle", "Vehicle", "Pojazd"),
    (
        "report.simulated_time",
        "Time in the simulation",
        "Czas w symulacji",
    ),
    ("report.distance", "Driven", "Przejechane"),
    ("report.driving_time", "Time on the move", "Czas w ruchu"),
    (
        "report.computer_distance",
        "Driven by the computer",
        "Prowadzone przez komputer",
    ),
    ("report.top_speed", "Highest speed", "Największa prędkość"),
    ("report.energy", "Energy of the engine", "Energia silników"),
    ("report.energy_per_km", "Energy per km", "Energia na km"),
    (
        "report.electric_braking",
        "Energy of electric braking",
        "Energia hamowania elektrycznego",
    ),
    ("report.on_time", "Stops on time", "Postoje o czasie"),
    (
        "report.horns",
        "Horn where asked for",
        "Sygnał „Baczność” tam, gdzie wymagany",
    ),
    (
        "report.acknowledged",
        "Reminders of the train protection",
        "Przypomnienia czuwaka i SHP",
    ),
    ("report.chart", "Speed along the way", "Prędkość na trasie"),
    ("report.speed", "Speed", "Prędkość"),
    ("report.limit", "Limit", "Ograniczenie"),
    ("report.points", "Points", "Punkty"),
    ("report.lost", "Points lost", "Stracone punkty"),
    ("report.rule", "Rule", "Zasada"),
    (
        "report.rules",
        "How the score is counted",
        "Jak liczona jest ocena",
    ),
    ("report.stops", "Stops", "Postoje"),
    ("report.station", "Station", "Stacja"),
    ("report.planned_arrival", "Arrival planned", "Przyjazd planowy"),
    ("report.arrival", "Arrival", "Przyjazd"),
    ("report.planned_departure", "Departure planned", "Odjazd planowy"),
    ("report.departure", "Departure", "Odjazd"),
    ("report.late", "Late [min]", "Opóźnienie [min]"),
    (
        "report.stop_error",
        "Short of the stop [m]",
        "Przed miejscem zatrzymania [m]",
    ),
    ("report.remark", "Remark", "Uwaga"),
    ("report.left_early", "left too early", "odjazd za wcześnie"),
    ("report.missed", "not made", "pominięty"),
    ("report.events", "What happened", "Zdarzenia"),
    ("report.no_events", "No mistakes.", "Bez błędów."),
    (
        "report.more_events",
        "And {count} more, which aren't listed.",
        "I jeszcze {count}, których nie wymieniono.",
    ),
    ("report.time", "Time", "Godzina"),
    ("report.kilometre", "Kilometre", "Kilometr"),
    ("report.event", "Event", "Zdarzenie"),
    ("report.trainee", "Trainee", "Szkolony"),
    ("report.instructor", "Instructor", "Instruktor"),
    ("report.remarks", "Remarks", "Uwagi"),
    (
        "report.private",
        "The program has put no name into this report. It was made on this computer and sent nowhere.",
        "Program nie wpisał do raportu żadnych nazwisk. Raport powstał na tym komputerze i nigdzie go nie wysłano.",
    ),
    ("report.section", "Section", "Część"),
    ("report.what", "What", "Co"),
    ("report.value", "Value", "Wartość"),
    ("report.unit", "Unit", "Jednostka"),
    ("report.summary", "Summary", "Podsumowanie"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_in_both_languages_with_the_same_places() {
        let places = |text: &str| {
            let mut places: Vec<_> = text
                .split('{')
                .skip(1)
                .map(|rest| rest.split('}').next().unwrap().to_owned())
                .collect();
            places.sort();
            places
        };
        for (index, (key, english, polish)) in TEXTS.iter().enumerate() {
            assert!(
                !english.is_empty() && !polish.is_empty() && english != polish || *key == "report.instructor",
                "{key}"
            );
            assert_eq!(places(english), places(polish), "{key}");
            assert!(
                TEXTS.iter().skip(index + 1).all(|(other, _, _)| other != key),
                "{key} twice"
            );
        }
    }

    #[test]
    fn every_key_is_used_and_every_used_key_is_there() {
        let sources = [
            include_str!("report/mod.rs"),
            include_str!("report/html.rs"),
            include_str!("report/csv.rs"),
            include_str!("report/chart.rs"),
            include_str!("drive/score.rs"),
            include_str!("drive/log.rs"),
        ]
        .concat();
        for (key, _, _) in TEXTS {
            assert!(sources.contains(&format!("\"{key}\"")), "nobody uses {key}");
        }
        for word in sources.split('"') {
            let ours = ["rule.", "event.", "report."]
                .iter()
                .any(|start| word.starts_with(start));
            if ours
                && word
                    .chars()
                    .all(|sign| sign.is_ascii_lowercase() || "._0123456789".contains(sign))
            {
                assert!(TEXTS.iter().any(|(key, _, _)| *key == word), "no text for {word}");
            }
        }
    }

    #[test]
    fn values_and_numbers() {
        let values = [("name", "{speed}".to_owned())];
        assert_eq!(
            text(Language::English, "event.signal", &values),
            "Passed the signal {speed} at stop"
        );
        assert_eq!(Language::Polish.number(-1.25, 1), "-1,2");
        assert_eq!(Language::English.number(-0.04, 1), "0.0");
        assert_eq!(text(Language::Polish, "nothing", &[]), "nothing");
    }
}
