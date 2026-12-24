// SPDX-License-Identifier: MPL-2.0
//! Console reader and localhost-only (`127.0.0.1`) token-authenticated TCP control port.

use std::io::{self, BufRead, Write};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, oneshot, watch};

use crate::command::{CommandReply, MAX_COMMAND_BYTES};

/// Maximum simultaneous control-port client connections.
const MAX_CONTROL_CLIENTS: usize = 8;
/// Idle timeout for a control-port client \[s\].
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);

/// A command submitted by either the local console or an authenticated control-port client.
pub struct PendingCommand {
    /// Raw command line.
    pub line: String,
    /// Where to send the reply.
    pub reply: oneshot::Sender<CommandReply>,
}

/// Constant-time comparison of two tokens via BLAKE3 digests.
pub fn tokens_match(given: &str, expected: &str) -> bool {
    blake3::hash(given.as_bytes()) == blake3::hash(expected.as_bytes())
}

/// Handle to the running localhost control-port listener.
pub struct ControlServer {
    addr: SocketAddr,
    shutdown: watch::Sender<bool>,
}

impl ControlServer {
    /// Binds strictly to `127.0.0.1:<port>` and spawns the async accept loop on the current
    /// Tokio runtime.
    pub async fn bind(
        port: u16,
        token: String,
        commands: mpsc::Sender<PendingCommand>,
    ) -> io::Result<Self> {
        // Hardcoded to IPv4 loopback: the control port never binds to any external interface.
        let bind_addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = TcpListener::bind(bind_addr).await?;
        let addr = listener.local_addr()?;
        debug_assert!(addr.ip().is_loopback());
        let (shutdown, mut shutdown_rx) = watch::channel(false);
        let token = Arc::new(token);
        let permits = Arc::new(tokio::sync::Semaphore::new(MAX_CONTROL_CLIENTS));

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = shutdown_rx.changed() => {
                        if *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _peer)) = accepted else {
                            break;
                        };
                        let Ok(permit) = Arc::clone(&permits).try_acquire_owned() else {
                            drop(stream);
                            continue;
                        };
                        let token = Arc::clone(&token);
                        let commands = commands.clone();
                        let mut stop_rx = shutdown_rx.clone();
                        tokio::spawn(async move {
                            let _permit = permit;
                            tokio::select! {
                                () = serve_client(stream, token, commands) => {}
                                _ = stop_rx.changed() => {}
                            }
                        });
                    }
                }
            }
        });

        Ok(Self { addr, shutdown })
    }

    /// Actual bound loopback socket address (always `127.0.0.1:<port>`).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Signals the control listener and active control clients to close.
    pub fn close(&self) {
        let _ = self.shutdown.send(true);
    }
}

impl Drop for ControlServer {
    fn drop(&mut self) {
        self.close();
    }
}

async fn read_bounded_line(
    reader: &mut BufReader<tokio::net::tcp::OwnedReadHalf>,
    buf: &mut Vec<u8>,
) -> io::Result<Option<String>> {
    buf.clear();
    let mut total = 0usize;
    loop {
        let available = match tokio::time::timeout(IDLE_TIMEOUT, reader.fill_buf()).await {
            Ok(Ok(slice)) => slice,
            Ok(Err(err)) => return Err(err),
            Err(_) => return Ok(None),
        };
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if total + take > MAX_COMMAND_BYTES {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "control line exceeds size limit",
                ));
            }
            buf.extend_from_slice(&available[..take]);
            reader.consume(take);
            break;
        }
        let len = available.len();
        if total + len > MAX_COMMAND_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "control line exceeds size limit",
            ));
        }
        buf.extend_from_slice(available);
        total += len;
        reader.consume(len);
    }
    let line = String::from_utf8(buf.clone())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "non-UTF-8 control line"))?;
    Ok(Some(line.trim_end_matches(['\r', '\n']).to_owned()))
}

async fn serve_client(
    stream: TcpStream,
    expected_token: Arc<String>,
    commands: mpsc::Sender<PendingCommand>,
) {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);
    let mut buf = Vec::with_capacity(512);

    // First line must authenticate: either `AUTH <token>` (session mode) or `TOKEN <token> <cmd>` (one-shot).
    let first = match read_bounded_line(&mut reader, &mut buf).await {
        Ok(Some(line)) => line,
        _ => return,
    };

    if let Some(rest) = first.strip_prefix("TOKEN ") {
        let Some((given, cmd_line)) = rest.split_once(' ') else {
            let _ = write_half.write_all(b"ERR unauthorized\nEND\n").await;
            return;
        };
        if !tokens_match(given.trim(), &expected_token) {
            let _ = write_half.write_all(b"ERR unauthorized\nEND\n").await;
            return;
        }
        let reply = dispatch(&commands, cmd_line.to_owned()).await;
        let _ = write_reply(&mut write_half, &reply).await;
        return;
    }

    let Some(given) = first.strip_prefix("AUTH ") else {
        let _ = write_half.write_all(b"ERR auth required\nEND\n").await;
        return;
    };
    if !tokens_match(given.trim(), &expected_token) {
        let _ = write_half.write_all(b"ERR unauthorized\nEND\n").await;
        return;
    }
    if write_half.write_all(b"OK authenticated\n").await.is_err() {
        return;
    }

    while let Ok(Some(line)) = read_bounded_line(&mut reader, &mut buf).await {
        let trimmed = line.trim();
        if trimmed.eq_ignore_ascii_case("exit") || trimmed.eq_ignore_ascii_case("bye") {
            let _ = write_half.write_all(b"OK bye\nEND\n").await;
            break;
        }
        let reply = dispatch(&commands, line).await;
        if write_reply(&mut write_half, &reply).await.is_err() {
            break;
        }
    }
}

async fn dispatch(commands: &mpsc::Sender<PendingCommand>, line: String) -> CommandReply {
    let (reply_tx, reply_rx) = oneshot::channel();
    if commands.send(PendingCommand { line, reply: reply_tx }).await.is_err() {
        return CommandReply::err("server is shutting down");
    }
    match tokio::time::timeout(Duration::from_secs(30), reply_rx).await {
        Ok(Ok(reply)) => reply,
        Ok(Err(_)) => CommandReply::err("command cancelled"),
        Err(_) => CommandReply::err("command timed out"),
    }
}

async fn write_reply(
    writer: &mut tokio::net::tcp::OwnedWriteHalf,
    reply: &CommandReply,
) -> io::Result<()> {
    let prefix = if reply.ok { "OK" } else { "ERR" };
    let mut lines = reply.text.lines();
    if let Some(first) = lines.next() {
        writer.write_all(format!("{prefix} {first}\n").as_bytes()).await?;
        for line in lines {
            // Escape any literal "END" line inside payload text so framing stays unambiguous.
            if line == "END" {
                writer.write_all(b" END\n").await?;
            } else {
                writer.write_all(format!("{line}\n").as_bytes()).await?;
            }
        }
    } else {
        writer.write_all(format!("{prefix}\n").as_bytes()).await?;
    }
    writer.write_all(b"END\n").await?;
    writer.flush().await
}

/// Client helper for speaking to a local [`ControlServer`] over `127.0.0.1`.
pub struct ControlClient {
    reader: BufReader<tokio::net::tcp::OwnedReadHalf>,
    writer: tokio::net::tcp::OwnedWriteHalf,
}

impl ControlClient {
    /// Connects to `addr` (loopback) and authenticates with `token`.
    pub async fn connect(addr: SocketAddr, token: &str) -> io::Result<Self> {
        let stream = TcpStream::connect(addr).await?;
        let (read_half, mut writer) = stream.into_split();
        let mut reader = BufReader::new(read_half);
        writer.write_all(format!("AUTH {token}\n").as_bytes()).await?;
        writer.flush().await?;
        let mut line = String::new();
        reader.read_line(&mut line).await?;
        if !line.starts_with("OK ") {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                line.trim().to_owned(),
            ));
        }
        Ok(Self { reader, writer })
    }

    /// Sends one command line and reads the framed [`CommandReply`].
    pub async fn send(&mut self, command: &str) -> io::Result<CommandReply> {
        self.writer.write_all(format!("{command}\n").as_bytes()).await?;
        self.writer.flush().await?;
        let mut first = String::new();
        let n = self.reader.read_line(&mut first).await?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "control connection closed",
            ));
        }
        let first = first.trim_end_matches(['\r', '\n']);
        let (ok, first_body) = if let Some(rest) = first.strip_prefix("OK ") {
            (true, Some(rest.to_owned()))
        } else if first == "OK" {
            (true, None)
        } else if let Some(rest) = first.strip_prefix("ERR ") {
            (false, Some(rest.to_owned()))
        } else {
            (false, Some(first.to_owned()))
        };
        let mut body = Vec::new();
        if let Some(first_body) = first_body {
            body.push(first_body);
        }
        loop {
            let mut next = String::new();
            let read = self.reader.read_line(&mut next).await?;
            if read == 0 {
                break;
            }
            let trimmed = next.trim_end_matches(['\r', '\n']);
            if trimmed == "END" {
                break;
            }
            body.push(trimmed.to_owned());
        }
        Ok(CommandReply {
            ok,
            text: body.join("\n"),
        })
    }
}

/// Spawns a background thread reading interactive commands from stdin and printing replies to stdout.
pub fn spawn_console(commands: mpsc::Sender<PendingCommand>) {
    let _ = std::thread::Builder::new()
        .name("rsz-console".into())
        .spawn(move || {
            let stdin = io::stdin();
            let mut stdout = io::stdout();
            for line in stdin.lock().lines() {
                let Ok(line) = line else {
                    break;
                };
                if line.trim().is_empty() {
                    continue;
                }
                let (reply_tx, reply_rx) = oneshot::channel();
                if commands.blocking_send(PendingCommand { line, reply: reply_tx }).is_err() {
                    break;
                }
                if let Ok(reply) = reply_rx.blocking_recv() {
                    if !reply.text.is_empty() {
                        let _ = writeln!(stdout, "{}", reply.text);
                        let _ = stdout.flush();
                    }
                } else {
                    break;
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn control_port_binds_localhost_only_and_checks_token() {
        let (tx, mut rx) = mpsc::channel::<PendingCommand>(8);
        let server = ControlServer::bind(0, "secret-token-123456".into(), tx)
            .await
            .unwrap();
        assert!(server.addr().ip().is_loopback());

        // Wrong token must be rejected.
        let bad = ControlClient::connect(server.addr(), "wrong-token").await;
        assert!(bad.is_err());

        // Echo handler task.
        let handler = tokio::spawn(async move {
            if let Some(pending) = rx.recv().await {
                let _ = pending
                    .reply
                    .send(CommandReply::ok(format!("line1:{}\nline2", pending.line)));
            }
        });

        let mut client = ControlClient::connect(server.addr(), "secret-token-123456")
            .await
            .unwrap();
        let reply = client.send("players").await.unwrap();
        assert!(reply.ok);
        assert_eq!(reply.text, "line1:players\nline2");

        handler.await.unwrap();
        server.close();
    }
}
