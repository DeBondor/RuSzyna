// SPDX-License-Identifier: MPL-2.0
//! The messages of the line: what it is and how long, four bytes each with the least first, and then JSON.
//! After <https://docs.discord.com/developers/topics/rpc>.

use thiserror::Error;

/// The longest message which is read. Those of Discord have a few kilobytes at most.
pub const LONGEST: usize = 64 * 1024;
const HEAD: usize = 8;

/// What a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first word, with the number of the application.
    Handshake,
    /// A command, an answer or an event.
    Frame,
    /// The end of the line, with the reason.
    Close,
    /// Is somebody there?
    Ping,
    /// Yes.
    Pong,
}

impl Kind {
    const ALL: [Self; 5] = [Self::Handshake, Self::Frame, Self::Close, Self::Ping, Self::Pong];

    fn number(self) -> u32 {
        match self {
            Self::Handshake => 0,
            Self::Frame => 1,
            Self::Close => 2,
            Self::Ping => 3,
            Self::Pong => 4,
        }
    }
}

/// Why what came can't be a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
pub enum Fault {
    /// Its first number means nothing.
    #[error("a message of the kind {0}, where 0 to 4 are known")]
    Kind(u32),
    /// It would be too long.
    #[error("a message of {0} bytes, where {LONGEST} is the most")]
    Length(u32),
    /// It isn't text.
    #[error("a message which is no UTF-8")]
    Text,
}

/// A message as it goes over the line.
pub fn written(kind: Kind, text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(HEAD + text.len());
    bytes.extend(kind.number().to_le_bytes());
    bytes.extend(u32::try_from(text.len()).unwrap_or(u32::MAX).to_le_bytes());
    bytes.extend(text.as_bytes());
    bytes
}

/// Puts messages together from the pieces which come.
#[derive(Debug, Default)]
pub struct Reader {
    held: Vec<u8>,
}

impl Reader {
    /// Another piece came.
    pub fn take(&mut self, piece: &[u8]) {
        self.held.extend_from_slice(piece);
    }

    /// The next whole message, if it is there. After a fault nothing more can be read from this line.
    pub fn read(&mut self) -> Result<Option<(Kind, String)>, Fault> {
        let number = |at: usize| {
            let bytes = self.held.get(at..at + 4)?;
            Some(u32::from_le_bytes(bytes.try_into().ok()?))
        };
        let (Some(kind), Some(length)) = (number(0), number(4)) else {
            return Ok(None);
        };
        let kind = Kind::ALL
            .into_iter()
            .find(|known| known.number() == kind)
            .ok_or(Fault::Kind(kind))?;
        let long = usize::try_from(length)
            .ok()
            .filter(|long| *long <= LONGEST)
            .ok_or(Fault::Length(length))?;
        let Some(text) = self.held.get(HEAD..HEAD + long) else {
            return Ok(None);
        };
        let text = std::str::from_utf8(text).map_err(|_| Fault::Text)?.to_owned();
        self.held.drain(..HEAD + long);
        Ok(Some((kind, text)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_has_the_form_of_the_documentation() {
        let bytes = written(Kind::Handshake, r#"{"v":1,"client_id":"123456789012345678"}"#);
        assert_eq!(bytes.get(..8), Some(&[0, 0, 0, 0, 40, 0, 0, 0][..]));
        assert_eq!(bytes.len(), 48);
    }

    #[test]
    fn messages_are_put_together_from_pieces() {
        let mut all = written(Kind::Frame, r#"{"cmd":"DISPATCH"}"#);
        all.extend(written(Kind::Ping, "ż"));
        let mut reader = Reader::default();
        let mut read = Vec::new();
        for byte in all {
            reader.take(&[byte]);
            read.extend(reader.read().expect("no fault"));
        }
        assert_eq!(
            read,
            [
                (Kind::Frame, r#"{"cmd":"DISPATCH"}"#.to_owned()),
                (Kind::Ping, "ż".to_owned())
            ]
        );
    }

    #[test]
    fn what_can_be_no_message_is_a_fault() {
        let read = |bytes: &[u8]| {
            let mut reader = Reader::default();
            reader.take(bytes);
            reader.read()
        };
        assert_eq!(read(&[9, 0, 0, 0, 0, 0, 0, 0]), Err(Fault::Kind(9)));
        // nobody makes room for four gigabytes because a number says so
        assert_eq!(
            read(&[1, 0, 0, 0, 255, 255, 255, 255]),
            Err(Fault::Length(u32::MAX))
        );
        assert_eq!(read(&[1, 0, 0, 0, 1, 0, 0, 0, 0xff]), Err(Fault::Text));
        assert_eq!(read(&[1, 0, 0, 0, 1, 0, 0, 0]), Ok(None));
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_can_be_read(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..200)) {
            let mut reader = Reader::default();
            reader.take(&bytes);
            while let Ok(Some((_, text))) = reader.read() {
                proptest::prop_assert!(text.len() <= bytes.len());
            }
        }

        #[test]
        fn what_is_written_is_read(texts in proptest::collection::vec(".{0,60}", 0..5)) {
            let mut reader = Reader::default();
            for text in &texts {
                reader.take(&written(Kind::Frame, text));
            }
            for text in texts {
                proptest::prop_assert_eq!(reader.read(), Ok(Some((Kind::Frame, text))));
            }
            proptest::prop_assert_eq!(reader.read(), Ok(None));
        }
    }
}
