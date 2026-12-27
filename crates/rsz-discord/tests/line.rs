// SPDX-License-Identifier: MPL-2.0
//! A Discord of our own at the other end of the line: what it is told, and what comes of what it says.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use rsz_discord::frame::{Kind, Reader, written};
use rsz_discord::{Activity, Discord, Event, Line, Options, Party, User};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

const APPLICATION: &str = "123456789012345678";
const LONG: Duration = Duration::from_secs(20);

/// A place for lines which nobody else has.
fn place(folder: &tempfile::TempDir) -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    if cfg!(windows) {
        PathBuf::from(format!(r"\\.\pipe\ruszyna-test-{}-{number}-", std::process::id()))
    } else {
        folder.path().join(format!("{number}-"))
    }
}

/// Discord, as far as a game sees it.
struct Fake {
    runtime: tokio::runtime::Runtime,
    #[cfg(windows)]
    stream: tokio::net::windows::named_pipe::NamedPipeServer,
    #[cfg(unix)]
    stream: tokio::net::UnixStream,
    reader: Reader,
}

/// The line before anybody came.
struct Waiting {
    runtime: tokio::runtime::Runtime,
    #[cfg(windows)]
    server: tokio::net::windows::named_pipe::NamedPipeServer,
    #[cfg(unix)]
    server: tokio::net::UnixListener,
}

impl Waiting {
    /// Listens at the line with this number.
    fn at(place: &std::path::Path, number: usize) -> Self {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");
        let mut path = place.as_os_str().to_owned();
        path.push(number.to_string());
        let guard = runtime.enter();
        #[cfg(windows)]
        let server = tokio::net::windows::named_pipe::ServerOptions::new()
            .create(&path)
            .expect("a pipe");
        #[cfg(unix)]
        let server = tokio::net::UnixListener::bind(&path).expect("a socket");
        drop(guard);
        Self { runtime, server }
    }

    fn meet(self) -> Fake {
        let Self { runtime, server } = self;
        #[cfg(windows)]
        let stream = {
            runtime
                .block_on(async { tokio::time::timeout(LONG, server.connect()).await })
                .expect("somebody came")
                .expect("the line holds");
            server
        };
        #[cfg(unix)]
        let stream = runtime
            .block_on(async { tokio::time::timeout(LONG, server.accept()).await })
            .expect("somebody came")
            .expect("the line holds")
            .0;
        Fake {
            runtime,
            stream,
            reader: Reader::default(),
        }
    }
}

impl Fake {
    fn say(&mut self, kind: Kind, text: &str) {
        let bytes = written(kind, text);
        self.runtime
            .block_on(self.stream.write_all(&bytes))
            .expect("it is heard");
    }

    /// What the game says next, or nothing if it says nothing for so long or hangs up.
    fn hear_for(&mut self, long: Duration) -> Option<(Kind, Value)> {
        let end = Instant::now() + long;
        loop {
            if let Some((kind, text)) = self.reader.read().expect("a message") {
                return Some((kind, serde_json::from_str(&text).expect("JSON")));
            }
            let left = end.checked_duration_since(Instant::now())?;
            let mut piece = [0_u8; 700];
            let stream = &mut self.stream;
            let read = self
                .runtime
                .block_on(async { tokio::time::timeout(left, stream.read(&mut piece)).await });
            match read {
                Ok(Ok(read)) if read > 0 => self.reader.take(&piece[..read]),
                _ => return None,
            }
        }
    }

    fn hear(&mut self) -> Value {
        let (kind, value) = self.hear_for(LONG).expect("something is said");
        assert_eq!(kind, Kind::Frame);
        value
    }

    /// Takes the greeting and answers it.
    fn greet(&mut self) {
        let (kind, hello) = self.hear_for(LONG).expect("a greeting");
        assert_eq!(kind, Kind::Handshake);
        assert_eq!(hello, json!({ "v": 1, "client_id": APPLICATION }));
        let user = json!({ "id": "7", "username": "ann_1", "global_name": "Ann" });
        let ready = json!({ "cmd": "DISPATCH", "evt": "READY", "data": { "v": 1, "user": user } });
        self.say(Kind::Frame, &ready.to_string());
    }

    fn dispatch(&mut self, event: &str, data: &Value) {
        let text = json!({ "cmd": "DISPATCH", "evt": event, "data": data }).to_string();
        self.say(Kind::Frame, &text);
    }
}

fn next(discord: &Discord) -> Event {
    let end = Instant::now() + LONG;
    while Instant::now() < end {
        if let Some(event) = discord.events().next() {
            return event;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("nothing came");
}

fn options(place: PathBuf, joins: bool) -> Options {
    Options {
        application: APPLICATION.to_owned(),
        joins,
        places: vec![place],
    }
}

fn doing(what: &str) -> Activity {
    Activity {
        details: Some(Line::plain(what)),
        ..Activity::default()
    }
}

fn details(command: &Value) -> Option<&str> {
    assert_eq!(command["cmd"], "SET_ACTIVITY", "{command}");
    assert_eq!(command["args"]["pid"], std::process::id());
    command["args"]["activity"]["details"].as_str()
}

#[test]
fn a_player_is_shown_joins_and_lets_others_come() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    // another program has the first line, or nobody
    let waiting = Waiting::at(&place, 2);
    let discord = Discord::start(options(place, true)).expect("a thread");
    let hosts = Activity {
        party: Some(Party {
            id: "party".into(),
            size: 2,
            most: 8,
        }),
        join: Some("ABCD-EFGH-JKMN".into()),
        ..doing("Os 101")
    };
    // what is wanted before the line is there isn't lost, and only the last of it counts
    discord.show(Some(doing("Loading")));
    discord.show(Some(hosts.clone()));
    let mut fake = waiting.meet();
    fake.greet();
    let ann = User {
        id: "7".into(),
        name: "Ann".into(),
    };
    assert_eq!(next(&discord), Event::Ready(ann));
    let mut subscribed = Vec::new();
    for _ in 0..2 {
        let said = fake.hear();
        assert_eq!(said["cmd"], "SUBSCRIBE");
        subscribed.push(said["evt"].as_str().expect("an event").to_owned());
    }
    assert_eq!(subscribed, ["ACTIVITY_JOIN", "ACTIVITY_JOIN_REQUEST"]);
    let shown = fake.hear();
    assert_eq!(details(&shown), Some("Os 101"));
    assert_eq!(shown["args"]["activity"], hosts.json(false));

    fake.dispatch("ACTIVITY_JOIN", &json!({ "secret": "KLMN-PQRS" }));
    assert_eq!(next(&discord), Event::Join("KLMN-PQRS".into()));

    let bob = User {
        id: "53908232506183680".into(),
        name: "Mason".into(),
    };
    fake.dispatch(
        "ACTIVITY_JOIN_REQUEST",
        &json!({ "user": { "id": bob.id, "username": "Mason", "discriminator": "1337" } }),
    );
    assert_eq!(next(&discord), Event::Asks(bob.clone()));
    discord.answer(&bob, true);
    let said = fake.hear();
    assert_eq!(said["cmd"], "SEND_ACTIVITY_JOIN_INVITE");
    assert_eq!(said["args"], json!({ "user_id": bob.id }));
    discord.answer(&bob, false);
    assert_eq!(fake.hear()["cmd"], "CLOSE_ACTIVITY_REQUEST");

    fake.say(Kind::Ping, "{\"x\":1}");
    assert_eq!(fake.hear_for(LONG), Some((Kind::Pong, json!({ "x": 1 }))));

    // at the end nothing is left on the profile
    let leaves = std::thread::spawn(move || drop(discord));
    let last = fake.hear();
    assert_eq!(details(&last), None);
    assert_eq!(last["args"]["activity"], Value::Null);
    assert_eq!(fake.hear_for(LONG).map(|(kind, _)| kind), Some(Kind::Close));
    leaves.join().expect("no fault");
}

#[test]
fn an_older_discord_is_told_less() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    let waiting = Waiting::at(&place, 0);
    let discord = Discord::start(options(place, false)).expect("a thread");
    discord.show(Some(doing("Os 101")));
    let mut fake = waiting.meet();
    fake.greet();
    // who doesn't let friends come through Discord isn't told of any
    let first = fake.hear();
    assert_eq!(details(&first), Some("Os 101"));
    assert_eq!(first["args"]["activity"]["status_display_type"], 0);
    let error = json!({ "code": 4000, "message": "\"status_display_type\" is not allowed" });
    let refused = json!({ "cmd": "SET_ACTIVITY", "evt": "ERROR", "data": error, "nonce": first["nonce"] });
    fake.say(Kind::Frame, &refused.to_string());
    let second = fake.hear();
    assert_eq!(details(&second), Some("Os 101"));
    assert!(second["args"]["activity"].get("status_display_type").is_none());
    // and no more often than once, whatever it says
    fake.say(Kind::Frame, &refused.to_string());
    assert_eq!(fake.hear_for(Duration::from_millis(400)), None);
}

#[test]
fn no_more_is_told_than_discord_wants_and_the_last_word_counts() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    let waiting = Waiting::at(&place, 0);
    let discord = Discord::start(options(place, false)).expect("a thread");
    let mut fake = waiting.meet();
    fake.greet();
    assert_eq!(details(&fake.hear()), None);
    for number in 0..4 {
        discord.show(Some(doing(&format!("number {number}"))));
        assert_eq!(details(&fake.hear()), Some(&*format!("number {number}")));
        // the same once more is no news
        discord.show(Some(doing(&format!("number {number}"))));
    }
    for number in 4..40 {
        discord.show(Some(doing(&format!("number {number}"))));
    }
    assert_eq!(fake.hear_for(Duration::from_secs(1)), None);
    let begin = Instant::now();
    assert_eq!(
        details(&fake.hear_for(LONG * 2).expect("the last").1),
        Some("number 39")
    );
    assert!(begin.elapsed() > Duration::from_secs(15));
}

#[test]
fn who_is_refused_does_not_come_again() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    let waiting = Waiting::at(&place, 0);
    let discord = Discord::start(options(place, true)).expect("a thread");
    let mut fake = waiting.meet();
    assert!(fake.hear_for(LONG).is_some());
    fake.say(Kind::Close, r#"{"code":4000,"message":"Invalid Client ID"}"#);
    assert_eq!(next(&discord), Event::Refused("Invalid Client ID".into()));
    // nobody is there any more, and nothing goes wrong by it
    discord.show(Some(doing("Os 101")));
    drop(discord);
}

#[test]
fn a_program_which_talks_nonsense_does_no_harm() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    let waiting = Waiting::at(&place, 0);
    let discord = Discord::start(options(place, true)).expect("a thread");
    let mut fake = waiting.meet();
    fake.greet();
    assert!(matches!(next(&discord), Event::Ready(_)));
    for text in [
        "",
        "[]",
        "{",
        "{\"cmd\":7}",
        "{\"cmd\":\"DISPATCH\",\"evt\":\"ACTIVITY_JOIN\"}",
    ] {
        fake.say(Kind::Frame, text);
    }
    fake.dispatch("ACTIVITY_JOIN_REQUEST", &json!({ "user": 7 }));
    fake.dispatch("ACTIVITY_JOIN", &json!({ "secret": "still there" }));
    assert_eq!(next(&discord), Event::Join("still there".into()));
    // what can't be a message ends the line
    let nonsense = [0xff_u8; 64];
    fake.runtime
        .block_on(fake.stream.write_all(&nonsense))
        .expect("it is heard");
    assert_eq!(next(&discord), Event::Lost);
    // the program is left at once also while it waits for the next look
    let begin = Instant::now();
    drop(discord);
    assert!(begin.elapsed() < Duration::from_millis(350));
}

#[test]
fn a_program_which_hangs_keeps_nobody() {
    let folder = tempfile::tempdir().expect("a folder");
    let place = place(&folder);
    let waiting = Waiting::at(&place, 0);
    let discord = Discord::start(options(place, true)).expect("a thread");
    discord.show(Some(doing("Os 101")));
    let _silent = waiting.meet();
    std::thread::sleep(Duration::from_millis(50));
    let begin = Instant::now();
    drop(discord);
    assert!(begin.elapsed() < Duration::from_secs(1));
}
