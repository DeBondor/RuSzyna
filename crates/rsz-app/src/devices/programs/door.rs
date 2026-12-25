// SPDX-License-Identifier: MPL-2.0
//! The connections: lines over TCP, or a WebSocket on the same port, told apart by their first letters.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde_json::{Value as Json, json};
use tungstenite::protocol::WebSocketConfig;
use tungstenite::{Message, WebSocket};

use super::words::{self, Ask, LONGEST, PROTOCOL, Wrong};
use super::{Board, DoorNews, Letter, PaceWish};
use crate::shell::start::BUILD;
use crate::world::Pace;

/// So many programs at a time.
const MOST_GUESTS: usize = 8;
/// A connection looks for something to read and to write so often.
const LOOK: Duration = Duration::from_millis(4);
/// And whether somebody new knocks so often.
const KNOCK: Duration = Duration::from_millis(50);
/// Within this time the first line has to come.
const FIRST: Duration = Duration::from_secs(10);
/// A wrong word is answered after this time.
const WRONG_WORD: Duration = Duration::from_millis(500);
/// The bytes kept for a program which reads slowly.
const MOST_UNSENT: usize = 4 << 20;

/// The open door. It shuts when this is dropped, and all programs are shown out.
#[derive(Debug)]
pub struct Door {
    board: Arc<Board>,
    port: u16,
    shuts: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Door {
    /// Opens it on a port of this computer; 0 for any which is free. Programs have to know the word.
    pub fn open(port: u16, word: String) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let board = Arc::new(Board::default());
        let shuts = Arc::new(AtomicBool::new(false));
        let room = Room {
            board: Arc::clone(&board),
            shuts: Arc::clone(&shuts),
            word: word.into(),
            guests: Arc::new(AtomicUsize::new(0)),
        };
        let thread = std::thread::Builder::new()
            .name("rsz-door".into())
            .spawn(move || room.receive(&listener))?;
        Ok(Self {
            board,
            port,
            shuts,
            thread: Some(thread),
        })
    }

    /// What the world and the connections leave for each other.
    pub fn board(&self) -> &Arc<Board> {
        &self.board
    }

    /// The port.
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.shuts.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            // a panic in it was written down by the hook
            let _ = thread.join();
        }
    }
}

/// What every connection has to know.
#[derive(Clone)]
struct Room {
    board: Arc<Board>,
    shuts: Arc<AtomicBool>,
    word: Arc<str>,
    guests: Arc<AtomicUsize>,
}

impl Room {
    fn is_shut(&self) -> bool {
        self.shuts.load(Ordering::Acquire)
    }

    fn receive(self, listener: &TcpListener) {
        while !self.is_shut() {
            match listener.accept() {
                Ok((stream, from)) => self.greet(stream, from),
                Err(error) if error.kind() == ErrorKind::WouldBlock => std::thread::sleep(KNOCK),
                Err(error) => {
                    tracing::debug!("a program could not come in: {error}");
                    std::thread::sleep(KNOCK);
                }
            }
        }
    }

    fn greet(&self, stream: TcpStream, from: SocketAddr) {
        if !from.ip().is_loopback() || self.guests.load(Ordering::Acquire) >= MOST_GUESTS {
            return;
        }
        self.guests.fetch_add(1, Ordering::AcqRel);
        let room = self.clone();
        let work = move || {
            let guests = Arc::clone(&room.guests);
            if let Err(error) = room.host(stream) {
                tracing::debug!("a program is gone: {error}");
            }
            guests.fetch_sub(1, Ordering::AcqRel);
        };
        if let Err(error) = std::thread::Builder::new().name("rsz-guest".into()).spawn(work) {
            self.guests.fetch_sub(1, Ordering::AcqRel);
            tracing::warn!("no thread for a program: {error}");
        }
    }

    fn host(&self, stream: TcpStream) -> io::Result<()> {
        stream.set_nodelay(true)?;
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(FIRST))?;
        stream.set_write_timeout(Some(FIRST))?;
        let mut first = [0; 4];
        let count = stream.peek(&mut first)?;
        let mut line: Box<dyn Line> = if first.get(..count).is_some_and(|start| start.starts_with(b"G")) {
            let config = WebSocketConfig::default()
                .max_message_size(Some(LONGEST))
                .max_frame_size(Some(LONGEST))
                .max_write_buffer_size(MOST_UNSENT);
            let socket = tungstenite::accept_with_config(stream, Some(config))
                .map_err(|error| io::Error::other(error.to_string()))?;
            socket.get_ref().set_nonblocking(true)?;
            Box::new(socket)
        } else {
            stream.set_nonblocking(true)?;
            Box::new(Plain {
                stream,
                came: Vec::new(),
                unsent: Vec::new(),
            })
        };
        let known = self.ask_word(&mut *line)?;
        if !known {
            return Ok(());
        }
        let (guest, lines) = self.board.enter();
        let result = self.serve(&mut *line, guest, &lines);
        self.board.leave(guest);
        result
    }

    /// The first line has to have the word. Whether it had.
    fn ask_word(&self, line: &mut dyn Line) -> io::Result<bool> {
        let start = Instant::now();
        let first = loop {
            if self.is_shut() || start.elapsed() > FIRST {
                return Ok(false);
            }
            match line.read()? {
                Some(first) => break first,
                None => std::thread::sleep(LOOK),
            }
        };
        let (id, ask) = words::read(&first);
        let (answer, known) = match ask {
            Ok(Ask::Hello { token, name }) if is_same(&token, &self.word) => {
                let name: String = name
                    .chars()
                    .filter(|letter| !letter.is_control())
                    .take(40)
                    .collect();
                self.board.tell(DoorNews::Came(name));
                let hello = json!({"game": "RuSzyna", "version": BUILD, "protocol": PROTOCOL});
                (Ok(hello), true)
            }
            _ => {
                std::thread::sleep(WRONG_WORD);
                self.board.tell(DoorNews::Refused);
                let text = "the first line has to be hello with the word from the file of the player";
                (Err(Wrong::new("who_are_you", text)), false)
            }
        };
        line.write(words::answer(&id, answer))?;
        Ok(known)
    }

    fn serve(&self, line: &mut dyn Line, guest: u64, lines: &Receiver<String>) -> io::Result<()> {
        while !self.is_shut() {
            let mut rests = true;
            while let Some(text) = line.read()? {
                rests = false;
                let (id, ask) = words::read(&text);
                if let Some(answer) = self.answer(guest, &id, ask) {
                    line.write(words::answer(&id, answer))?;
                }
            }
            loop {
                match lines.try_recv() {
                    Ok(text) => {
                        rests = false;
                        line.write(text)?;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Err(io::Error::other("it doesn't read")),
                }
            }
            line.flush()?;
            if rests {
                std::thread::sleep(LOOK);
            }
        }
        Ok(())
    }

    /// Answers what needs no world. The rest is left for it, and it answers later.
    fn answer(&self, guest: u64, id: &Json, ask: Result<Ask, Wrong>) -> Option<Result<Json, Wrong>> {
        let ask = match ask {
            Ok(ask) => ask,
            Err(wrong) => return Some(Err(wrong)),
        };
        Some(match ask {
            Ask::Ping => Ok(Json::Null),
            Ask::Hello { .. } => Err(Wrong::new("known_already", "hello comes once")),
            Ask::Commands => Ok(commands()),
            Ask::Pause { on } => {
                self.board.wish(PaceWish {
                    paused: Some(on),
                    speed: None,
                });
                Ok(Json::Null)
            }
            Ask::Speed { value } if (1.0..=Pace::FASTEST).contains(&value) => {
                self.board.wish(PaceWish {
                    paused: None,
                    speed: Some(value),
                });
                Ok(Json::Null)
            }
            Ask::Speed { .. } => {
                let text = format!("the speed of the time is 1 to {}", Pace::FASTEST);
                Err(Wrong::new("impossible", text))
            }
            _ if !self.board.is_served() => Err(Wrong::new("not_ready", "the scenery is still loading")),
            ask => {
                if self.board.post(guest, Letter::Asks(id.clone(), ask)) {
                    return None;
                }
                Err(Wrong::new("too_much", "too many questions wait for an answer"))
            }
        })
    }
}

/// Compares two words in a time which says nothing of where they differ.
fn is_same(one: &str, other: &str) -> bool {
    let pairs = one.bytes().zip(other.bytes());
    one.len() == other.len() && pairs.fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// All commands of the game with what they are called.
fn commands() -> Json {
    use rsz_input::{Command, Language, Response};
    let all = Command::ALL.iter().map(|command| {
        let info = command.info();
        json!({
            "name": info.name,
            "takes_value": info.response == Response::Value,
            "en": command.text(Language::English).name,
            "pl": command.text(Language::Polish).name,
        })
    });
    json!({"commands": all.collect::<Vec<_>>()})
}

/// A connection which gives and takes whole lines and never waits.
trait Line {
    fn read(&mut self) -> io::Result<Option<String>>;
    fn write(&mut self, line: String) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
}

struct Plain {
    stream: TcpStream,
    came: Vec<u8>,
    unsent: Vec<u8>,
}

impl Line for Plain {
    fn read(&mut self) -> io::Result<Option<String>> {
        loop {
            if let Some(end) = self.came.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.came.drain(..=end).collect();
                let line = String::from_utf8_lossy(&line).trim().to_owned();
                if line.is_empty() {
                    continue;
                }
                return Ok(Some(line));
            }
            if self.came.len() > LONGEST {
                return Err(io::Error::other("a line without an end"));
            }
            let mut bytes = [0; 4096];
            match self.stream.read(&mut bytes) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.came.extend(bytes.iter().take(count)),
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }

    fn write(&mut self, line: String) -> io::Result<()> {
        self.unsent.extend(line.into_bytes());
        self.unsent.push(b'\n');
        if self.unsent.len() > MOST_UNSENT {
            return Err(io::Error::other("it doesn't read"));
        }
        self.flush()
    }

    fn flush(&mut self) -> io::Result<()> {
        while !self.unsent.is_empty() {
            match self.stream.write(&self.unsent) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(count) => drop(self.unsent.drain(..count)),
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// That it would have to wait is no fault.
fn unless_waiting(result: tungstenite::Result<()>) -> io::Result<()> {
    match result {
        Err(tungstenite::Error::Io(error)) if error.kind() == ErrorKind::WouldBlock => Ok(()),
        Err(error) => Err(io::Error::other(error.to_string())),
        Ok(()) => Ok(()),
    }
}

impl Line for WebSocket<TcpStream> {
    fn read(&mut self) -> io::Result<Option<String>> {
        loop {
            match WebSocket::read(self) {
                Ok(Message::Text(text)) => return Ok(Some(text.as_str().to_owned())),
                Ok(Message::Close(_)) => return Err(ErrorKind::UnexpectedEof.into()),
                // pings are answered by the library
                Ok(_) => {}
                Err(tungstenite::Error::Io(error)) if error.kind() == ErrorKind::WouldBlock => {
                    return Ok(None);
                }
                Err(error) => return Err(io::Error::other(error.to_string())),
            }
        }
    }

    fn write(&mut self, line: String) -> io::Result<()> {
        unless_waiting(WebSocket::write(self, Message::text(line)))
    }

    fn flush(&mut self) -> io::Result<()> {
        unless_waiting(WebSocket::flush(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    const WORD: &str = "a word for the tests only";

    struct Guest(BufReader<TcpStream>);

    impl Guest {
        fn new(door: &Door) -> Self {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port())).expect("the door");
            stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            Self(BufReader::new(stream))
        }

        fn say(&mut self, line: &str) {
            let stream = self.0.get_mut();
            stream.write_all(line.as_bytes()).unwrap();
            stream.write_all(b"\n").unwrap();
        }

        fn hear(&mut self) -> Option<Json> {
            let mut line = String::new();
            let count = self.0.read_line(&mut line).unwrap_or(0);
            (count > 0).then(|| serde_json::from_str(&line).expect("JSON"))
        }

        fn ask(&mut self, line: &str) -> Json {
            self.say(line);
            self.hear().expect("an answer")
        }

        fn hello(&mut self) {
            let hello = json!({"do": "hello", "token": WORD, "name": "test"});
            assert_eq!(self.ask(&hello.to_string())["ok"], true);
        }
    }

    fn door() -> Door {
        Door::open(0, WORD.into()).expect("a free port")
    }

    #[test]
    fn without_the_word_nobody_comes_in() {
        let door = door();
        for first in [
            r#"{"do": "ping"}"#,
            r#"{"do": "hello", "token": "a wrong one"}"#,
            "what is this",
        ] {
            let mut guest = Guest::new(&door);
            assert_eq!(guest.ask(first)["error"], "who_are_you", "{first}");
            assert_eq!(guest.hear(), None, "and that was all");
        }
        assert_eq!(door.board().take_news(), [DoorNews::Refused]);
        assert!(door.board().take_letters().is_empty());
    }

    #[test]
    fn questions_go_to_the_world_and_answers_come_back() {
        let door = door();
        let mut guest = Guest::new(&door);
        guest.hello();
        assert_eq!(door.board().take_news(), [DoorNews::Came("test".into())]);
        assert_eq!(
            guest.ask(r#"{"id": 1, "do": "ping"}"#),
            json!({"id": 1, "ok": true})
        );
        assert_eq!(
            guest.ask(r#"{"id": 2, "do": "get", "what": "clock"}"#)["error"],
            "not_ready"
        );
        let known = guest.ask(r#"{"do": "commands"}"#);
        assert_eq!(known["commands"].as_array().map(Vec::len), Some(461));

        door.board().serve();
        guest.say(r#"{"id": 3, "do": "get", "what": "clock"}"#);
        let start = Instant::now();
        let letters = loop {
            let letters = door.board().take_letters();
            if !letters.is_empty() {
                break letters;
            }
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(LOOK);
        };
        let [(number, Letter::Asks(id, _))] = &letters[..] else {
            panic!("{letters:?}");
        };
        assert!(
            door.board()
                .send(*number, words::answer(id, Ok(json!({"clock": 5}))))
        );
        assert_eq!(guest.hear(), Some(json!({"id": 3, "ok": true, "clock": 5})));

        assert_eq!(guest.ask(r#"{"do": "pause", "on": true}"#)["ok"], true);
        assert_eq!(guest.ask(r#"{"do": "speed", "value": 5}"#)["ok"], true);
        assert_eq!(
            guest.ask(r#"{"do": "speed", "value": 500}"#)["error"],
            "impossible"
        );
        let wish = door.board().take_pace();
        assert_eq!((wish.paused, wish.speed), (Some(true), Some(5.0)));

        drop(guest);
        let start = Instant::now();
        while door.board().take_letters() != [(*number, Letter::Gone)] {
            assert!(start.elapsed().as_secs() < 10);
            std::thread::sleep(LOOK);
        }
    }

    #[test]
    fn a_web_socket_says_the_same() {
        let door = door();
        let address = format!("ws://127.0.0.1:{}/", door.port());
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port())).unwrap();
        let (mut socket, _) = tungstenite::client(address, stream).expect("a socket");
        let mut ask = |line: String| -> Json {
            socket.send(Message::text(line)).unwrap();
            let answer = socket.read().unwrap();
            serde_json::from_str(answer.to_text().unwrap()).unwrap()
        };
        let hello = json!({"do": "hello", "token": WORD});
        assert_eq!(ask(hello.to_string())["protocol"], PROTOCOL);
        assert_eq!(ask(r#"{"id": "x", "do": "ping"}"#.into())["id"], "x");
        assert_eq!(ask("{".into())["error"], "not_understood");
    }

    #[test]
    fn it_shuts_and_shows_everybody_out() {
        let door = door();
        let mut guests: Vec<Guest> = (0..MOST_GUESTS).map(|_| Guest::new(&door)).collect();
        guests.iter_mut().for_each(Guest::hello);
        // one too many
        let mut late = Guest::new(&door);
        assert_eq!(late.hear(), None);
        let port = door.port();
        drop(door);
        assert!(guests.iter_mut().all(|guest| guest.hear().is_none()));
        assert!(Door::open(port, WORD.into()).is_ok(), "the port is free again");
    }

    #[test]
    fn a_line_without_an_end_ends_the_talk() {
        let door = door();
        let mut guest = Guest::new(&door);
        guest.hello();
        let long = vec![b'a'; LONGEST * 2];
        // it may be shut already while this is still being written
        let _ = guest.0.get_mut().write_all(&long);
        assert_eq!(guest.hear(), None);
    }
}
