// SPDX-License-Identifier: MPL-2.0
//! The clipboard of the system: a code to give to others goes there, and what was copied elsewhere comes from there.

/// More than this isn't for a line of the game, bytes.
const MOST: usize = 4096;

/// The clipboard, opened when it is needed for the first time. On some systems what was copied is there only as long as this lives.
#[derive(Default)]
pub struct Clipboard {
    open: Option<arboard::Clipboard>,
}

impl Clipboard {
    fn open(&mut self) -> Result<&mut arboard::Clipboard, arboard::Error> {
        let open = match self.open.take() {
            Some(open) => open,
            None => arboard::Clipboard::new()?,
        };
        Ok(self.open.insert(open))
    }

    /// Puts words there. False when the system didn't let us.
    pub fn put(&mut self, words: &str) -> bool {
        match self.open().and_then(|open| open.set_text(words)) {
            Ok(()) => true,
            Err(failure) => {
                tracing::warn!("nothing can be copied: {failure}");
                false
            }
        }
    }

    /// The words which are there, as one line. Nothing when it holds no words.
    pub fn line(&mut self) -> Option<String> {
        let words = self.open().and_then(arboard::Clipboard::get_text).ok()?;
        one_line(&words)
    }
}

/// Words copied from anywhere, as they can stand in a line: without breaks and what else isn't a letter.
fn one_line(words: &str) -> Option<String> {
    let mut line = String::new();
    for letter in words.trim().chars() {
        let letter = if letter.is_control() { ' ' } else { letter };
        if line.len() + letter.len_utf8() > MOST {
            break;
        }
        if letter != ' ' || !line.ends_with(' ') {
            line.push(letter);
        }
    }
    (!line.is_empty()).then_some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_copied_becomes_one_line() {
        assert_eq!(one_line("  ABCD-EFGH\r\n").as_deref(), Some("ABCD-EFGH"));
        assert_eq!(one_line("jeden\r\ndwa\ttrzy").as_deref(), Some("jeden dwa trzy"));
        assert_eq!(one_line(" \n "), None);
        assert!(one_line(&"ż".repeat(100_000)).is_some_and(|line| line.len() <= MOST));
    }
}
