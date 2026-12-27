// SPDX-License-Identifier: MPL-2.0
//! What is shown of a player, and the form Discord wants it in.
//!
//! Discord refuses the whole when one field is a letter too long or too short, so everything is brought within its limits here:
//! what is too long is cut, and what can't be is left out.

use serde_json::{Map, Value, json};

/// The most letters of a line and of what a picture says.
const LINE: usize = 128;
/// The most letters on a button.
const LABEL: usize = 32;
/// The longest link of a button, and of a text or a picture.
const LINK: usize = 512;
const LINK_OF_TEXT: usize = 256;
/// The longest name of a picture, which may be the address of one.
const PICTURE: usize = 300;
/// The longest secret, and the longest name of a party.
const SECRET: usize = 128;
/// The most buttons.
const BUTTONS: usize = 2;

/// What the player does with the game: the word before its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    /// *Plays*.
    #[default]
    Playing,
    /// *Watches*. With a beginning and an end Discord draws a bar of how much of the time is over.
    Watching,
}

/// Which line stands beside the name of the player in the lists of others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shown {
    /// The name of the game.
    #[default]
    Name,
    /// The second line.
    State,
    /// The first line.
    Details,
}

/// A line of text, which may be a link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Line {
    /// What it says.
    pub text: String,
    /// Where a click on it leads: a page of `https`.
    pub link: Option<String>,
}

impl Line {
    /// Without a link.
    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            link: None,
        }
    }
}

/// A picture.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Picture {
    /// Its name among the pictures of the application, or the address of one.
    pub name: String,
    /// What it says when the pointer is on it.
    pub text: String,
    /// Where a click on it leads.
    pub link: Option<String>,
}

/// Those who play together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Party {
    /// The same for all of them, and for nobody else.
    pub id: String,
    /// How many there are.
    pub size: u32,
    /// How many there may be.
    pub most: u32,
}

/// A button on the profile of the player, which others see.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Button {
    /// What stands on it.
    pub label: String,
    /// The page it opens.
    pub link: String,
}

/// All that is shown of a player.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Activity {
    /// Plays or watches.
    pub kind: Kind,
    /// What stands beside the name of the player.
    pub shown: Shown,
    /// The first line: what the player does.
    pub details: Option<Line>,
    /// The second line: how it goes.
    pub state: Option<Line>,
    /// Since when, seconds since 1970. Discord counts on from it.
    pub began: Option<u64>,
    /// Until when, seconds since 1970.
    pub ends: Option<u64>,
    /// The large picture.
    pub large: Option<Picture>,
    /// The small one in its corner.
    pub small: Option<Picture>,
    /// The name of the picture on an invitation.
    pub cover: Option<String>,
    /// With whom.
    pub party: Option<Party>,
    /// What a friend who joins is given. With it others see *Join* or *Ask to join*.
    pub join: Option<String>,
    /// Up to two buttons. Discord takes none beside a way to join, so they are left out then.
    pub buttons: Vec<Button>,
}

/// So many letters of a text at most, with a sign for what is missing. Nothing for a text of less than two, which Discord refuses.
fn cut(text: &str, most: usize) -> Option<String> {
    let text: String = text
        .split(char::is_control)
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // counted as JavaScript does
    let long: usize = text.chars().map(char::len_utf16).sum();
    if long < 2 {
        return None;
    }
    if long <= most {
        return Some(text);
    }
    let mut left = most.saturating_sub(1);
    let mut short = String::new();
    for letter in text.chars() {
        let Some(rest) = left.checked_sub(letter.len_utf16()) else {
            break;
        };
        left = rest;
        short.push(letter);
    }
    Some(short.trim_end().to_owned() + "…")
}

/// Whether a page may be linked to: `https`, no longer than this, and no letter which has to be written otherwise in an address.
pub fn is_page(link: &str, most: usize) -> bool {
    let host = link
        .strip_prefix("https://")
        .and_then(|rest| rest.split('/').next());
    link.len() <= most
        && host.is_some_and(|host| host.contains('.') && !host.contains('@'))
        && link
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b'"' | b'<' | b'>' | b'\\' | b'`'))
}

/// Whether Discord takes a name as it is: half a secret or half an address is worth nothing, so these aren't cut.
fn fits(name: &str, most: usize) -> bool {
    (2..=most).contains(&name.chars().count())
}

impl Activity {
    /// The form Discord takes. `is_simple` leaves out what only newer ones know: links on texts and pictures, the line beside the
    /// name and the picture of an invitation.
    pub fn json(&self, is_simple: bool) -> Value {
        let mut all = Map::new();
        let kind = match self.kind {
            Kind::Playing => 0,
            Kind::Watching => 3,
        };
        all.insert("type".into(), kind.into());
        if !is_simple {
            let shown = match self.shown {
                Shown::State if self.state.is_some() => 1,
                Shown::Details if self.details.is_some() => 2,
                _ => 0,
            };
            all.insert("status_display_type".into(), shown.into());
        }
        let link = |link: &Option<String>| {
            let link = link.as_ref().filter(|_| !is_simple);
            link.filter(|link| is_page(link, LINK_OF_TEXT)).cloned()
        };
        for (name, line) in [("details", &self.details), ("state", &self.state)] {
            let Some((line, text)) = line
                .as_ref()
                .and_then(|line| Some((line, cut(&line.text, LINE)?)))
            else {
                continue;
            };
            all.insert(name.into(), text.into());
            if let Some(link) = link(&line.link) {
                all.insert(format!("{name}_url"), link.into());
            }
        }
        let mut times = Map::new();
        times.extend(self.began.map(|began| ("start".to_owned(), began.into())));
        times.extend(self.ends.map(|ends| ("end".to_owned(), ends.into())));
        let mut pictures = Map::new();
        for (size, picture) in [("large", &self.large), ("small", &self.small)] {
            let Some(picture) = picture.as_ref().filter(|picture| fits(&picture.name, PICTURE)) else {
                continue;
            };
            pictures.insert(format!("{size}_image"), picture.name.clone().into());
            pictures.extend(cut(&picture.text, LINE).map(|text| (format!("{size}_text"), text.into())));
            pictures.extend(link(&picture.link).map(|link| (format!("{size}_url"), link.into())));
        }
        let cover = self.cover.as_ref().filter(|cover| fits(cover, PICTURE));
        if let Some(cover) = cover.filter(|_| !is_simple) {
            pictures.insert("invite_cover_image".into(), cover.clone().into());
        }
        for (name, part) in [("timestamps", times), ("assets", pictures)] {
            if !part.is_empty() {
                all.insert(name.into(), part.into());
            }
        }
        let party = self.party.as_ref().filter(|party| fits(&party.id, SECRET));
        if let Some(party) = party {
            let mut value = json!({ "id": party.id });
            if let Some(value) = value.as_object_mut().filter(|_| party.size > 0) {
                value.insert("size".into(), json!([party.size, party.most.max(party.size)]));
            }
            all.insert("party".into(), value);
        }
        // a friend can only join somebody who has a party
        let join = self.join.as_ref().filter(|join| fits(join, SECRET));
        let join = join.filter(|join| party.is_some_and(|party| party.id != **join));
        if let Some(join) = join {
            all.insert("secrets".into(), json!({ "join": join }));
        } else {
            let buttons: Vec<Value> = self
                .buttons
                .iter()
                .filter(|button| is_page(&button.link, LINK))
                .filter_map(|button| Some(json!({ "label": cut(&button.label, LABEL)?, "url": button.link })))
                .take(BUTTONS)
                .collect();
            if !buttons.is_empty() {
                all.insert("buttons".into(), buttons.into());
            }
        }
        all.insert("instance".into(), party.is_some().into());
        all.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole_one() -> Activity {
        Activity {
            kind: Kind::Playing,
            shown: Shown::Details,
            details: Some(Line {
                text: "Os 101 Testowo – Próbowice".into(),
                link: Some("https://example.org/os101".into()),
            }),
            state: Some(Line::plain("87 km/h")),
            began: Some(1_507_665_886),
            ends: Some(1_507_666_209),
            large: Some(Picture {
                name: "eu07".into(),
                text: "EU07-1042".into(),
                link: Some("https://example.org/eu07".into()),
            }),
            small: Some(Picture {
                name: "driving".into(),
                text: "Jedzie".into(),
                link: None,
            }),
            cover: Some("cover".into()),
            party: Some(Party {
                id: "abc".into(),
                size: 2,
                most: 8,
            }),
            join: Some("ABCD-EFGH".into()),
            buttons: vec![Button {
                label: "Strona".into(),
                link: "https://example.org".into(),
            }],
        }
    }

    #[test]
    fn all_of_it_has_the_form_of_the_documentation() {
        assert_eq!(
            whole_one().json(false),
            json!({
                "type": 0,
                "status_display_type": 2,
                "details": "Os 101 Testowo – Próbowice",
                "details_url": "https://example.org/os101",
                "state": "87 km/h",
                "timestamps": { "start": 1_507_665_886, "end": 1_507_666_209 },
                "assets": {
                    "large_image": "eu07",
                    "large_text": "EU07-1042",
                    "large_url": "https://example.org/eu07",
                    "small_image": "driving",
                    "small_text": "Jedzie",
                    "invite_cover_image": "cover",
                },
                "party": { "id": "abc", "size": [2, 8] },
                "secrets": { "join": "ABCD-EFGH" },
                "instance": true,
            })
        );
    }

    #[test]
    fn an_older_discord_gets_what_it_knows() {
        let simple = whole_one().json(true).to_string();
        for new in ["_url", "status_display_type", "invite_cover_image"] {
            assert!(!simple.contains(new), "{new} in {simple}");
        }
        assert!(simple.contains("large_image") && simple.contains("secrets"));
    }

    #[test]
    fn buttons_are_there_when_nobody_can_join() {
        let mut one = whole_one();
        one.join = None;
        let seen = one.json(false);
        assert_eq!(
            seen["buttons"],
            json!([{ "label": "Strona", "url": "https://example.org" }])
        );
        assert!(seen.get("secrets").is_none());
        // without a party there is nobody to join, and Discord would refuse the secret
        let mut one = whole_one();
        one.party = None;
        assert!(one.json(false).get("secrets").is_none());
        assert_eq!(one.json(false)["instance"], json!(false));
    }

    #[test]
    fn texts_are_brought_within_the_limits() {
        assert_eq!(cut("a", 128), None);
        assert_eq!(cut(" a\n\t ", 128), None);
        assert_eq!(cut("Os 101\n Halny ", 128).as_deref(), Some("Os 101 Halny"));
        let long = cut(&"ż".repeat(300), 128).expect("a text");
        assert_eq!(long.chars().count(), 128);
        assert!(long.ends_with('…'));
        // a sign of two halves isn't cut in the middle, and counts twice
        assert_eq!(cut(&"🚆".repeat(5), 6).as_deref(), Some("🚆🚆…"));
    }

    #[test]
    fn half_a_secret_is_none() {
        let mut one = whole_one();
        one.join = Some("x".repeat(129));
        assert!(one.json(false).get("secrets").is_none());
        one.join = Some("x".repeat(128));
        assert!(one.json(false).get("secrets").is_some());
        // Discord wants the secret and the party to differ
        one.join = Some("abc".into());
        assert!(one.json(false).get("secrets").is_none());
    }

    #[test]
    fn only_pages_are_linked() {
        assert!(is_page("https://pl.wikipedia.org/wiki/EU07", 256));
        for bad in [
            "",
            "http://example.org",
            "ruszyna://join/x",
            "https://localhost/",
            "https://known.pl@evil.example/",
            "https://example.org/a b",
            "https://example.org/ż",
        ] {
            assert!(!is_page(bad, 256), "{bad}");
        }
    }

    proptest::proptest! {
        #[test]
        fn whatever_is_shown_keeps_to_the_limits(
            text in ".{0,200}", name in ".{0,310}", link in "(https://a\\.pl/)?.{0,20}", size in 0_u32..9, most in 0_u32..9
        ) {
            let line = Line { text: text.clone(), link: Some(link.clone()) };
            let picture = Picture { name: name.clone(), text: text.clone(), link: Some(link.clone()) };
            let one = Activity {
                details: Some(line.clone()),
                state: Some(line),
                large: Some(picture.clone()),
                small: Some(picture),
                party: Some(Party { id: name.clone(), size, most }),
                join: Some(text.clone()),
                buttons: vec![Button { label: text, link }; 3],
                ..Activity::default()
            };
            let seen = one.json(false);
            for field in ["details", "state"] {
                if let Some(text) = seen[field].as_str() {
                    proptest::prop_assert!((2..=128).contains(&text.encode_utf16().count()));
                }
            }
            if let Some(size) = seen["party"]["size"].as_array() {
                proptest::prop_assert!(size[0].as_u64() <= size[1].as_u64());
            }
            proptest::prop_assert!(!(seen.get("buttons").is_some() && seen.get("secrets").is_some()));
        }
    }
}
