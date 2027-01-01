// SPDX-License-Identifier: MPL-2.0
//! Integration tests for the diagnostic channel and scripted input in `ruszyna-game`.

#[cfg(not(feature = "diagnostics"))]
mod without_feature {
    use std::process::Command;

    #[test]
    fn binary_rejects_diagnostic_flags_when_feature_is_off() {
        let output = Command::new(env!("CARGO_BIN_EXE_ruszyna-game"))
            .arg("--diagnostics-port=0")
            .output()
            .expect("spawn ruszyna-game");
        assert!(
            !output.status.success(),
            "expected failure without diagnostics feature"
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("--diagnostics-port"),
            "unexpected stderr: {stderr}"
        );
    }
}

#[cfg(feature = "diagnostics")]
mod with_feature {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpStream;
    use std::path::{Path, PathBuf};
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::{Duration, Instant};

    use rsz_app::content::files::own_world;
    use serde_json::{Value, json};

    struct ChildGuard(Option<Child>);

    impl ChildGuard {
        fn new(child: Child) -> Self {
            Self(Some(child))
        }

        fn child_mut(&mut self) -> &mut Child {
            self.0.as_mut().expect("child still running")
        }

        fn wait_exit(&mut self, timeout: Duration) -> std::process::ExitStatus {
            let start = Instant::now();
            let child = self.0.as_mut().expect("child");
            loop {
                if let Some(status) = child.try_wait().expect("try_wait") {
                    self.0 = None;
                    return status;
                }
                assert!(start.elapsed() < timeout, "child did not exit within {timeout:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            if let Some(mut child) = self.0.take() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }

    struct McpClient {
        _child: ChildGuard,
        stdin: ChildStdin,
        stdout: BufReader<ChildStdout>,
        next_id: u64,
    }

    impl McpClient {
        fn spawn(port: u16, token: &str) -> Self {
            let script =
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tools/diagnostics/ruszyna_mcp.py");
            assert!(script.is_file(), "missing MCP script: {}", script.display());

            let python = find_python();
            let mut cmd = Command::new(&python);
            cmd.args([
                "-B",
                script.to_str().expect("utf-8 script path"),
                "--port",
                &port.to_string(),
                "--token",
                token,
                "--timeout",
                "15",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());

            let mut child = cmd.spawn().expect("spawn ruszyna_mcp.py");
            let stdin = child.stdin.take().expect("mcp stdin");
            let stdout = BufReader::new(child.stdout.take().expect("mcp stdout"));
            Self {
                _child: ChildGuard::new(child),
                stdin,
                stdout,
                next_id: 1,
            }
        }

        fn rpc(&mut self, method: &str, params: Value) -> Value {
            let id = self.next_id;
            self.next_id += 1;
            let req = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params,
            });
            writeln!(self.stdin, "{req}").expect("write mcp request");
            self.stdin.flush().expect("flush mcp stdin");

            let mut line = String::new();
            let n = self.stdout.read_line(&mut line).expect("read mcp response");
            assert!(n > 0, "unexpected EOF from ruszyna_mcp.py for {method}");
            let reply: Value = serde_json::from_str(&line).expect("valid JSON-RPC reply");
            assert_eq!(reply["id"], id, "mismatched JSON-RPC id: {reply}");
            assert!(reply.get("error").is_none(), "JSON-RPC error: {reply}");
            reply["result"].clone()
        }

        fn call_tool(&mut self, name: &str, arguments: Value) -> Value {
            let result = self.rpc(
                "tools/call",
                json!({
                    "name": name,
                    "arguments": arguments,
                }),
            );
            assert_eq!(
                result["isError"],
                Value::Bool(false),
                "tool `{name}` returned error: {result}"
            );
            result
        }

        fn call_tool_json(&mut self, name: &str, arguments: Value) -> Value {
            let result = self.call_tool(name, arguments);
            let text = result["content"][0]["text"].as_str().expect("text tool content");
            serde_json::from_str(text).expect("tool JSON payload")
        }
    }

    fn find_python() -> String {
        for candidate in ["python", "python3"] {
            if Command::new(candidate)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
            {
                return candidate.to_owned();
            }
        }
        panic!("python3 interpreter not found in PATH");
    }

    fn wait_for_port_and_token(log_path: &Path, game: &mut ChildGuard, timeout: Duration) -> (u16, String) {
        let start = Instant::now();
        loop {
            if let Ok(text) = std::fs::read_to_string(log_path) {
                let mut port = None;
                let mut token = None;
                for line in text.lines() {
                    if let Some((_, rest)) = line.split_once("diagnostics: listening on 127.0.0.1:")
                        && let Some(word) = rest.split_whitespace().next()
                        && let Ok(parsed) = word.parse::<u16>()
                    {
                        port = Some(parsed);
                    }
                    if let Some((_, rest)) = line.split_once("diagnostics: token ")
                        && let Some(word) = rest.split_whitespace().next()
                    {
                        token = Some(word.to_owned());
                    }
                }
                if let (Some(port), Some(token)) = (port, token) {
                    return (port, token);
                }
            }
            if let Some(status) = game.child_mut().try_wait().expect("try_wait") {
                let log = std::fs::read_to_string(log_path).unwrap_or_default();
                panic!("ruszyna-game exited early with {status}; log:\n{log}");
            }
            assert!(
                start.elapsed() < timeout,
                "timed out waiting for diagnostic port and token in {}",
                log_path.display()
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn decode_base64(input: &str) -> Vec<u8> {
        fn val(byte: u8) -> Option<u8> {
            match byte {
                b'A'..=b'Z' => Some(byte - b'A'),
                b'a'..=b'z' => Some(byte - b'a' + 26),
                b'0'..=b'9' => Some(byte - b'0' + 52),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        }
        let filtered: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        assert_eq!(filtered.len() % 4, 0, "invalid base64 length");
        let mut out = Vec::with_capacity(filtered.len() / 4 * 3);
        for chunk in filtered.as_chunks::<4>().0 {
            let a = val(chunk[0]).expect("b64[0]");
            let b = val(chunk[1]).expect("b64[1]");
            out.push((a << 2) | (b >> 4));
            if chunk[2] != b'=' {
                let c = val(chunk[2]).expect("b64[2]");
                out.push((b << 4) | (c >> 2));
                if chunk[3] != b'=' {
                    let d = val(chunk[3]).expect("b64[3]");
                    out.push((c << 6) | d);
                }
            }
        }
        out
    }

    fn assert_valid_png(bytes: &[u8], expected_width: u32, expected_height: u32) {
        const SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
        assert!(bytes.len() > 64, "PNG too small: {} bytes", bytes.len());
        assert_eq!(&bytes[..8], SIG, "missing PNG signature");
        assert_eq!(&bytes[12..16], b"IHDR", "missing IHDR chunk");
        let width = u32::from_be_bytes(bytes[16..20].try_into().expect("width"));
        let height = u32::from_be_bytes(bytes[20..24].try_into().expect("height"));
        assert_eq!((width, height), (expected_width, expected_height));
    }

    #[test]
    fn headless_missing_input_script_fails_cleanly() {
        let home = tempfile::tempdir().expect("temp home");
        let missing = home.path().join("does-not-exist.txt");
        let output = Command::new(env!("CARGO_BIN_EXE_ruszyna-game"))
            .args([
                "--home",
                home.path().to_str().expect("utf-8"),
                "--headless-frames=5",
                "--input-script",
                missing.to_str().expect("utf-8"),
            ])
            .output()
            .expect("spawn ruszyna-game");
        assert!(!output.status.success());
    }

    #[test]
    #[ignore = "needs a graphics card and content/testowo"]
    fn headless_mcp_roundtrip_on_testowo() {
        let testowo = own_world().expect("content/testowo must exist");
        let home = tempfile::tempdir().expect("temp home");
        let log_path = home.path().join("data").join("logs").join("game.log");

        let child = Command::new(env!("CARGO_BIN_EXE_ruszyna-game"))
            .args([
                "--game",
                testowo.to_str().expect("utf-8 testowo path"),
                "--scenery",
                "testowo_jazda.scn",
                "--vehicle",
                "TEK4-007",
                "--home",
                home.path().to_str().expect("utf-8 home path"),
                "--size",
                "640x360",
                "--quality",
                "low",
                "--mute",
                "--headless-frames",
                "3600",
                "--diagnostics-port",
                "0",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn ruszyna-game");
        let mut game = ChildGuard::new(child);

        let (port, token) = wait_for_port_and_token(&log_path, &mut game, Duration::from_secs(60));
        assert!(port > 0);
        assert!(token.len() >= 16, "generated token too short: {token}");

        // Unauthenticated clients must be refused when the token was auto-generated.
        {
            let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect");
            stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
            stream.write_all(b"state\n").expect("send");
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).expect("reply");
            assert!(line.contains("unauthorized"), "expected unauthorized, got {line}");
        }

        let mut mcp = McpClient::spawn(port, &token);
        let init = mcp.rpc(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "rsz-app-test", "version": "0.1" }
            }),
        );
        assert_eq!(init["serverInfo"]["name"], "ruszyna");

        // Wait until the scenery finishes loading and the player sits in the cab.
        let waited = mcp.call_tool_json(
            "wait",
            json!({ "key": "mode", "op": "==", "expected": "driver", "timeout": 60.0 }),
        );
        assert_eq!(waited["matched"], Value::Bool(true), "{waited}");

        // 1. state
        let state = mcp.call_tool_json("state", json!({}));
        assert_eq!(state["mode"], "driver", "{state}");
        assert_eq!(state["window"], json!([640, 360]), "{state}");
        assert_eq!(state["framebuffer"], json!([640, 360]), "{state}");
        assert_eq!(state["simulation"]["scenery"], "testowo_jazda.scn", "{state}");
        assert!(
            state["simulation"]["vehicle_count"]
                .as_u64()
                .is_some_and(|n| n > 0),
            "{state}"
        );
        assert!(state.get("frame_times").is_some(), "{state}");

        // 2. vehicle
        let veh_before = mcp.call_tool_json("vehicle", json!({}));
        assert_eq!(veh_before["ok"], Value::Bool(true), "{veh_before}");
        let name = veh_before["vehicle"]["name"].as_str().expect("vehicle name");
        assert!(name.eq_ignore_ascii_case("TEK4-007"), "got vehicle {name}");
        let before_reverser = veh_before["vehicle"]["reverser"].as_i64().expect("reverser int");

        // 3. key changing a control in the cab + wait on the updated value
        let (key_name, expected_reverser) = if before_reverser >= 0 {
            ("r", before_reverser - 1)
        } else {
            ("d", before_reverser + 1)
        };
        mcp.call_tool("key", json!({ "name": key_name, "action": "tap" }));
        let waited_rev = mcp.call_tool_json(
            "wait",
            json!({
                "key": "vehicle.reverser",
                "op": "==",
                "expected": expected_reverser,
                "timeout": 10.0
            }),
        );
        assert_eq!(waited_rev["matched"], Value::Bool(true), "{waited_rev}");
        let veh_after = mcp.call_tool_json("vehicle", json!({}));
        assert_eq!(veh_after["vehicle"]["reverser"], expected_reverser, "{veh_after}");

        // 4. wait frames
        let waited_frames = mcp.call_tool_json("wait", json!({ "frames": 3 }));
        assert_eq!(waited_frames["matched"], Value::Bool(true), "{waited_frames}");

        // 5. screenshot
        let shot = mcp.call_tool("screenshot", json!({}));
        let image = &shot["content"][0];
        assert_eq!(image["type"], "image", "{shot}");
        assert_eq!(image["mimeType"], "image/png", "{shot}");
        let png = decode_base64(image["data"].as_str().expect("base64 png"));
        assert_valid_png(&png, 640, 360);

        // 6. log
        let log_res = mcp.call_tool(
            "log",
            json!({ "lines": 60, "contains": "diagnostics: listening" }),
        );
        let log_text = log_res["content"][0]["text"].as_str().expect("log text");
        assert!(
            log_text.contains(&format!("diagnostics: listening on 127.0.0.1:{port}")),
            "unexpected log reply: {log_text}"
        );

        // 7. quit
        mcp.call_tool("quit", json!({}));
        let status = game.wait_exit(Duration::from_secs(20));
        assert!(status.success(), "ruszyna-game exited with {status}");
    }

    #[test]
    #[ignore = "needs a graphics card and content/testowo"]
    fn headless_input_script_on_testowo() {
        let testowo = own_world().expect("content/testowo must exist");
        let home = tempfile::tempdir().expect("temp home");
        let script_path = home.path().join("selftest.txt");
        std::fs::write(
            &script_path,
            "# Self-test input script on Testowo\nlog script-started\nwait vehicle.reverser == 1 10\ntap r\nwait vehicle.reverser == 0 10\ncommand reverserincrease\nwait vehicle.reverser == 1 10\nlog moved\nscreenshot\nquit\n",
        )
        .expect("write script");

        let child = Command::new(env!("CARGO_BIN_EXE_ruszyna-game"))
            .args([
                "--game",
                testowo.to_str().expect("utf-8 testowo path"),
                "--scenery",
                "testowo_jazda.scn",
                "--vehicle",
                "TEK4-007",
                "--home",
                home.path().to_str().expect("utf-8 home path"),
                "--size",
                "640x360",
                "--quality",
                "low",
                "--mute",
                "--headless-frames",
                "600",
                "--input-script",
                script_path.to_str().expect("utf-8 script path"),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn ruszyna-game");
        let mut game = ChildGuard::new(child);

        let status = game.wait_exit(Duration::from_secs(90));
        let log_path = home.path().join("data").join("logs").join("game.log");
        let log = std::fs::read_to_string(&log_path).expect("read game.log");
        assert!(status.success(), "ruszyna-game exited with {status}; log:\n{log}");
        assert!(
            log.contains("SELFTEST script-started"),
            "missing script-started in log:\n{log}"
        );
        for wrong in ["timed out", "unknown", "failed", "invalid"] {
            let line = log
                .lines()
                .find(|line| line.contains("SELFTEST") && line.contains(wrong));
            assert!(line.is_none(), "{line:?}");
        }
        assert!(
            log.contains("SELFTEST done"),
            "missing SELFTEST done in log:\n{log}"
        );

        let pictures_dir = home.path().join("data").join("pictures");
        let pngs: Vec<PathBuf> = std::fs::read_dir(&pictures_dir)
            .expect("read pictures dir")
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
            .collect();
        assert!(
            !pngs.is_empty(),
            "expected at least one PNG screenshot in {}",
            pictures_dir.display()
        );
        let bytes = std::fs::read(&pngs[0]).expect("read screenshot png");
        assert_valid_png(&bytes, 640, 360);
    }
}
