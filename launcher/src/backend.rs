// SPDX-License-Identifier: MPL-2.0
//! Who does the work behind the window: the launcher itself, or invented data.

use std::sync::atomic::{AtomicBool, Ordering};

use rsz_launcher_core::launcher::{
    Asker, Cancel, Event, Launcher, Options, RecordRequest, RecordResponse, Request, Response,
};
use rsz_launcher_core::text::{Language, Message, Result};

use crate::memory::{FILE, LIMIT, Memory};

/// Does what the window asks. The calls take as long as the work does, so they are made in the background.
pub trait Backend: Send + Sync {
    /// Does it, tells how it goes, and stops when `cancel` says so.
    fn handle(&self, request: Request, cancel: &Cancel, tell: &(dyn Fn(Event) + Sync)) -> Result<Response>;

    /// The same for what is kept of drives and of crashes.
    fn records(
        &self,
        request: RecordRequest,
        cancel: &Cancel,
        tell: &(dyn Fn(Event) + Sync),
    ) -> Result<RecordResponse>;

    /// The language of the player, for the first picture of the window.
    fn language(&self) -> Language;

    /// What the window remembered.
    fn memory(&self) -> Memory;

    /// Remembers it. That it can't be written is no reason to disturb anybody: the window looks the next time as it did.
    fn remember(&self, memory: &Memory);
}

/// The launcher itself, with the files of the player.
pub struct Real(Launcher, AtomicBool);

impl Real {
    /// Opens the folders of the player.
    pub fn open(options: Options) -> Result<Self> {
        Launcher::open(options).map(|launcher| Self(launcher, AtomicBool::new(false)))
    }

    /// What does the work.
    pub fn launcher(&self) -> &Launcher {
        &self.0
    }
}

impl Backend for Real {
    fn handle(&self, request: Request, cancel: &Cancel, tell: &(dyn Fn(Event) + Sync)) -> Result<Response> {
        let all_goes = matches!(request, Request::RemoveProgram { player_files: true });
        let answer = self.0.handle(request, Asker::new(cancel, tell));
        if all_goes && answer.is_ok() {
            self.1.store(true, Ordering::Relaxed);
        }
        answer
    }

    fn records(
        &self,
        request: RecordRequest,
        cancel: &Cancel,
        tell: &(dyn Fn(Event) + Sync),
    ) -> Result<RecordResponse> {
        self.0.records(request, Asker::new(cancel, tell))
    }

    fn language(&self) -> Language {
        self.0.language()
    }

    fn memory(&self) -> Memory {
        let read = self.0.folders().settings.read(FILE, LIMIT);
        let text = read.ok().and_then(|bytes| String::from_utf8(bytes).ok());
        text.map(|text| Memory::read(&text)).unwrap_or_default()
    }

    fn remember(&self, memory: &Memory) {
        // the player's files are deleted: writing one would bring their folder back
        if self.1.load(Ordering::Relaxed) {
            return;
        }
        let _not_worth_a_word = self.0.folders().settings.write(FILE, memory.write().as_bytes());
    }
}

/// Stands in for a launcher which couldn't be opened, and tells why, so that the window can say it.
pub struct Unopened {
    why: Message,
    language: Language,
}

impl Unopened {
    /// With the reason.
    pub fn new(why: Message, language: Language) -> Self {
        Self { why, language }
    }
}

impl Backend for Unopened {
    fn handle(&self, _: Request, _: &Cancel, _: &(dyn Fn(Event) + Sync)) -> Result<Response> {
        Err(self.why.clone().into())
    }

    fn records(&self, _: RecordRequest, _: &Cancel, _: &(dyn Fn(Event) + Sync)) -> Result<RecordResponse> {
        Err(self.why.clone().into())
    }

    fn language(&self) -> Language {
        self.language
    }

    fn memory(&self) -> Memory {
        Memory::default()
    }

    fn remember(&self, _: &Memory) {}
}

/// What is said of an answer to something else, which only a fault of ours can bring.
pub fn wrong_answer() -> Message {
    Message {
        key: "launcher.wrong_answer".to_owned(),
        pl: "Launcher odpowiedział na inne pytanie. To błąd programu.".to_owned(),
        en: "The launcher answered another question. This is a fault of the program.".to_owned(),
    }
}

/// Takes the data out of the answer which was expected: `answer!(result, Response::Sceneries(rows) => rows)`.
#[macro_export]
macro_rules! answer {
    ($result:expr, $pattern:pat => $value:expr) => {
        match $result {
            Ok($pattern) => Ok($value),
            Ok(_) => Err($crate::backend::wrong_answer()),
            Err(failure) => Err(failure.message),
        }
    };
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::text::Failure;

    use super::*;

    #[test]
    fn an_answer_is_taken_apart() {
        let good: Result<Response> = Ok(Response::Report("x".to_owned()));
        assert_eq!(answer!(good, Response::Report(text) => text), Ok("x".to_owned()));
        let other: Result<Response> = Ok(Response::CommandLine(Vec::new()));
        assert_eq!(
            answer!(other, Response::Report(text) => text),
            Err(wrong_answer())
        );
        let bad: Result<Response> = Err(Failure {
            message: Message::plain("no"),
        });
        assert_eq!(
            answer!(bad, Response::Report(text) => text),
            Err(Message::plain("no"))
        );
    }

    #[test]
    fn the_real_one_remembers() {
        let home = tempfile::tempdir().unwrap();
        let real = Real::open(Options {
            home: Some(home.path().join("player")),
            system_language: Some("en".to_owned()),
            ..Options::default()
        })
        .unwrap();
        assert_eq!(real.memory(), Memory::default());
        assert_eq!(real.language(), Language::English);
        let mut memory = Memory::default();
        memory.lessons.insert("signals".to_owned());
        real.remember(&memory);
        assert_eq!(real.memory(), memory);
    }
}
