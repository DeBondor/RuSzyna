// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/radiostream.cpp
//! A station of the internet over plain http, for the broadcast receiver of a cab. A thread of its own keeps the
//! connection, decodes what comes and keeps some seconds of it; nobody ever waits for the network.
//!
//! Other than in the original anything the decoders know is played, not mp3 alone.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use symphonia::core::io::MediaSource;

use crate::decode::Decoder;

/// Seconds of decoded sound kept.
const KEPT: usize = 8;
/// The longest a connection may take, and a silence of the server.
const TIMEOUT: Duration = Duration::from_secs(10);
/// How often the thread looks whether it is still wanted.
const LOOK: Duration = Duration::from_millis(100);
const MAX_REDIRECTS: usize = 5;
const MAX_HEADER: usize = 32 * 1024;
const MAX_PLAYLIST: usize = 64 * 1024;
/// The most messages kept for the log.
const MAX_NEWS: usize = 64;

/// How a stream is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StreamState {
    /// On the way to the server.
    #[default]
    Connecting,
    /// Sound is coming in.
    Receiving,
    /// The connection was lost or refused; it's tried again in a moment.
    Waiting,
    /// It can't be played, and isn't tried again.
    Failed,
}

#[derive(Default)]
struct Buffer {
    samples: VecDeque<f32>,
    rate: u32,
    state: StreamState,
    news: Vec<String>,
}

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    buffer: Mutex<Buffer>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Buffer> {
        self.buffer.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        self.stop.load(Relaxed)
    }

    fn tell(&self, text: String) {
        let mut buffer = self.lock();
        if buffer.news.len() < MAX_NEWS {
            buffer.news.push(text);
        }
    }

    fn state(&self, state: StreamState) {
        self.lock().state = state;
    }

    /// Keeps decoded samples, the oldest going when there is no room.
    fn store(&self, samples: &mut Vec<f32>, rate: u32) {
        let mut buffer = self.lock();
        if buffer.rate != rate {
            buffer.rate = rate;
            buffer.samples.clear();
        }
        buffer.samples.extend(samples.drain(..));
        let over = buffer.samples.len().saturating_sub(rate as usize * KEPT);
        buffer.samples.drain(..over);
    }
}

/// A stream being received; it ends when dropped.
pub(crate) struct WebStream(Arc<Shared>);

impl WebStream {
    pub fn open(url: &str) -> Self {
        let shared = Arc::new(Shared::default());
        let (worker, url) = (shared.clone(), url.to_owned());
        // the thread is left to itself: it may hang in the search for the server for longer than anybody wants to wait
        let started = std::thread::Builder::new()
            .name("radio station".into())
            .spawn(move || run(&worker, &url));
        if let Err(error) = started {
            shared.tell(format!("radio station: {error}"));
            shared.state(StreamState::Failed);
        }
        Self(shared)
    }

    /// Hz; 0 until something was decoded.
    pub fn rate(&self) -> u32 {
        self.0.lock().rate
    }

    /// Samples waiting.
    pub fn available(&self) -> usize {
        self.0.lock().samples.len()
    }

    /// Takes samples, and says how many there were.
    pub fn read(&self, out: &mut [f32]) -> usize {
        let mut buffer = self.0.lock();
        let count = out.len().min(buffer.samples.len());
        for (out, sample) in out.iter_mut().zip(buffer.samples.drain(..count)) {
            *out = sample;
        }
        count
    }

    pub fn state(&self) -> StreamState {
        self.0.lock().state
    }

    pub fn take_news(&self) -> Vec<String> {
        std::mem::take(&mut self.0.lock().news)
    }
}

impl Drop for WebStream {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

/// Why a connection ended.
#[derive(Debug, PartialEq)]
enum End {
    /// Worth another try.
    Failed(String),
    /// Nothing can be done with this stream.
    Unsupported(String),
}

fn failed(error: impl std::fmt::Display) -> End {
    End::Failed(error.to_string())
}

fn run(shared: &Arc<Shared>, url: &str) {
    let mut failures = 0;
    while !shared.stopped() {
        let mut delivered = false;
        let end = play(shared, url, &mut delivered);
        if shared.stopped() {
            return;
        }
        match end {
            End::Unsupported(reason) => {
                shared.tell(format!("radio station: {reason}"));
                shared.state(StreamState::Failed);
                return;
            }
            End::Failed(reason) => {
                // a pause, longer if the server keeps refusing
                failures = if delivered { 0 } else { failures + 1 };
                let pause = Duration::from_secs((1 << failures.min(4)).min(15));
                shared.tell(format!(
                    "radio station: {reason}; tried again in {} s",
                    pause.as_secs()
                ));
                shared.state(StreamState::Waiting);
                let until = Instant::now() + pause;
                while !shared.stopped() && Instant::now() < until {
                    std::thread::sleep(LOOK / 2);
                }
            }
        }
    }
}

/// The parts of an address.
#[derive(Clone, Debug, PartialEq)]
struct Address {
    host: String,
    port: u16,
    target: String,
}

impl Address {
    fn parse(url: &str) -> Result<Self, String> {
        let url = url.trim();
        let malformed = || format!("malformed address \"{url}\"");
        let rest = match url.split_once("://") {
            Some((protocol, rest)) if protocol.eq_ignore_ascii_case("http") => rest,
            Some((protocol, _)) if protocol.eq_ignore_ascii_case("https") => {
                return Err(format!("encrypted (https) streams aren't supported: \"{url}\""));
            }
            Some(_) => return Err(format!("unsupported protocol in \"{url}\"")),
            None => url,
        };
        if url.contains(|c: char| c.is_control() || c == ' ') {
            // it would become a part of the request
            return Err(malformed());
        }
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, target) = rest.split_at(end);
        let target = match target.chars().next() {
            None => "/".to_owned(),
            Some('?') => format!("/{target}"),
            Some(_) => target.to_owned(),
        };
        // a name and a password aren't supported, but no reason not to connect
        let authority = authority.rsplit('@').next().unwrap_or_default();
        let (host, port) = if let Some(literal) = authority.strip_prefix('[') {
            let (host, after) = literal.split_once(']').ok_or_else(malformed)?;
            (host, after.strip_prefix(':').unwrap_or_default())
        } else {
            authority.rsplit_once(':').unwrap_or((authority, ""))
        };
        if host.is_empty() {
            return Err(malformed());
        }
        let port = if port.is_empty() {
            80
        } else {
            port.parse().map_err(|_| malformed())?
        };
        Ok(Self {
            host: host.to_owned(),
            port,
            target,
        })
    }

    /// The host with the port, as the header has it.
    fn authority(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == 80 {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }

    fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or_default()
    }

    /// Where a redirect from here leads.
    fn redirect(&self, location: &str) -> String {
        if location.contains("://") {
            return location.to_owned();
        }
        if location.starts_with("//") {
            return format!("http:{location}");
        }
        let root = format!("http://{}", self.authority());
        if location.starts_with('/') {
            return root + location;
        }
        let path = self.path();
        let folder = &path[..path.rfind('/').map_or(0, |at| at + 1)];
        format!("{root}{folder}{location}")
    }
}

/// The first address in a playlist, m3u or pls.
fn first_address(playlist: &str) -> Option<String> {
    playlist
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with(['#', '[']))
        .map(|line| match line.split_once('=') {
            Some((key, address)) if key.to_ascii_lowercase().starts_with("file") => address.trim(),
            _ => line,
        })
        .find(|line| {
            let line = line.to_ascii_lowercase();
            line.starts_with("http://") || line.starts_with("https://")
        })
        .map(str::to_owned)
}

/// What a server answered.
#[derive(Debug, PartialEq)]
struct Response {
    status: u16,
    /// Names in lower case.
    headers: HashMap<String, String>,
}

impl Response {
    /// `HTTP/1.x 200 OK`, or the `ICY 200 OK` of the shoutcast servers.
    fn parse(header: &str) -> Option<Self> {
        let mut lines = header.lines();
        let mut first = lines.next()?.split_whitespace();
        let protocol = first.next()?.to_ascii_lowercase();
        if !protocol.starts_with("http/") && protocol != "icy" {
            return None;
        }
        Some(Self {
            status: first.next()?.parse().ok()?,
            headers: lines
                .filter_map(|line| line.split_once(':'))
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
                .collect(),
        })
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

/// Takes the framing of chunked transfers off, if there is any.
struct Content {
    chunked: bool,
    stage: Stage,
    line: String,
    left: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Size,
    Payload,
    Separator,
    Done,
}

impl Content {
    fn new(chunked: bool) -> Self {
        Self {
            chunked,
            stage: Stage::Size,
            line: String::new(),
            left: 0,
        }
    }

    /// Appends the payload of the data. False if the framing is broken.
    fn feed(&mut self, mut data: &[u8], out: &mut Vec<u8>) -> bool {
        if !self.chunked {
            out.extend_from_slice(data);
            return true;
        }
        while let Some((&byte, rest)) = data.split_first() {
            match self.stage {
                Stage::Size => {
                    data = rest;
                    if byte == b'\n' {
                        // a hex number, and maybe extensions after it
                        let digits = self.line.trim_start();
                        let end = digits
                            .find(|c: char| !c.is_ascii_hexdigit())
                            .unwrap_or(digits.len());
                        let Ok(size) = usize::from_str_radix(&digits[..end], 16) else {
                            return false;
                        };
                        self.left = size;
                        self.line.clear();
                        self.stage = if size > 0 { Stage::Payload } else { Stage::Done };
                    } else if byte != b'\r' {
                        self.line.push(byte as char);
                        if self.line.len() > 256 {
                            return false;
                        }
                    }
                }
                Stage::Payload => {
                    let (payload, rest) = data.split_at(self.left.min(data.len()));
                    out.extend_from_slice(payload);
                    data = rest;
                    self.left -= payload.len();
                    if self.left == 0 {
                        self.stage = Stage::Separator;
                    }
                }
                Stage::Separator => {
                    data = rest;
                    if byte == b'\n' {
                        self.stage = Stage::Size;
                    }
                }
                Stage::Done => return true,
            }
        }
        true
    }

    fn is_done(&self) -> bool {
        self.stage == Stage::Done
    }
}

/// The content of an answer, as it comes.
struct Body {
    socket: TcpStream,
    shared: Arc<Shared>,
    content: Content,
    ready: Vec<u8>,
    taken: usize,
    /// Whether anything has come yet.
    has_come: bool,
    /// Set when the connection broke, or ended before anything came: whoever reads can't tell that from data which is no sound.
    broken: Arc<AtomicBool>,
}

/// Reads what there is, waiting for no longer than the server may be silent, or anybody wants it.
fn receive(socket: &mut TcpStream, shared: &Shared, out: &mut [u8]) -> std::io::Result<usize> {
    use std::io::ErrorKind::*;
    let until = Instant::now() + TIMEOUT;
    loop {
        if shared.stopped() {
            return Err(std::io::Error::other("no longer wanted"));
        }
        match socket.read(out) {
            Err(error) if matches!(error.kind(), WouldBlock | TimedOut | Interrupted) => {
                if Instant::now() >= until {
                    return Err(std::io::Error::other("the server fell silent"));
                }
            }
            result => return result,
        }
    }
}

impl Read for Body {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        while self.taken == self.ready.len() {
            if out.is_empty() || self.content.is_done() {
                return Ok(0);
            }
            self.ready.clear();
            self.taken = 0;
            let mut piece = [0; 4096];
            let received = receive(&mut self.socket, &self.shared, &mut piece);
            let is_broken = match received {
                Ok(count) => count == 0 && !self.has_come,
                Err(_) => true,
            };
            self.broken.store(is_broken, Relaxed);
            let count = received?;
            if count == 0 {
                return Ok(0);
            }
            if !self.content.feed(&piece[..count], &mut self.ready) {
                self.broken.store(true, Relaxed);
                return Err(std::io::Error::other("malformed data from the server"));
            }
        }
        self.has_come = true;
        let count = out.len().min(self.ready.len() - self.taken);
        out[..count].copy_from_slice(&self.ready[self.taken..self.taken + count]);
        self.taken += count;
        Ok(count)
    }
}

impl Seek for Body {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

impl MediaSource for Body {
    fn is_seekable(&self) -> bool {
        false
    }
    fn byte_len(&self) -> Option<u64> {
        None
    }
}

fn connect(address: &Address) -> Result<TcpStream, End> {
    let places = (address.host.as_str(), address.port)
        .to_socket_addrs()
        .map_err(|error| End::Failed(format!("can't find the server ({error})")))?;
    let mut reason = "can't find the server".to_owned();
    for place in places {
        match TcpStream::connect_timeout(&place, TIMEOUT) {
            Ok(socket) => return Ok(socket),
            Err(error) => reason = format!("can't connect with the server ({error})"),
        }
    }
    Err(End::Failed(reason))
}

/// Asks for the address, and takes the header of the answer.
fn request(shared: &Arc<Shared>, address: &Address) -> Result<(Response, Body), End> {
    let mut socket = connect(address)?;
    socket.set_read_timeout(Some(LOOK)).map_err(failed)?;
    socket.set_write_timeout(Some(TIMEOUT)).map_err(failed)?;
    // the names of the songs aren't asked for, so that the content is pure sound
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {}\r\nUser-Agent: RuSzyna\r\nAccept: */*\r\nConnection: close\r\n\r\n",
        address.target,
        address.authority()
    );
    socket.write_all(request.as_bytes()).map_err(failed)?;
    let unknown = || End::Failed("unrecognized reply from the server".to_owned());
    let mut data = Vec::new();
    let mut piece = [0; 2048];
    loop {
        // some servers end the lines with a bare line feed
        let end = data
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|at| (at, 4))
            .or_else(|| data.windows(2).position(|w| w == b"\n\n").map(|at| (at, 2)));
        if let Some((at, length)) = end {
            let header = String::from_utf8_lossy(&data[..at]);
            let response = Response::parse(&header).ok_or_else(unknown)?;
            let chunked = response.header("transfer-encoding").to_ascii_lowercase();
            let mut content = Content::new(chunked.contains("chunked"));
            let mut ready = Vec::new();
            if !content.feed(&data[at + length..], &mut ready) {
                return Err(unknown());
            }
            let body = Body {
                socket,
                shared: shared.clone(),
                content,
                ready,
                taken: 0,
                has_come: false,
                broken: Arc::default(),
            };
            return Ok((response, body));
        }
        if data.len() > MAX_HEADER {
            return Err(unknown());
        }
        let count = receive(&mut socket, shared, &mut piece).map_err(failed)?;
        if count == 0 {
            return Err(End::Failed("connection closed by the server".to_owned()));
        }
        data.extend_from_slice(&piece[..count]);
    }
}

/// Plays the stream until the connection ends.
fn play(shared: &Arc<Shared>, url: &str, delivered: &mut bool) -> End {
    let mut url = url.to_owned();
    for _ in 0..=MAX_REDIRECTS {
        match open(shared, &url) {
            Ok(Opened::Stream(body, extension)) => {
                return listen(shared, *body, &extension, delivered);
            }
            Ok(Opened::Elsewhere(next)) => url = next,
            Err(end) => return end,
        }
    }
    End::Failed("too many redirects".to_owned())
}

enum Opened {
    /// The sound, and the kind of it as far as the server tells.
    Stream(Box<Body>, String),
    Elsewhere(String),
}

fn open(shared: &Arc<Shared>, url: &str) -> Result<Opened, End> {
    let address = Address::parse(url).map_err(End::Unsupported)?;
    shared.state(StreamState::Connecting);
    let (response, body) = request(shared, &address)?;
    if (300..400).contains(&response.status) {
        return match response.header("location") {
            "" => Err(End::Failed(
                "the server sent a redirect without the target".to_owned(),
            )),
            location => Ok(Opened::Elsewhere(address.redirect(location))),
        };
    }
    if response.status != 200 {
        let status = response.status;
        return Err(End::Failed(format!("the server replied with status {status}")));
    }
    let kind = response.header("content-type").to_ascii_lowercase();
    let path = address.path().to_ascii_lowercase();
    if kind.contains("mpegurl") || kind.contains("scpls") || path.ends_with(".m3u") || path.ends_with(".pls")
    {
        let mut playlist = Vec::new();
        // complete when the server closes the connection; one cut off by an error may have the address all the same
        let _ = body.take(MAX_PLAYLIST as u64).read_to_end(&mut playlist);
        return first_address(&String::from_utf8_lossy(&playlist))
            .map(Opened::Elsewhere)
            .ok_or_else(|| End::Unsupported(format!("no address in the playlist \"{url}\"")));
    }
    let name = response.header("icy-name");
    shared.tell(format!("radio station: connected with \"{url}\" {name}"));
    let extension = match kind.split(';').next().unwrap_or_default().trim() {
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/aac" | "audio/aacp" => "aac",
        "audio/flac" => "flac",
        "audio/wav" | "audio/x-wav" => "wav",
        _ => "mp3",
    };
    Ok(Opened::Stream(Box::new(body), extension.to_owned()))
}

fn listen(shared: &Arc<Shared>, body: Body, extension: &str, delivered: &mut bool) -> End {
    let broken = Arc::clone(&body.broken);
    let mut decoder = match Decoder::of_source(Box::new(body), extension) {
        Ok(decoder) => decoder,
        // cut off before the kind of the sound could be told: the station may be there in a moment
        Err(error) if broken.load(Relaxed) => return failed(error),
        Err(error) => return End::Unsupported(error.to_string()),
    };
    shared.state(StreamState::Receiving);
    let mut samples = Vec::new();
    loop {
        match decoder.next(&mut samples) {
            Ok(true) => {
                *delivered = true;
                shared.store(&mut samples, decoder.rate());
            }
            Ok(false) => return End::Failed("the stream ended".to_owned()),
            Err(error) => return failed(error),
        }
        if shared.stopped() {
            return End::Failed(String::new());
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::decode::encode_wav;
    use proptest::prelude::*;
    use std::net::TcpListener;

    /// A server within this computer, which gives each connection the next of the answers.
    pub(crate) fn serve(answers: Vec<Box<dyn Fn(u16) -> Vec<u8> + Send>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for answer in answers {
                let Ok((mut socket, _)) = listener.accept() else {
                    return;
                };
                let mut asked = Vec::new();
                let mut byte = [0];
                while !asked.ends_with(b"\r\n\r\n") && socket.read(&mut byte).is_ok_and(|n| n == 1) {
                    asked.push(byte[0]);
                }
                for piece in answer(port).chunks(3000) {
                    if socket.write_all(piece).is_err() {
                        return;
                    }
                }
            }
        });
        port
    }

    fn wait(what: &str, done: impl Fn() -> bool) {
        for _ in 0..1000 {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("{what}");
    }

    fn chunked(data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for piece in data.chunks(1234) {
            out.extend(format!("{:x};more=1\r\n", piece.len()).bytes());
            out.extend(piece);
            out.extend(b"\r\n");
        }
        out.extend(b"0\r\n\r\n");
        out
    }

    #[test]
    fn a_station_behind_a_redirect_and_a_playlist() {
        let samples: Vec<i16> = (0..20_000).map(|i| (i % 1000) as i16 * 10).collect();
        let wav = encode_wav(&samples, 1, 22_050);
        let port = serve(vec![
            Box::new(|_| b"HTTP/1.0 302 Found\r\nLocation: list.m3u\r\n\r\n".to_vec()),
            Box::new(|port| {
                format!("ICY 200 OK\n\n#EXTM3U\nhttp://127.0.0.1:{port}/live?x=1\n").into_bytes()
            }),
            Box::new(move |_| {
                let mut answer =
                    b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: Chunked\r\n\r\n"
                        .to_vec();
                answer.extend(chunked(&wav));
                answer
            }),
        ]);
        let stream = WebStream::open(&format!("http://127.0.0.1:{port}/radio/start"));
        wait("no sound", || stream.available() == 20_000);
        assert_eq!(stream.rate(), 22_050);
        let mut out = vec![0.0; 30_000];
        assert_eq!(stream.read(&mut out), 20_000);
        for (sample, expected) in out.iter().zip(&samples) {
            assert!((sample * 32_768.0 - f32::from(*expected)).abs() < 1.5);
        }
        wait("it ended", || stream.state() == StreamState::Waiting);
        let news = stream.take_news().join("\n");
        assert!(
            news.contains("connected") && news.contains("tried again in 1 s"),
            "{news}"
        );
    }

    #[test]
    fn a_station_cut_off_at_its_first_bytes_is_tried_again() {
        let samples: Vec<i16> = (0..20_000).map(|i| (i % 1000) as i16 * 10).collect();
        let wav = encode_wav(&samples, 1, 22_050);
        let port = serve(vec![
            Box::new(|_| b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\n\r\n".to_vec()),
            Box::new(|_| {
                let mut answer =
                    b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nTransfer-Encoding: chunked\r\n\r\n"
                        .to_vec();
                answer.extend(b"4\r\nRIFF\r\nno size\r\n");
                answer
            }),
            Box::new(move |_| {
                let mut answer = b"HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\n\r\n".to_vec();
                answer.extend(&wav);
                answer
            }),
        ]);
        let stream = WebStream::open(&format!("http://127.0.0.1:{port}/"));
        // after pauses of 2 and 4 s
        wait("no sound", || {
            assert_ne!(stream.state(), StreamState::Failed);
            stream.available() == 20_000
        });
    }

    #[test]
    fn frames_of_mp3() {
        // silent frames of 128 kbit/s at 44.1 kHz: a header, and nothing in the rest
        let mut frame = vec![0; 417];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0x90, 0xc4]);
        let mut answer = b"ICY 200 OK\r\nicy-name:Silence\r\ncontent-type:audio/mpeg\r\n\r\n".to_vec();
        answer.extend(frame.repeat(100));
        let port = serve(vec![Box::new(move |_| answer.clone())]);
        let stream = WebStream::open(&format!("127.0.0.1:{port}"));
        wait("no sound", || stream.available() > 90 * 1152);
        assert_eq!(stream.rate(), 44_100);
        assert!(stream.take_news()[0].contains("Silence"));
    }

    #[test]
    fn what_cannot_be_played_is_given_up() {
        let port = serve(vec![Box::new(|_| {
            let mut answer = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
            answer.extend(b"<html>no radio here</html>".repeat(200));
            answer
        })]);
        for url in [
            format!("http://127.0.0.1:{port}/"),
            "https://example.invalid/".to_owned(),
        ] {
            let stream = WebStream::open(&url);
            wait("it goes on", || stream.state() == StreamState::Failed);
            assert_eq!(stream.available(), 0);
        }
        // refused: tried again later
        let nobody = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let stream = WebStream::open(&format!("http://127.0.0.1:{nobody}/"));
        wait("no pause", || stream.state() == StreamState::Waiting);
        assert!(stream.take_news()[0].contains("tried again in 2 s"));
    }

    #[test]
    fn only_the_last_seconds_are_kept() {
        let shared = Shared::default();
        for second in 0..12 {
            shared.store(&mut vec![second as f32; 1000], 1000);
        }
        let stream = WebStream(Arc::new(shared));
        assert_eq!(stream.available(), 8000);
        let mut first = [0.0];
        stream.read(&mut first);
        assert_eq!(first, [4.0]);
    }

    #[test]
    fn addresses() {
        let parse = |url| Address::parse(url).unwrap();
        let parts = |url| {
            let address = parse(url);
            (address.host, address.port, address.target)
        };
        let expected = |host: &str, port, target: &str| (host.to_owned(), port, target.to_owned());
        assert_eq!(parts("http://a.pl/x?y"), expected("a.pl", 80, "/x?y"));
        assert_eq!(parts(" HTTP://me:pw@a.pl:8000?y "), expected("a.pl", 8000, "/?y"));
        assert_eq!(parts("a.pl"), expected("a.pl", 80, "/"));
        assert_eq!(parts("http://[::1]:81/"), expected("::1", 81, "/"));
        assert_eq!(parse("http://[::1]:81/").authority(), "[::1]:81");
        for wrong in [
            "ftp://a",
            "https://a",
            "http://",
            "http://a:b/",
            "http://[::1/",
            "a/b\r\nX: y",
        ] {
            assert!(Address::parse(wrong).is_err(), "{wrong}");
        }
        let from = parse("http://a.pl:81/b/c?d=/e");
        assert_eq!(from.redirect("f"), "http://a.pl:81/b/f");
        assert_eq!(from.redirect("/f"), "http://a.pl:81/f");
        assert_eq!(from.redirect("//g/f"), "http://g/f");
        assert_eq!(from.redirect("http://h"), "http://h");
    }

    #[test]
    fn playlists() {
        let pls = "[playlist]\nNumberOfEntries=1\nFile1= http://a/b\n";
        assert_eq!(first_address(pls).as_deref(), Some("http://a/b"));
        assert_eq!(first_address("#x\r\nHTTPS://a\r\n").as_deref(), Some("HTTPS://a"));
        assert_eq!(first_address("nothing"), None);
    }

    proptest! {
        #[test]
        fn garbage_never_panics(data in prop::collection::vec(any::<u8>(), 0..300), text in ".{0,80}", split in 0_usize..300) {
            let mut content = Content::new(true);
            let mut out = Vec::new();
            let (a, b) = data.split_at(split.min(data.len()));
            let _ = content.feed(a, &mut out) && content.feed(b, &mut out);
            prop_assert!(out.len() <= data.len());
            let _ = Address::parse(&text).map(|a| a.redirect(&text));
            let _ = first_address(&text);
            let _ = Response::parse(&text);
        }
    }
}
