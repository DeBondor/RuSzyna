// SPDX-License-Identifier: MPL-2.0
//! What the game and the process of the screens say to each other: a length in 4 bytes, then the message in `postcard`.
//!
//! The game speaks first. After an order to draw, the process asks for files and for a place for the picture, each time
//! waiting for the answer, and ends with [`Report::Drawn`] or [`Report::Failed`]. The game takes every report for
//! hostile.

use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::values::Values;

/// The longest message of the game: a large font or picture.
pub(crate) const LONGEST_ORDER: usize = 64 << 20;
/// The longest message of the process.
pub(crate) const LONGEST_REPORT: usize = 256 << 10;

/// The game to the process.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Order {
    /// Draw a picture. The renderer is made when its number is new.
    Draw {
        renderer: u32,
        /// The path of the script without its extension.
        script: String,
        values: Values,
    },
    /// These renderers aren't needed any more.
    Forget(Vec<u32>),
    /// The answer to [`Report::Read`], [`Report::Font`] and [`Report::Random`].
    Content(Result<Vec<u8>, Refusal>),
    /// The answer to [`Report::Look`].
    Kind(Option<Kind>),
    /// The answer to [`Report::List`].
    Names(Result<Vec<String>, Refusal>),
    /// The answer to [`Report::Place`]: where in the shared memory the picture goes.
    Place(Option<u64>),
}

/// The process to the game.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Report {
    /// The process is confined and the interpreter runs.
    Ready { python: String, pillow: String },
    /// It can't run.
    Unable { confined: bool, reason: String },
    /// Asks for a file.
    Read(String),
    /// Asks for a font of the system, by the name of its file.
    Font(String),
    /// Asks for so many bytes nobody can foresee.
    Random(u32),
    /// Asks what is under a path.
    Look(String),
    /// Asks what is in a folder.
    List(String),
    /// A script has written a file. There is no answer.
    Keep { path: String, content: Vec<u8> },
    /// Asks for a place for a picture of that size.
    Place { width: u32, height: u32 },
    /// The picture is in its place.
    Drawn {
        width: u32,
        height: u32,
        commands: Vec<String>,
    },
    /// There is no picture.
    Failed { loading: bool, reason: String },
    /// A line for the log.
    Log { fault: bool, text: String },
}

/// Why a file isn't given to a script.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Refusal {
    /// There is no such file or folder.
    Missing,
    /// It isn't content of the game.
    Forbidden,
    /// It is larger than any file a screen needs.
    TooLarge,
    /// The disk doesn't give it.
    Unreadable,
}

/// What is under a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    /// A file of that many bytes.
    File(u64),
    /// A folder.
    Folder,
}

/// Writes a message.
pub(crate) fn send(to: &mut impl Write, message: &impl Serialize, longest: usize) -> io::Result<()> {
    let bytes = postcard::to_extend(message, vec![0; 4]).map_err(io::Error::other)?;
    write_framed(to, bytes, longest)
}

fn write_framed(to: &mut impl Write, mut bytes: Vec<u8>, longest: usize) -> io::Result<()> {
    let length = bytes.len() - 4;
    if length > longest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the message is too long",
        ));
    }
    let head = (length as u32).to_le_bytes();
    bytes[..4].copy_from_slice(&head);
    to.write_all(&bytes)?;
    to.flush()
}

/// Reads a message; the end of the pipe is an error of the kind `UnexpectedEof`.
pub(crate) fn receive<M: DeserializeOwned>(from: &mut impl Read, longest: usize) -> io::Result<M> {
    let mut head = [0; 4];
    from.read_exact(&mut head)?;
    let length = u32::from_le_bytes(head) as usize;
    if length > longest {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("a message of {length} bytes"),
        ));
    }
    // grows with what really comes, not with what is promised
    let mut bytes = Vec::with_capacity(length.min(1 << 20));
    from.take(length as u64).read_to_end(&mut bytes)?;
    if bytes.len() != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let (message, rest) = postcard::take_from_bytes(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.to_string()))?;
    if !rest.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a message with something behind it",
        ));
    }
    Ok(message)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn messages_come_back_whole() {
        let mut values = Values::default();
        values.set("velocity", 12.5);
        values.set("touches", vec![[0.25_f32, 0.5]]);
        let orders = [
            Order::Draw {
                renderer: 7,
                script: "scripts/a".into(),
                values,
            },
            Order::Content(Err(Refusal::Forbidden)),
            Order::Content(Ok(vec![1, 2, 3])),
        ];
        let mut pipe = Vec::new();
        for order in &orders {
            send(&mut pipe, order, LONGEST_ORDER).unwrap();
        }
        let mut rest = pipe.as_slice();
        for order in &orders {
            assert_eq!(&receive::<Order>(&mut rest, LONGEST_ORDER).unwrap(), order);
        }
        assert_eq!(
            receive::<Order>(&mut rest, LONGEST_ORDER).unwrap_err().kind(),
            io::ErrorKind::UnexpectedEof
        );
    }

    #[test]
    fn a_message_which_is_too_long_is_refused_by_both_sides() {
        let report = Report::Keep {
            path: "a.txt".into(),
            content: vec![0; LONGEST_REPORT],
        };
        assert!(send(&mut Vec::new(), &report, LONGEST_REPORT).is_err());
        let mut promised = u32::MAX.to_le_bytes().to_vec();
        promised.extend([0; 16]);
        let error = receive::<Report>(&mut promised.as_slice(), LONGEST_REPORT).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    proptest! {
        #[test]
        fn garbage_is_an_error_and_never_a_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let _ = receive::<Report>(&mut bytes.as_slice(), LONGEST_REPORT);
            let mut framed = (bytes.len() as u32).to_le_bytes().to_vec();
            framed.extend(&bytes);
            let _ = receive::<Report>(&mut framed.as_slice(), LONGEST_REPORT);
        }
    }
}
