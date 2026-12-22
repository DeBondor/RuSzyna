// SPDX-License-Identifier: MPL-2.0
//! The code of a session, which one player reads to another over the telephone, and the invitation as a link.
//!
//! A code is 55 bits of a slow hash of the host's public key, and a check character. Two things follow from it: the name of
//! the place where the host leaves its public key and its relay (`SessionCode::rendezvous_seed()`), and whether the key found
//! there is the right one (`SessionCode::belongs_to()`). So the code is worth nothing after the session, holds no address,
//! and somebody who has it can't pose as the host without a second key of the same fingerprint.

use crate::text::{Language, Sentence};
use argon2::{Algorithm, Argon2, Params, Version};
use std::fmt;
use std::net::SocketAddr;

/// Digits and letters without I, L, O and U, which are taken for others (Crockford's base 32).
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
/// The characters of a code, the last one checks the others.
pub const CODE_LENGTH: usize = 12;
/// What a code may begin with in a chat. There is no U in a code, so it can't be a part of one.
const PREFIX: &str = "RUSZYNA";
const LINK: &str = "ruszyna://join/";
/// The most addresses in a link.
const MAX_ADDRESSES: usize = 8;

/// The code of a session: `7Q4K-2M9X-HD3P`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionCode([u8; CODE_LENGTH]);

/// Why a text isn't a code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CodeError {
    #[error("a code never contains the character {0:?}")]
    Character(char),
    #[error("a code has {CODE_LENGTH} characters, not {0}")]
    Length(usize),
    #[error("the check character doesn't fit the others")]
    Check,
}

impl CodeError {
    /// What to say to the player.
    pub fn sentence(&self) -> Sentence {
        match self {
            CodeError::Character(letter) => Sentence::new("net.code.character").with("character", letter),
            CodeError::Length(found) => Sentence::new("net.code.length")
                .with("expected", CODE_LENGTH)
                .with("found", found),
            CodeError::Check => Sentence::new("net.code.check"),
        }
    }
}

/// The product in the field of 32 elements (x^5 + x^2 + 1).
fn times(mut a: u8, mut b: u8) -> u8 {
    let mut result = 0;
    while b != 0 {
        if b & 1 != 0 {
            result ^= a;
        }
        a <<= 1;
        if a & 32 != 0 {
            a ^= 0b10_0101;
        }
        b >>= 1;
    }
    result
}

/// Zero for a code without a mistake. Every place has a weight of its own, so any one wrong character and any two which
/// have changed places are noticed.
fn check_sum(values: &[u8]) -> u8 {
    let mut weight = 1;
    values.iter().fold(0, |sum, value| {
        let sum = sum ^ times(*value, weight);
        weight = times(weight, 2);
        sum
    })
}

/// A hash which is slow on purpose: a code is short, and whoever sees the name of the place it leads to could try them all.
fn slow_hash(secret: &[u8], salt: &[u8]) -> [u8; 32] {
    let mut result = [0; 32];
    let parameters = Params::new(64 * 1024, 3, 1, Some(32)).expect("the numbers are in range");
    Argon2::new(Algorithm::Argon2id, Version::V0x13, parameters)
        .hash_password_into(secret, salt, &mut result)
        .expect("the lengths are in range");
    result
}

impl SessionCode {
    /// The code of the host with this public key. Takes some tenths of a second.
    pub fn of_host(public_key: &[u8; 32]) -> Self {
        let hash = slow_hash(public_key, b"ruszyna session code 1");
        let mut bits = u64::from_be_bytes(hash[..8].try_into().expect("eight bytes"));
        let mut values = [0; CODE_LENGTH];
        for value in &mut values[..CODE_LENGTH - 1] {
            *value = (bits >> 59) as u8;
            bits <<= 5;
        }
        // one of the 32 makes the sum zero: the weight of the last place isn't zero
        for check in 0..32 {
            values[CODE_LENGTH - 1] = check;
            if check_sum(&values) == 0 {
                break;
            }
        }
        Self(values)
    }

    /// Whether this is the code of the host with this public key. Takes some tenths of a second.
    pub fn belongs_to(&self, public_key: &[u8; 32]) -> bool {
        Self::of_host(public_key) == *self
    }

    /// The seed of the key pair by which the host leaves its address, and the others find it. Takes some tenths of a second.
    pub fn rendezvous_seed(&self) -> [u8; 32] {
        slow_hash(&self.0, b"ruszyna rendezvous 1")
    }

    /// Reads a code as people write it: small letters, spaces, dashes, O for 0, I and L for 1.
    pub fn parse(text: &str) -> Result<Self, CodeError> {
        let text = text.trim();
        let text = match text.get(..PREFIX.len()) {
            Some(start) if start.eq_ignore_ascii_case(PREFIX) => &text[PREFIX.len()..],
            _ => text,
        };
        let mut values = [0; CODE_LENGTH];
        let mut count = 0;
        for letter in text.chars() {
            if letter.is_whitespace() || matches!(letter, '-' | '.' | ',' | '_' | '\u{2010}'..='\u{2015}') {
                continue;
            }
            let read = match letter.to_ascii_uppercase() {
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let value = ALPHABET
                .iter()
                .position(|known| char::from(*known) == read)
                .ok_or(CodeError::Character(letter))?;
            if let Some(place) = values.get_mut(count) {
                *place = value as u8;
            }
            count += 1;
        }
        if count != CODE_LENGTH {
            return Err(CodeError::Length(count));
        }
        if check_sum(&values) != 0 {
            return Err(CodeError::Check);
        }
        Ok(Self(values))
    }

    /// The code as it's read aloud, a word for each character: `siedem, Quebec, cztery, Karol; ...`.
    pub fn spell(&self, language: Language) -> String {
        const POLISH: [&str; 32] = [
            "zero",
            "jeden",
            "dwa",
            "trzy",
            "cztery",
            "pięć",
            "sześć",
            "siedem",
            "osiem",
            "dziewięć",
            "Adam",
            "Barbara",
            "Celina",
            "Dorota",
            "Ewa",
            "Franciszek",
            "Genowefa",
            "Henryk",
            "Jadwiga",
            "Karol",
            "Maria",
            "Natalia",
            "Paweł",
            "Quebec",
            "Roman",
            "Stanisław",
            "Teresa",
            "Violetta",
            "Wanda",
            "Xantypa",
            "Ypsylon",
            "Zygmunt",
        ];
        const ENGLISH: [&str; 32] = [
            "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "Alfa", "Bravo",
            "Charlie", "Delta", "Echo", "Foxtrot", "Golf", "Hotel", "Juliett", "Kilo", "Mike", "November",
            "Papa", "Quebec", "Romeo", "Sierra", "Tango", "Victor", "Whiskey", "X-ray", "Yankee", "Zulu",
        ];
        let words = match language {
            Language::Polish => POLISH,
            Language::English => ENGLISH,
        };
        self.0
            .chunks(4)
            .map(|group| {
                let group: Vec<_> = group.iter().map(|value| words[usize::from(*value)]).collect();
                group.join(", ")
            })
            .collect::<Vec<_>>()
            .join("; ")
    }
}

impl fmt::Display for SessionCode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (place, value) in self.0.iter().enumerate() {
            if place > 0 && place % 4 == 0 {
                f.write_str("-")?;
            }
            write!(f, "{}", char::from(ALPHABET[usize::from(*value)]))?;
        }
        Ok(())
    }
}

/// A code is a secret of the session: it never gets into a log by `{:?}`.
impl fmt::Debug for SessionCode {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("SessionCode(..)")
    }
}

/// Where to join.
#[derive(Clone, PartialEq, Eq)]
pub enum Invitation {
    /// By the code: the host is looked up through the internet.
    Code(SessionCode),
    /// By the public key and the addresses of the host, without asking anybody: a local network, or a server with a port of its own.
    Direct {
        host: [u8; 32],
        addresses: Vec<SocketAddr>,
    },
}

/// Why a text doesn't lead to a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvitationError {
    #[error(transparent)]
    Code(#[from] CodeError),
    #[error("not a link to a session")]
    Link,
}

impl InvitationError {
    /// What to say to the player.
    pub fn sentence(&self) -> Sentence {
        match self {
            InvitationError::Code(error) => error.sentence(),
            InvitationError::Link => Sentence::new("net.link.wrong"),
        }
    }
}

impl Invitation {
    /// Reads a code or a link.
    pub fn parse(text: &str) -> Result<Self, InvitationError> {
        let text = text.trim();
        let Some(rest) = text
            .get(..LINK.len())
            .filter(|start| start.eq_ignore_ascii_case(LINK))
            .map(|_| &text[LINK.len()..])
        else {
            return Ok(Self::Code(SessionCode::parse(text)?));
        };
        let (place, query) = rest.split_once('?').unwrap_or((rest, ""));
        let place = place.trim_end_matches('/');
        if place.len() != 64 {
            return Ok(Self::Code(SessionCode::parse(place)?));
        }
        let mut host = [0; 32];
        for (byte, digits) in host.iter_mut().zip(place.as_bytes().chunks(2)) {
            let digit = |letter: u8| char::from(letter).to_digit(16).ok_or(InvitationError::Link);
            *byte = (digit(digits[0])? * 16 + digit(digits[1])?) as u8;
        }
        let mut addresses = Vec::new();
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            // what a later version adds is left out
            if let Some(address) = pair.strip_prefix("at=") {
                addresses.push(address.parse().map_err(|_| InvitationError::Link)?);
            }
        }
        if addresses.is_empty() || addresses.len() > MAX_ADDRESSES {
            return Err(InvitationError::Link);
        }
        Ok(Self::Direct { host, addresses })
    }

    /// The link which `parse()` reads.
    pub fn link(&self) -> String {
        match self {
            Invitation::Code(code) => format!("{LINK}{code}"),
            Invitation::Direct { host, addresses } => {
                let mut link = LINK.to_owned();
                link.extend(host.iter().map(|byte| format!("{byte:02x}")));
                for (number, address) in addresses.iter().take(MAX_ADDRESSES).enumerate() {
                    link.push_str(if number == 0 { "?at=" } else { "&at=" });
                    link.push_str(&address.to_string());
                }
                link
            }
        }
    }
}

/// Neither codes nor addresses belong in a log.
impl fmt::Debug for Invitation {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Invitation::Code(_) => "Invitation::Code(..)",
            Invitation::Direct { .. } => "Invitation::Direct(..)",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn code_of(first: [u8; 11]) -> SessionCode {
        let mut values = [0; 12];
        values[..11].copy_from_slice(&first);
        for check in 0..32 {
            values[11] = check;
            if check_sum(&values) == 0 {
                return SessionCode(values);
            }
        }
        unreachable!("there is a check character for every code");
    }

    #[test]
    fn a_code_belongs_to_one_host() {
        let code = SessionCode::of_host(&[7; 32]);
        assert_eq!(SessionCode::parse(&code.to_string()), Ok(code));
        assert!(code.belongs_to(&[7; 32]));
        assert!(!code.belongs_to(&[8; 32]));
        assert_eq!(code.rendezvous_seed(), code.rendezvous_seed());
        assert_ne!(
            code.rendezvous_seed(),
            SessionCode::of_host(&[8; 32]).rendezvous_seed()
        );
        assert_eq!(code.to_string().len(), 14);
        assert!(!format!("{code:?}").contains(&code.to_string()));
    }

    #[test]
    fn a_code_is_read_as_people_write_it() {
        let code = code_of([1, 0, 1, 10, 0, 31, 5, 6, 7, 20, 1]);
        let written = code.to_string();
        assert!(written.starts_with("101A-0Z56-7M1"), "{written}");
        let sloppy = format!(
            "  ruszyna-{}",
            written
                .to_lowercase()
                .replace('1', "l")
                .replace('0', "o")
                .replace('-', " ")
        );
        assert_eq!(SessionCode::parse(&sloppy), Ok(code));
        assert_eq!(SessionCode::parse("ABCU"), Err(CodeError::Character('U')));
        assert_eq!(SessionCode::parse("ABC"), Err(CodeError::Length(3)));
        assert_eq!(
            SessionCode::parse(&"7".repeat(1000)),
            Err(CodeError::Length(1000))
        );
        assert!(
            code.spell(Language::Polish)
                .starts_with("jeden, zero, jeden, Adam; zero, Zygmunt, ")
        );
        assert!(code.spell(Language::English).contains("Zulu"));
    }

    #[test]
    fn a_link_leads_to_a_code_or_to_an_address() {
        let code = Invitation::Code(code_of([3; 11]));
        assert_eq!(Invitation::parse(&code.link()), Ok(code));
        let direct = Invitation::Direct {
            host: [0xab; 32],
            addresses: vec!["127.0.0.1:7420".parse().unwrap(), "[::1]:7421".parse().unwrap()],
        };
        assert_eq!(Invitation::parse(&direct.link()), Ok(direct.clone()));
        assert!(!format!("{direct:?}").contains("127"));
        let many = "&at=1.2.3.4:5".repeat(20);
        assert_eq!(
            Invitation::parse(&(direct.link() + &many)),
            Err(InvitationError::Link)
        );
        assert_eq!(
            Invitation::parse(&format!("{LINK}{}", "é".repeat(32))),
            Err(InvitationError::Link)
        );
    }

    proptest! {
        #[test]
        fn every_simple_mistake_is_noticed(first in proptest::array::uniform11(0_u8..32), place in 0_usize..12, other in 0_u8..32, with in 0_usize..12) {
            let code = code_of(first);
            let mut wrong = code;
            wrong.0[place] = other;
            prop_assert_eq!(check_sum(&wrong.0) == 0, wrong == code);
            let mut swapped = code;
            swapped.0.swap(place, with);
            prop_assert_eq!(check_sum(&swapped.0) == 0, swapped == code);
        }

        #[test]
        fn no_text_is_too_strange(text in ".*") {
            let _ = Invitation::parse(&text);
            let _ = Invitation::parse(&format!("{LINK}{text}"));
        }
    }
}
