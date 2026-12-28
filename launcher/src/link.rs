// SPDX-License-Identifier: MPL-2.0
//! Links: which the window takes in, and which it lets out. Nothing here does anything by itself; the player is asked first.

use rsz_launcher_core::sessions::read_invitation;
use rsz_launcher_core::text::Result;

/// The longest link which is looked at.
const LONGEST: usize = 2048;

/// The word at the beginning of our own links.
pub const SCHEME: &str = "ruszyna";

/// What somebody may give the program to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// The way to a session.
    Invitation(String),
    /// A link of ours which can't be read.
    Broken,
    /// Something else, which is left alone.
    Other,
}

/// The beginning of the schemes by which Discord starts the program, before the number of our application.
const OF_DISCORD: &str = "discord-";

/// Whether a word of a command line is a link of a scheme the system knows us by, well made or not. The system hands on whatever
/// somebody has put into a link, so a command line with one isn't written by the player.
pub fn is_link(word: &str) -> bool {
    let word =
        word.trim_matches(|letter: char| letter.is_whitespace() || letter.is_control() || letter == '"');
    let Some((scheme, _)) = word.split_once(':') else {
        return false;
    };
    let of_discord = |scheme: &str| {
        let number = scheme.get(OF_DISCORD.len()..).unwrap_or_default();
        let begins = scheme.get(..OF_DISCORD.len());
        begins.is_some_and(|begins| begins.eq_ignore_ascii_case(OF_DISCORD))
            && number.bytes().all(|digit| digit.is_ascii_digit())
    };
    scheme.eq_ignore_ascii_case(SCHEME) || of_discord(scheme)
}

/// Looks at a text the program was started with, or the system gave to it.
pub fn opened(text: &str) -> Opened {
    let text = text.trim();
    let ours = text
        .split_once("://")
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case(SCHEME));
    if !ours {
        return Opened::Other;
    }
    match invitation(text) {
        Ok(invitation) => Opened::Invitation(invitation),
        Err(_) => Opened::Broken,
    }
}

/// Reads a code or a link as somebody typed it, and gives it back in one form.
pub fn invitation(text: &str) -> Result<String> {
    let short = text
        .char_indices()
        .nth(LONGEST)
        .map_or(text, |(end, _)| &text[..end]);
    read_invitation(short.trim()).map(|invitation| invitation.link())
}

/// A page an add-on names, if it may be opened outside: `https`, a plain name of a computer, and nothing which hides where it
/// goes. The player sees the whole address before it is opened.
pub fn page(address: &str) -> Option<&str> {
    let address = address.trim();
    let rest = address.strip_prefix("https://")?;
    // no spaces, no control characters and no letters which look like others
    if address.len() > LONGEST || !address.bytes().all(|byte| byte.is_ascii_graphic()) {
        return None;
    }
    if address.contains(['"', '\'', '<', '>', '\\', '^', '`', '{', '|', '}']) {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?;
    // `https://known.pl@elsewhere.pl` goes elsewhere, and a port or a number isn't what a page of an add-on has
    let labels: Vec<&str> = host.split('.').collect();
    let plain = |label: &&str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    let named = labels.last()?.bytes().all(|byte| byte.is_ascii_alphabetic());
    (labels.len() >= 2 && named && labels.iter().all(plain)).then_some(address)
}

/// The computer a page is on, for the question.
pub fn host(address: &str) -> &str {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link() -> String {
        format!("ruszyna://join/{}?at=192.0.2.1:7000", "01".repeat(32))
    }

    #[test]
    fn our_links_are_known() {
        assert!(matches!(opened(&link()), Opened::Invitation(_)));
        assert!(matches!(
            opened(&format!("  {}\n", link())),
            Opened::Invitation(_)
        ));
        assert_eq!(opened("ruszyna://nothing"), Opened::Broken);
        assert_eq!(opened("RUSZYNA://run?program=x"), Opened::Broken);
        for other in ["", "https://example.org", "C:\\a.zip", "ruszyna", "file:///c:/x"] {
            assert_eq!(opened(other), Opened::Other, "{other}");
        }
    }

    #[test]
    fn links_in_a_command_line_are_known_however_broken() {
        for link in [
            &*link(),
            "ruszyna:x",
            "RuSzyna:",
            " \"ruszyna://x",
            "discord-1586833552237002976://",
            "Discord-1:x",
        ] {
            assert!(is_link(link), "{link}");
        }
        for other in [
            "",
            "ruszyna",
            "--program",
            "C:\\ruszyna:x",
            "discord:x",
            "discord-a:x",
            "discórd-1:",
            "https://ruszyna:1",
        ] {
            assert!(!is_link(other), "{other}");
        }
    }

    #[test]
    fn only_plain_pages_open() {
        for good in [
            "https://example.org",
            "https://www.example.org/a-b/c.html?x=1#y",
            " https://a.pl/ ",
        ] {
            assert_eq!(page(good), Some(good.trim()), "{good}");
        }
        for bad in [
            "",
            "http://example.org",
            "HTTPS://example.org",
            "javascript:alert(1)",
            "file:///c:/windows",
            "https://",
            "https://localhost",
            "https://example.org@evil.example",
            "https://192.0.2.1/x",
            "https://example.org:8080",
            "https://exаmple.org",
            "https://example.org/a b",
            "https://example.org/\"x",
            "https://-a.pl",
            "https://a..pl",
            "ruszyna://join/x",
            "\\\\server\\share",
        ] {
            assert_eq!(page(bad), None, "{bad}");
        }
        assert_eq!(host("https://a.pl/b?c"), "a.pl");
    }

    proptest::proptest! {
        #[test]
        fn any_text_can_be_looked_at(text in "(ruszyna://|https://|join/)?.{0,80}") {
            opened(&text);
            is_link(&text);
            if let Some(page) = page(&text) {
                proptest::prop_assert!(page.starts_with("https://"));
                proptest::prop_assert!(!host(page).contains('@'));
            }
        }

        #[test]
        fn a_read_invitation_reads_the_same_again(tail in "[0-9A-Za-z?=:./-]{0,90}") {
            if let Ok(first) = invitation(&format!("ruszyna://join/{tail}")) {
                proptest::prop_assert_eq!(invitation(&first).ok(), Some(first));
            }
        }
    }
}
