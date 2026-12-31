// SPDX-License-Identifier: MPL-2.0
//! What the map has to say to the player: translation keys, and the sentences in Polish and English.

pub use rsz_net::Language;

/// A text for the player: the key of the translation, and the values for its `{name}` places.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    /// The key.
    pub key: &'static str,
    /// What goes into the places.
    pub values: Vec<(&'static str, String)>,
}

impl Label {
    /// One without values.
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            values: Vec::new(),
        }
    }

    /// Fills in one of the places.
    pub fn with(mut self, name: &'static str, value: impl ToString) -> Self {
        self.values.push((name, value.to_string()));
        self
    }

    /// The text with the values in it. A key which isn't in the table gives itself.
    pub fn render(&self, language: Language) -> String {
        let Some((_, polish, english)) = TEXTS.iter().find(|(key, ..)| *key == self.key) else {
            return self.key.to_owned();
        };
        let mut rest = match language {
            Language::Polish => *polish,
            Language::English => *english,
        };
        let mut result = String::new();
        // one pass, so that a value with a `{name}` in it stays as it is
        while let Some((before, after)) = rest.split_once('{') {
            result.push_str(before);
            let Some((name, after)) = after.split_once('}') else {
                break;
            };
            let value = self.values.iter().find(|(known, _)| *known == name);
            result.push_str(value.map_or("?", |(_, value)| value));
            rest = after;
        }
        result.push_str(rest);
        result
    }
}

/// All the texts of the crate: key, Polish, English. For the table of translations of the game.
pub const TEXTS: &[(&str, &str, &str)] = &[
    ("map.switch", "Zwrotnica {name}", "Switch {name}"),
    (
        "map.cross_switch",
        "Rozjazd krzyżowy {name}",
        "Slip switch {name}",
    ),
    ("map.signal", "Sygnalizator {name}", "Signal {name}"),
    ("map.crossing", "Przejazd {name}", "Level crossing {name}"),
    ("map.control", "Sterowanie {name}", "Control {name}"),
    ("map.vehicle", "Pociąg {name}", "Train {name}"),
    (
        "map.vehicle.moving",
        "Pociąg {name}, {speed} km/h",
        "Train {name}, {speed} km/h",
    ),
    ("map.station", "{name}", "{name}"),
    ("map.post", "Kilometr {name}", "Kilometre {name}"),
    ("map.track", "Tor {name}", "Track {name}"),
    ("map.unnamed", "bez nazwy", "unnamed"),
    ("map.track.limit", "do {speed} km/h", "up to {speed} km/h"),
    ("map.track.free", "wolny", "free"),
    ("map.track.occupied", "zajęty", "occupied"),
    ("map.track.shut", "nieprzejezdny", "impassable"),
    (
        "map.switch.straight",
        "nastawiona na wprost (+)",
        "set straight (+)",
    ),
    (
        "map.switch.diverging",
        "nastawiona na bok (-)",
        "set to the branch (-)",
    ),
    ("map.switch.moving", "w ruchu", "moving"),
    ("map.switch.run_through", "rozpruta", "run through"),
    ("map.aspect.stop", "Stój", "Stop"),
    (
        "map.aspect.stop_then_go",
        "Stój, potem jazda z ostrożnością",
        "Stop, then go on with caution",
    ),
    ("map.aspect.go", "Jazda", "Proceed"),
    (
        "map.aspect.go_at",
        "Jazda {speed} km/h",
        "Proceed at {speed} km/h",
    ),
    (
        "map.aspect.go_to_stop",
        "Jazda, następny wskazuje Stój",
        "Proceed, the next one shows Stop",
    ),
    (
        "map.aspect.go_at_to_stop",
        "Jazda {speed} km/h, następny wskazuje Stój",
        "Proceed at {speed} km/h, the next one shows Stop",
    ),
    (
        "map.aspect.shunting_stop",
        "Jazda manewrowa zabroniona",
        "Shunting forbidden",
    ),
    (
        "map.aspect.shunting",
        "Jazda manewrowa dozwolona",
        "Shunting permitted",
    ),
    (
        "map.aspect.crossing_shut",
        "Przejazd zabezpieczony",
        "Level crossing protected",
    ),
    (
        "map.aspect.crossing_open",
        "Przejazd niezabezpieczony, przez niego {speed} km/h",
        "Level crossing not protected, {speed} km/h over it",
    ),
    ("map.aspect.unknown", "Wskazanie nieznane", "Aspect unknown"),
    ("map.order.straight", "Na wprost (+)", "Straight (+)"),
    ("map.order.diverge", "Na bok (-)", "To the branch (-)"),
    ("map.order.way", "Przebieg {way}", "Way {way}"),
    ("map.order.open", "Otwórz", "Open"),
    ("map.order.close", "Zamknij", "Close"),
    ("map.order.signal", "Sygnał {name}", "Signal {name}"),
    ("map.order.lamp_off", "Światło {lamp}: zgaś", "Lamp {lamp}: off"),
    ("map.order.lamp_on", "Światło {lamp}: zapal", "Lamp {lamp}: on"),
    (
        "map.order.lamp_blinks",
        "Światło {lamp}: miganie",
        "Lamp {lamp}: flashing",
    ),
    ("map.order.route_train", "Ustaw dla pociągu", "Set for a train"),
    (
        "map.order.route_shunting",
        "Ustaw dla manewrów",
        "Set for shunting",
    ),
    (
        "map.order.take_back",
        "Zwolnij drogę nr {number}",
        "Take back route {number}",
    ),
    (
        "map.route.train",
        "Droga nr {number} dla pociągu: {name}",
        "Route {number} for a train: {name}",
    ),
    (
        "map.route.shunting",
        "Droga nr {number} dla manewrów: {name}",
        "Route {number} for shunting: {name}",
    ),
    (
        "map.route.throwing",
        "zwrotnice się przestawiają",
        "the switches are moving",
    ),
    (
        "map.route.set",
        "ustawiona, sygnał podany",
        "set, the signal is cleared",
    ),
    ("map.route.entered", "jedzie po niej pociąg", "a train is on it"),
    (
        "map.route.taken_back",
        "odwołana, czeka na zatrzymanie pociągu",
        "taken back, waits for a train to stop",
    ),
    (
        "map.route.same_signal",
        "To jest początek drogi. Wskaż, dokąd ma prowadzić.",
        "The route begins here. Click where it is to lead.",
    ),
    (
        "map.route.unread",
        "Sygnalizator {name} nie należy do żadnego toru.",
        "Signal {name} belongs to no track.",
    ),
    (
        "map.route.no_end",
        "Droga kończy się przy sygnalizatorze albo na końcu toru.",
        "A route ends at a signal or at the end of a track.",
    ),
    ("map.obstacle", "Przeszkoda: {name}", "Obstacle: {name}"),
    (
        "map.obstacle.hit",
        "najechał na nią pociąg",
        "a train ran into it",
    ),
    ("map.order.run", "Uruchom {name}", "Run {name}"),
    (
        "map.warning.occupied",
        "Na rozjeździe stoi pojazd. Przestawienie go wykolei.",
        "A vehicle stands on the switch. Throwing it will derail the vehicle.",
    ),
    (
        "map.warning.run_through",
        "Zwrotnica jest rozpruta i może nie przyjąć polecenia.",
        "The switch was run through and may refuse the order.",
    ),
    ("map.strip.end", "Koniec toru", "End of track"),
    ("map.strip.occupied", "Tor zajęty", "Track occupied"),
    ("map.strip.no_limit", "bez ogr.", "no limit"),
    ("map.legend.set", "Nastawiona droga", "Way set"),
    ("map.legend.free", "Tor wolny", "Track free"),
    ("map.legend.occupied", "Tor zajęty", "Track occupied"),
    ("map.legend.wire", "Sieć trakcyjna", "Overhead wire"),
    ("map.legend.dead_wire", "Sieć bez napięcia", "Wire without power"),
    ("map.legend.stop", "Stój", "Stop"),
    ("map.legend.go", "Jazda", "Proceed"),
    (
        "map.legend.ahead",
        "Droga przed pociągiem i za nim",
        "Way before and behind a train",
    ),
    (
        "map.legend.go_to_stop",
        "Jazda, następny: Stój",
        "Proceed, next one at Stop",
    ),
    ("map.legend.shunting", "Manewrowy", "Shunting"),
    ("map.legend.platform", "Peron", "Platform"),
    ("map.legend.route", "Droga dla pociągu", "Route for a train"),
    (
        "map.legend.route_shunting",
        "Droga dla manewrów",
        "Route for shunting",
    ),
    ("map.legend.obstacle", "Przeszkoda", "Obstacle"),
];

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn places(text: &str) -> BTreeSet<&str> {
        text.split('{')
            .skip(1)
            .filter_map(|part| part.split('}').next())
            .collect()
    }

    #[test]
    fn every_text_is_there_in_both_languages_with_the_same_places() {
        let keys: BTreeSet<_> = TEXTS.iter().map(|(key, ..)| key).collect();
        assert_eq!(keys.len(), TEXTS.len());
        for (key, polish, english) in TEXTS {
            assert!(!polish.is_empty() && !english.is_empty(), "{key}");
            assert_eq!(places(polish), places(english), "{key}");
        }
    }

    #[test]
    fn every_key_the_crate_uses_is_in_the_table() {
        let sources = [
            include_str!("orders.rs"),
            include_str!("under.rs"),
            include_str!("dispatch.rs"),
            include_str!("signals.rs"),
            include_str!("switches.rs"),
            include_str!("route.rs"),
            include_str!("route/draw.rs"),
            include_str!("legend.rs"),
            include_str!("draw.rs"),
        ];
        let mut used = BTreeSet::new();
        for source in sources {
            for part in source.split("\"map.").skip(1) {
                used.extend(part.split('"').next().map(|key| format!("map.{key}")));
            }
        }
        assert!(used.len() > 30);
        for key in &used {
            assert!(TEXTS.iter().any(|(known, ..)| known == key), "{key}");
        }
        for (key, ..) in TEXTS {
            assert!(used.contains(*key), "{key} isn't used");
        }
    }

    #[test]
    fn values_go_in_once() {
        let label = Label::new("map.aspect.go_at").with("speed", "{speed}");
        assert_eq!(label.render(Language::English), "Proceed at {speed} km/h");
        assert_eq!(
            Label::new("map.signal").render(Language::Polish),
            "Sygnalizator ?"
        );
        assert_eq!(Label::new("no.such").render(Language::Polish), "no.such");
    }
}
