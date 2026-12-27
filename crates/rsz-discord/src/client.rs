// SPDX-License-Identifier: MPL-2.0
//! The thread which holds the line to Discord.
//!
//! It looks for Discord until it finds it, greets it with the number of our application, tells it what the player does as often as it
//! may, and gives back what comes from there. Whoever uses it never waits: what is to be shown lies in a box of one place, so of several
//! things only the last is told.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::{sleep, sleep_until, timeout};

use crate::activity::Activity;
use crate::frame::{Kind, Reader, written};
use crate::pace::Pace;

/// Several Discords may run on a computer, each with a line of its own.
const LINES: usize = 10;
/// Whoever answers later than this isn't Discord.
const PATIENCE: Duration = Duration::from_secs(10);
/// Discord is looked for again after so long, and less often when it stays away.
const AGAIN: Duration = Duration::from_secs(10);
const AGAIN_LATER: Duration = Duration::from_secs(60);
/// At the end a goodbye may take so long.
const GOODBYE: Duration = Duration::from_millis(400);

/// How Discord is spoken to.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The number of our application there. It is public.
    pub application: String,
    /// Friends may come through Discord: it is asked to tell when the player follows somebody, or somebody asks to come.
    pub joins: bool,
    /// Where the lines are, without their numbers. Empty: where Discord has them on this system.
    pub places: Vec<PathBuf>,
}

/// Somebody at Discord.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct User {
    /// Their number there.
    pub id: String,
    /// The name they show.
    pub name: String,
}

/// What comes from Discord.
#[derive(Clone, PartialEq, Eq)]
pub enum Event {
    /// The line is there, and this is the player.
    Ready(User),
    /// The player clicked on *Join* at somebody: what that one's game gave for it, in [`Activity::join`].
    Join(String),
    /// Somebody asks to come. [`Discord::answer`] tells them.
    Asks(User),
    /// The line is broken; it is made again by itself.
    Lost,
    /// Discord doesn't know our application. It isn't asked again.
    Refused(String),
}

/// A way into a session belongs in no log.
impl std::fmt::Debug for Event {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ready(_) => f.write_str("Ready"),
            Self::Join(_) => f.write_str("Join"),
            Self::Asks(_) => f.write_str("Asks"),
            Self::Lost => f.write_str("Lost"),
            Self::Refused(why) => f.debug_tuple("Refused").field(why).finish(),
        }
    }
}

enum Wish {
    Show(Option<Box<Activity>>),
    Answer { user: String, admits: bool },
    End,
}

/// The line to Discord. When it is dropped nothing is shown any more.
pub struct Discord {
    wishes: UnboundedSender<Wish>,
    events: Receiver<Event>,
    thread: Option<JoinHandle<()>>,
    done: Receiver<()>,
}

impl Discord {
    /// Begins to look for Discord.
    pub fn start(options: Options) -> std::io::Result<Self> {
        let (wishes, wished) = unbounded_channel();
        let (sender, events) = channel();
        let (ends, done) = channel();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let thread = std::thread::Builder::new()
            .name("discord".to_owned())
            .spawn(move || {
                let mut line = Line {
                    options,
                    wished,
                    events: sender,
                    shown: None,
                    pace: Pace::default(),
                    is_simple: false,
                    number: 0,
                };
                runtime.block_on(line.run());
                let _nobody_waits = ends.send(());
            })?;
        Ok(Self {
            wishes,
            events,
            thread: Some(thread),
            done,
        })
    }

    /// Shows this of the player, or nothing. It is told as soon as Discord may be told something again.
    pub fn show(&self, activity: Option<Activity>) {
        // the thread only ends before this when Discord refused us
        let _nobody_listens = self.wishes.send(Wish::Show(activity.map(Box::new)));
    }

    /// Tells somebody who asked whether they may come.
    pub fn answer(&self, user: &User, admits: bool) {
        let user = user.id.clone();
        let _nobody_listens = self.wishes.send(Wish::Answer { user, admits });
    }

    /// What came since the last call.
    pub fn events(&self) -> impl Iterator<Item = Event> + '_ {
        self.events.try_iter()
    }
}

impl Drop for Discord {
    fn drop(&mut self) {
        let _is_over = self.wishes.send(Wish::End);
        // whoever leaves the game doesn't wait for a program which hangs
        if self.done.recv_timeout(GOODBYE).is_ok()
            && let Some(thread) = self.thread.take()
        {
            let _ = thread.join();
        }
    }
}

/// Why a line is over.
enum Over {
    /// The program ends.
    End,
    /// It broke.
    Lost,
    /// Discord won't have us.
    Refused(String),
}

/// The part of the answers of Discord which is of use.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    cmd: String,
    evt: Option<String>,
    data: Option<Value>,
}

fn user_of(data: Option<&Value>) -> Option<User> {
    let user = data?.get("user")?;
    let text = |field: &str| {
        let text = user.get(field).and_then(Value::as_str).map(str::trim);
        text.filter(|text| !text.is_empty()).map(|text| {
            text.chars()
                .filter(|letter| !letter.is_control())
                .take(64)
                .collect()
        })
    };
    let name: String = text("global_name").or_else(|| text("username"))?;
    Some(User {
        id: text("id")?,
        name,
    })
}

struct Line {
    options: Options,
    wished: UnboundedReceiver<Wish>,
    events: Sender<Event>,
    /// What is to be shown, and whether Discord doesn't know it yet.
    shown: Option<Box<Activity>>,
    pace: Pace,
    /// This Discord didn't take the newer fields.
    is_simple: bool,
    /// Every command has a number, by which its answer is known.
    number: u64,
}

impl Line {
    fn tell(&self, event: Event) {
        let _nobody_listens = self.events.send(event);
    }

    async fn run(&mut self) {
        let mut pause = AGAIN;
        loop {
            if let Some(mut stream) = self.find().await {
                match self.hold(&mut stream).await {
                    Over::End => return,
                    Over::Refused(why) => {
                        tracing::warn!("Discord doesn't take our application: {why}");
                        self.tell(Event::Refused(why));
                        return;
                    }
                    Over::Lost => {
                        tracing::debug!("the line to Discord is broken");
                        self.tell(Event::Lost);
                        pause = AGAIN;
                    }
                }
            }
            if self.wait(pause).await {
                return;
            }
            pause = (pause * 2).min(AGAIN_LATER);
        }
    }

    /// Lets time pass without a line. Whether the program ends.
    async fn wait(&mut self, pause: Duration) -> bool {
        let over = sleep(pause);
        tokio::pin!(over);
        loop {
            tokio::select! {
                () = &mut over => return false,
                wish = self.wished.recv() => match wish {
                    Some(Wish::Show(activity)) => self.shown = activity,
                    // whoever asked has given up by now
                    Some(Wish::Answer { .. }) => {}
                    Some(Wish::End) | None => return true,
                },
            }
        }
    }

    async fn find(&self) -> Option<system::Stream> {
        let usual = system::places();
        let places = if self.options.places.is_empty() {
            &usual
        } else {
            &self.options.places
        };
        for place in places {
            for number in 0..LINES {
                let mut path = place.clone().into_os_string();
                path.push(number.to_string());
                if let Ok(stream) = system::open(&PathBuf::from(path)).await {
                    return Some(stream);
                }
            }
        }
        None
    }

    fn command(&mut self, name: &str, event: Option<&str>, arguments: Value) -> (String, Vec<u8>) {
        self.number += 1;
        let nonce = self.number.to_string();
        let mut text = json!({ "cmd": name, "args": arguments, "nonce": nonce });
        if let (Some(event), Some(text)) = (event, text.as_object_mut()) {
            text.insert("evt".to_owned(), event.into());
        }
        (nonce, written(Kind::Frame, &text.to_string()))
    }

    fn activity(&mut self) -> Vec<u8> {
        let activity = self.shown.as_ref().map(|activity| activity.json(self.is_simple));
        let arguments = json!({ "pid": std::process::id(), "activity": activity });
        self.command("SET_ACTIVITY", None, arguments).1
    }

    /// Speaks with a Discord until the line is over.
    async fn hold(&mut self, stream: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> Over {
        match self.speak(stream).await {
            Ok(over) => over,
            Err(error) => {
                tracing::debug!("the line to Discord: {error}");
                Over::Lost
            }
        }
    }

    async fn speak(&mut self, stream: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> std::io::Result<Over> {
        let broken = |fault| std::io::Error::new(std::io::ErrorKind::InvalidData, fault);
        let hello = json!({ "v": 1, "client_id": self.options.application });
        stream
            .write_all(&written(Kind::Handshake, &hello.to_string()))
            .await?;
        let mut reader = Reader::default();
        let mut piece = [0_u8; 4096];
        // Discord hasn't greeted back yet
        let mut is_ready = false;
        let patience = tokio::time::Instant::now() + PATIENCE;
        // something is to be told
        let mut is_new = false;
        loop {
            let due = tokio::time::Instant::from_std(self.pace.next(Instant::now()));
            tokio::select! {
                read = stream.read(&mut piece) => {
                    let read = read?;
                    let Some(come) = piece.get(..read).filter(|come| !come.is_empty()) else {
                        return Ok(Over::Lost);
                    };
                    reader.take(come);
                    while let Some((kind, text)) = reader.read().map_err(broken)? {
                        match kind {
                            Kind::Ping => stream.write_all(&written(Kind::Pong, &text)).await?,
                            Kind::Close => return Ok(closed(&text)),
                            Kind::Frame => {
                                let answer: Answer = serde_json::from_str(&text).unwrap_or_default();
                                let greets = self.hear(&answer, &mut is_new);
                                if greets && !is_ready {
                                    is_ready = true;
                                    is_new = true;
                                    self.subscribe(stream).await?;
                                }
                            }
                            Kind::Handshake | Kind::Pong => {}
                        }
                    }
                }
                wish = self.wished.recv() => match wish {
                    Some(Wish::Show(activity)) => {
                        is_new |= self.shown != activity;
                        self.shown = activity;
                    }
                    Some(Wish::Answer { user, admits }) if is_ready => {
                        let name = if admits { "SEND_ACTIVITY_JOIN_INVITE" } else { "CLOSE_ACTIVITY_REQUEST" };
                        let (_, bytes) = self.command(name, None, json!({ "user_id": user }));
                        stream.write_all(&bytes).await?;
                    }
                    Some(Wish::Answer { .. }) => {}
                    Some(Wish::End) | None => {
                        self.shown = None;
                        let mut bytes = if is_ready { self.activity() } else { Vec::new() };
                        bytes.extend(written(Kind::Close, "{}"));
                        // nobody is there any more to be told if this fails
                        let _ = timeout(GOODBYE / 2, stream.write_all(&bytes)).await;
                        let _ = timeout(GOODBYE / 4, stream.flush()).await;
                        return Ok(Over::End);
                    }
                },
                () = sleep_until(due), if is_new && is_ready => {
                    is_new = false;
                    self.pace.told(Instant::now());
                    let bytes = self.activity();
                    stream.write_all(&bytes).await?;
                }
                () = sleep_until(patience), if !is_ready => return Ok(Over::Lost),
            }
        }
    }

    async fn subscribe(&mut self, stream: &mut (impl AsyncWrite + Unpin)) -> std::io::Result<()> {
        if !self.options.joins {
            return Ok(());
        }
        for event in ["ACTIVITY_JOIN", "ACTIVITY_JOIN_REQUEST"] {
            let (_, bytes) = self.command("SUBSCRIBE", Some(event), json!({}));
            stream.write_all(&bytes).await?;
        }
        Ok(())
    }

    /// Takes in what Discord says. Whether it is its greeting. `is_new` becomes true when the activity has to be told once more.
    fn hear(&mut self, answer: &Answer, is_new: &mut bool) -> bool {
        let data = answer.data.as_ref();
        match (answer.cmd.as_str(), answer.evt.as_deref()) {
            ("DISPATCH", Some("READY")) => {
                self.tell(Event::Ready(user_of(data).unwrap_or_default()));
                return true;
            }
            ("DISPATCH", Some("ACTIVITY_JOIN")) => {
                if let Some(secret) = data.and_then(|data| data.get("secret")).and_then(Value::as_str) {
                    self.tell(Event::Join(secret.to_owned()));
                }
            }
            ("DISPATCH", Some("ACTIVITY_JOIN_REQUEST")) => {
                if let Some(user) = user_of(data) {
                    self.tell(Event::Asks(user));
                }
            }
            (command, Some("ERROR")) => {
                let why = data
                    .and_then(|data| data.get("message"))
                    .and_then(Value::as_str)
                    .unwrap_or("no reason");
                tracing::warn!("Discord refused {command}: {why}");
                if command == "SET_ACTIVITY" && !self.is_simple {
                    // an older one, which doesn't know all of it
                    self.is_simple = true;
                    *is_new = true;
                }
            }
            _ => {}
        }
        false
    }
}

/// What the reason for the end of the line means.
fn closed(text: &str) -> Over {
    let reason: Value = serde_json::from_str(text).unwrap_or_default();
    let message = reason.get("message").and_then(Value::as_str).unwrap_or_default();
    // the number of the application is wrong, or Discord doesn't let it in
    match reason.get("code").and_then(Value::as_u64) {
        Some(4000 | 4001) => Over::Refused(message.to_owned()),
        _ => Over::Lost,
    }
}

#[cfg(windows)]
mod system {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};

    /// The line.
    pub type Stream = NamedPipeClient;

    /// The other end is with somebody else for the moment.
    const BUSY: i32 = 231;

    pub fn places() -> Vec<PathBuf> {
        vec![PathBuf::from(r"\\.\pipe\discord-ipc-")]
    }

    pub async fn open(path: &Path) -> std::io::Result<Stream> {
        for _ in 0..5 {
            match ClientOptions::new().open(path) {
                Err(error) if error.raw_os_error() == Some(BUSY) => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                opened => return opened,
            }
        }
        ClientOptions::new().open(path)
    }
}

#[cfg(unix)]
mod system {
    use std::path::{Path, PathBuf};

    /// The line.
    pub type Stream = tokio::net::UnixStream;

    /// Beside the usual folder those of a Discord which came as a Flatpak or a Snap.
    pub fn places() -> Vec<PathBuf> {
        let folder = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
            .into_iter()
            .find_map(std::env::var_os)
            .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        ["", "app/com.discordapp.Discord", "snap.discord"]
            .into_iter()
            .map(|inner| folder.join(inner).join("discord-ipc-"))
            .collect()
    }

    pub async fn open(path: &Path) -> std::io::Result<Stream> {
        Stream::connect(path).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_nobody_knows_is_not_asked_again() {
        let text = r#"{"code":4000,"message":"Invalid Client ID"}"#;
        assert!(matches!(closed(text), Over::Refused(why) if why == "Invalid Client ID"));
        for other in ["", "{}", r#"{"code":1000}"#, r#"{"code":"4000"}"#] {
            assert!(matches!(closed(other), Over::Lost), "{other}");
        }
    }

    #[test]
    fn a_name_is_read_without_what_no_name_has() {
        let user = |text: &str| user_of(Some(&serde_json::from_str(text).expect("JSON")));
        let full = r#"{"user":{"id":"7","username":"ann_1","global_name":" Ann\n "}}"#;
        assert_eq!(
            user(full),
            Some(User {
                id: "7".into(),
                name: "Ann".into()
            })
        );
        assert_eq!(
            user(r#"{"user":{"id":"7","username":"ann_1","global_name":null}}"#).map(|user| user.name),
            Some("ann_1".into())
        );
        assert_eq!(user(r#"{"user":{"username":"ann_1"}}"#), None);
        assert_eq!(user(r#"{"user":[]}"#), None);
    }

    #[test]
    fn no_way_into_a_session_gets_into_a_log() {
        let event = Event::Join("ABCD-EFGH".into());
        assert_eq!(format!("{event:?}"), "Join");
    }
}
