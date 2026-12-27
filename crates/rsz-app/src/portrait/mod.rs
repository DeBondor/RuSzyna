// SPDX-License-Identifier: MPL-2.0
//! Side views of the vehicles for the launcher, drawn without a window: `ruszyna-game --portraits`.
//!
//! The launcher writes what it wants into the standard input, one wish on a line as JSON, and gets one line for each in the standard
//! output: see [`rsz_launcher_core::portraits`]. The pictures are exact elevations, all in one scale and with the rail on one line, so that
//! put side by side they are a train. The program ends when the input does.
//!
//! [`sitter`] is the vehicle, [`studio`] the camera and the light, [`matte`] takes the background away and
//! [`panes`] darkens the windows one sees through.

mod artist;
mod density;
mod matte;
mod panes;
mod sitter;
mod studio;

use std::io::{BufRead, Read, Write};
use std::path::PathBuf;

use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::GameArgs;
use rsz_launcher_core::portraits::{FromPainter, Painted, Portrait, ToPainter, Wish, kept};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::text::Message;
use rsz_vfs::Vfs;

pub use artist::{Artist, Drawn};

use crate::content::files::{mount, own_world};
use crate::text::{say, say_with};

/// The longest line which is read, bytes.
const LONGEST_LINE: u64 = 64 << 10;

/// Answers wishes until there are no more. `paint` draws.
fn serve(
    mut input: impl BufRead,
    mut output: impl Write,
    mut paint: impl FnMut(Wish) -> Result<Portrait, Message>,
) -> std::io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        let read = input.by_ref().take(LONGEST_LINE).read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok(());
        }
        let is_whole = line.ends_with(b"\n") || (read as u64) < LONGEST_LINE;
        if !is_whole {
            skip_line(&mut input)?;
        }
        if line.trim_ascii().is_empty() {
            continue;
        }
        let answer = if is_whole {
            answer(&line, &mut paint)
        } else {
            fault(0, say("portrait.long_line"))
        };
        let mut text = serde_json::to_vec(&answer)?;
        text.push(b'\n');
        output.write_all(&text)?;
        output.flush()?;
    }
}

fn skip_line(input: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let some = input.fill_buf()?;
        if some.is_empty() {
            return Ok(());
        }
        let end = some.iter().position(|byte| *byte == b'\n');
        let count = end.map_or(some.len(), |end| end + 1);
        input.consume(count);
        if end.is_some() {
            return Ok(());
        }
    }
}

fn fault(id: u64, message: Message) -> FromPainter {
    FromPainter {
        id,
        what: Painted::Fault(message),
    }
}

fn answer(line: &[u8], paint: &mut impl FnMut(Wish) -> Result<Portrait, Message>) -> FromPainter {
    let asked: ToPainter = match serde_json::from_slice(line) {
        Ok(asked) => asked,
        Err(error) => {
            /// The number alone, for a wish which is wrong in something else.
            #[derive(serde::Deserialize)]
            struct Numbered {
                id: u64,
            }
            let id = serde_json::from_slice(line).map_or(0, |known: Numbered| known.id);
            return fault(
                id,
                say_with("portrait.bad_line", &[("reason", &error.to_string())]),
            );
        }
    };
    let painted = asked
        .wish
        .checked()
        .map_err(|failure| failure.message)
        .and_then(paint);
    match painted {
        Ok(portrait) => FromPainter {
            id: asked.id,
            what: Painted::Portrait(portrait),
        },
        Err(message) => fault(asked.id, message),
    }
}

/// The files as the game has them: with the add-ons, and without those for which the player asked for a start without them.
fn files_of(args: &GameArgs, folders: &Folders) -> Result<Vfs, Message> {
    let game: PathBuf = (args.game.clone().or_else(own_world)).ok_or_else(|| say("fault.no_world"))?;
    let addons = args.safe_mode.unwrap_or_default() < SafeMode::WithoutAddons;
    mount(&game, None, Some(folders), addons)
}

/// Draws for whoever writes into the standard input. What can't be drawn is answered; an error is what ends the program early.
pub fn run(args: &GameArgs, folders: Option<&Folders>) -> Result<(), Message> {
    let folders = folders.ok_or_else(|| say("portrait.no_folder"))?;
    let files = files_of(args, folders)?;
    // the card is only taken once something has to be drawn
    let mut artist = None;
    let paint = |wish: Wish| {
        let begun = std::time::Instant::now();
        let artist = match &mut artist {
            Some(artist) => artist,
            empty => empty.insert(Artist::new(files.clone())?),
        };
        let done = artist.portrait(&folders.cache, &wish);
        let took = begun.elapsed().as_millis();
        tracing::info!("{}/{} in {took} ms", wish.folder, wish.model);
        done
    };
    let served = serve(std::io::stdin().lock(), std::io::stdout().lock(), paint);
    // now nobody waits for it
    let gone = kept::prune(&folders.cache, kept::FOLDER, kept::LIMITS);
    if gone > 0 {
        tracing::info!("{gone} files of old pictures are deleted");
    }
    served.map_err(|error| say_with("portrait.no_line", &[("reason", &error.to_string())]))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn talk(input: &[u8]) -> Vec<FromPainter> {
        let mut output = Vec::new();
        let paint = |wish: Wish| {
            if wish.model == "none" {
                return Err(say_with("portrait.no_vehicle", &[("vehicle", &wish.model)]));
            }
            Ok(Portrait {
                file: format!("{}.png", wish.model).into(),
                rail: wish.rail(),
                ..Portrait::default()
            })
        };
        serve(input, &mut output, paint).expect("memory can be written");
        let lines = output
            .split(|byte| *byte == b'\n')
            .filter(|line| !line.is_empty());
        lines
            .map(|line| serde_json::from_slice(line).expect("an answer"))
            .collect()
    }

    fn key(answer: &FromPainter) -> &str {
        match &answer.what {
            Painted::Portrait(_) => "",
            Painted::Fault(message) => &message.key,
        }
    }

    #[test]
    fn each_line_has_an_answer() {
        let input = concat!(
            r#"{"id":1,"folder":"testowo","model":"TEK4"}"#,
            "\r\n\n",
            r#"{"id":2,"folder":"testowo","model":"none"}"#,
            "\n",
            r#"{"id":3,"folder":"../testowo","model":"tek4"}"#,
            "\n",
            r#"{"id":4,"folder":"testowo"}"#,
            "\n",
            "nonsense\n",
            r#"{"id":5,"folder":"testowo","model":"tek4","scale":20}"#,
        );
        let answers = talk(input.as_bytes());
        let found: Vec<_> = answers.iter().map(|answer| (answer.id, key(answer))).collect();
        let expected = [
            (1, ""),
            (2, "portrait.no_vehicle"),
            // a text of the launcher, so not written as one of the game
            (3, concat!("portrait.", "bad_wish")),
            (4, "portrait.bad_line"),
            (0, "portrait.bad_line"),
            (5, ""),
        ];
        assert_eq!(found, expected);
        let Painted::Portrait(first) = &answers[0].what else {
            panic!("the first one is drawn")
        };
        assert_eq!((first.file.to_str(), first.rail), (Some("tek4.png"), 8));
    }

    #[test]
    fn a_line_without_an_end_is_left_out() {
        let mut input = vec![b'x'; LONGEST_LINE as usize * 3];
        input.extend_from_slice(b"\n{\"id\":7,\"folder\":\"a\",\"model\":\"b\"}\n");
        let answers = talk(&input);
        let found: Vec<_> = answers.iter().map(|answer| (answer.id, key(answer))).collect();
        assert_eq!(found, [(0, "portrait.long_line"), (7, "")]);
    }

    proptest! {
        #[test]
        fn garbage_is_answered(input in proptest::collection::vec(any::<u8>(), 0..400)) {
            let lines = input.split(|byte| *byte == b'\n').filter(|line| !line.trim_ascii().is_empty());
            prop_assert_eq!(talk(&input).len(), lines.count());
        }
    }
}
