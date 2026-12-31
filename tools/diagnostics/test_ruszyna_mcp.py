# SPDX-License-Identifier: MPL-2.0
# Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tools/mcp/test_maszyna_mcp.py
"""Standard-library unit tests for ruszyna_mcp.py.

Run with:
    python -B -m unittest discover -s tools/diagnostics
"""

from __future__ import annotations

import base64
import io
import json
import socket
import struct
import sys
import tempfile
import threading
import time
import unittest
import zlib
from pathlib import Path

# nothing is left behind beside the sources
sys.dont_write_bytecode = True

import ruszyna_mcp  # noqa: E402


def make_solid_png(width: int, height: int, rgb: tuple[int, int, int]) -> bytes:
    """Creates a minimal 8-bit RGB PNG using only the Python standard library."""
    r, g, b = rgb
    row = bytes([0]) + bytes([r, g, b]) * width
    raw = row * height

    def chunk(kind: bytes, payload: bytes) -> bytes:
        crc = zlib.crc32(kind + payload) & 0xFFFFFFFF
        return struct.pack(">I", len(payload)) + kind + payload + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )


class FakeSimulator:
    """Stand-in diagnostic channel for testing ruszyna_mcp.py."""

    def __init__(self, folder: Path, token: str | None = None):
        self.folder = folder
        self.token = token
        self.lines: list[str] = []
        self.listener = socket.create_server(("127.0.0.1", 0))
        self.port = self.listener.getsockname()[1]
        self._stop = False
        self._thread = threading.Thread(target=self.serve, daemon=True)
        self._thread.start()

    def serve(self) -> None:
        while not self._stop:
            try:
                connection, _ = self.listener.accept()
            except OSError:
                break
            threading.Thread(target=self._handle, args=(connection,), daemon=True).start()

    def _handle(self, connection: socket.socket) -> None:
        authenticated = self.token is None
        with connection, connection.makefile("rwb") as stream:
            for raw in stream:
                line = raw.decode("utf-8").rstrip("\r\n")
                if not authenticated:
                    if line == f"auth {self.token}":
                        authenticated = True
                        reply: dict = {"ok": True}
                    else:
                        reply = {"error": "unauthorized"}
                        stream.write(json.dumps(reply).encode("utf-8") + b"\n")
                        stream.flush()
                        return
                else:
                    self.lines.append(line)
                    if line == "state":
                        reply = {
                            "window": [160, 90],
                            "framebuffer": [320, 180],
                            "cursor": [0, 0],
                            "picking": False,
                            "camera": [1.0, 2.0, 3.0],
                            "folder": str(self.folder),
                            "screenshots": str(self.folder),
                        }
                    elif line == "screenshot":
                        (self.folder / "shot.png").write_bytes(
                            make_solid_png(320, 180, (200, 10, 10))
                        )
                        reply = {"ok": True}
                    elif line.startswith("command slow"):
                        continue
                    elif line.startswith("command nope"):
                        reply = {"error": "unknown simulation command nope"}
                    elif line.startswith("log"):
                        reply = {"ok": True, "lines": ["info: started", "warn: slippery rail"]}
                    elif line == "vehicle":
                        reply = {"ok": True, "vehicle": {"name": "EP07-1001", "speed_kmh": 42.5}}
                    elif line == "simulation":
                        reply = {"ok": True, "simulation": {"paused": False, "scenery": "testowo"}}
                    elif line == "frame_times":
                        reply = {"ok": True, "frame_times": {"fps": 60.0, "frame_ms": 16.6}}
                    elif line.startswith("value "):
                        reply = {"ok": True, "key": line.split()[1], "value": 42.5}
                    elif line.startswith("wait "):
                        reply = {"ok": True, "matched": True, "value": 50.0}
                    else:
                        reply = {"ok": True}
                stream.write(json.dumps(reply).encode("utf-8") + b"\n")
                stream.flush()

    def close(self) -> None:
        self._stop = True
        self.listener.close()


class ChannelTest(unittest.TestCase):
    def setUp(self) -> None:
        self.folder_scope = tempfile.TemporaryDirectory()
        self.folder = Path(self.folder_scope.name)
        self.simulator = FakeSimulator(self.folder, token="s3cr3t")
        self.channel = ruszyna_mcp.Channel(self.simulator.port, token="s3cr3t")

    def tearDown(self) -> None:
        self.channel.close()
        self.simulator.close()
        self.folder_scope.cleanup()

    def test_screenshot_is_scaled_to_the_window_and_its_file_removed(self) -> None:
        picture = self.channel.screenshot()
        self.assertEqual(ruszyna_mcp.png_dimensions(picture), (160, 90))
        self.assertEqual(list(self.folder.glob("*.png")), [])

    def test_a_screenshot_is_read_when_it_is_whole(self) -> None:
        path = self.folder / "late.png"
        whole = make_solid_png(16, 9, (1, 2, 3))

        def write() -> None:
            path.write_bytes(whole[:20])
            time.sleep(0.2)
            path.write_bytes(whole)

        writer = threading.Thread(target=write)
        writer.start()
        try:
            self.assertEqual(ruszyna_mcp._wait_and_read_file(path, 5.0), whole)
        finally:
            writer.join()
        self.assertFalse(path.exists())

    def test_a_file_which_is_no_picture_is_neither_shown_nor_deleted(self) -> None:
        path = self.folder / "letter.txt"
        path.write_text("private", encoding="utf-8")
        with self.assertRaisesRegex(ruszyna_mcp.SimulatorError, "no PNG"):
            ruszyna_mcp._wait_and_read_file(path, 5.0)
        self.assertEqual(path.read_text(encoding="utf-8"), "private")

    def test_an_argument_is_no_way_to_another_command(self) -> None:
        server = ruszyna_mcp.make_server(self.channel)
        for name, arguments in [
            ("key", {"name": "a", "action": "quit"}),
            ("command", {"name": "batteryenable", "action": "quit"}),
            ("click", {"x": 1, "y": 2, "button": "left release"}),
            ("move", {"x": float("inf"), "y": 2}),
        ]:
            self.assertTrue(server.call_tool(name, arguments)["isError"], name)
        self.assertEqual(self.simulator.lines, [])

    def test_a_wait_for_frames_outlasts_the_usual_answer(self) -> None:
        asked: list[float | None] = []
        self.channel.ask = lambda *words, timeout=None: asked.append(timeout) or {"ok": True}
        server = ruszyna_mcp.make_server(self.channel)
        server.call_tool("wait", {"frames": 3000})
        server.call_tool("wait", {"key": "picking", "op": "==", "expected": True, "timeout": 500})
        self.assertEqual(asked, [62.0, 62.0])

    def test_params_which_are_no_object_are_refused(self) -> None:
        server = ruszyna_mcp.make_server(self.channel)
        reply = server.handle_message({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": [1]})
        self.assertEqual(reply["error"]["code"], -32602)

    def test_click_moves_then_presses_and_releases(self) -> None:
        self.channel.click(12, 34, "right")
        self.assertEqual(
            self.simulator.lines,
            ["mouse 12 34", "button right press", "button right release"],
        )

    def test_an_error_of_the_simulator_is_raised(self) -> None:
        with self.assertRaisesRegex(ruszyna_mcp.SimulatorError, "unknown simulation command"):
            self.channel.ask("command", "nope", 0, 0)

    def test_wrong_token_is_refused(self) -> None:
        bad = ruszyna_mcp.Channel(self.simulator.port, token="wrong")
        try:
            with self.assertRaisesRegex(ruszyna_mcp.SimulatorError, "authentication failed"):
                bad.ask("state")
        finally:
            bad.close()
        self.assertEqual(self.simulator.lines, [])

    def test_a_second_line_is_refused(self) -> None:
        with self.assertRaises(ruszyna_mcp.SimulatorError):
            self.channel.ask("type", "a\nquit")
        self.assertEqual(self.simulator.lines, [])

    def test_a_command_tap_is_pressed_then_released_apart(self) -> None:
        server = ruszyna_mcp.make_server(self.channel)
        res1 = server.call_tool("command", {"name": "fuelpumpenable"})
        res2 = server.call_tool("command", {"name": "oilpumpenable", "action": "press"})
        self.assertFalse(res1["isError"])
        self.assertFalse(res2["isError"])
        self.assertEqual(
            self.simulator.lines,
            [
                "command fuelpumpenable 0.0 0.0 press",
                "command fuelpumpenable 0.0 0.0 release",
                "command oilpumpenable 0.0 0.0 press",
            ],
        )

    def test_a_command_not_answered_in_time_is_not_sent_again(self) -> None:
        self.channel.timeout = 0.3
        with self.assertRaisesRegex(ruszyna_mcp.SimulatorError, "did not answer"):
            self.channel.ask("command", "slow", 0, 0)
        self.assertEqual(self.simulator.lines, ["command slow 0 0"])

    def test_no_simulator_says_how_to_start_one(self) -> None:
        with socket.create_server(("127.0.0.1", 0)) as taken:
            free_port = taken.getsockname()[1]
        closed = ruszyna_mcp.Channel(free_port)
        try:
            with self.assertRaisesRegex(ruszyna_mcp.SimulatorError, "--diagnostics-port"):
                closed.ask("state")
        finally:
            closed.close()

    def test_mcp_stdio_jsonrpc_roundtrip(self) -> None:
        server = ruszyna_mcp.make_server(self.channel)
        requests = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05"}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "vehicle", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "screenshot", "arguments": {}}},
            {"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "log", "arguments": {"lines": 10}}},
            {"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": "wait", "arguments": {"key": "vehicle.speed_kmh", "op": ">=", "expected": 50}}},
        ]
        stdin = io.StringIO("\n".join(json.dumps(r) for r in requests) + "\n")
        stdout = io.StringIO()
        server.serve_stdio(stdin=stdin, stdout=stdout)

        responses = [json.loads(line) for line in stdout.getvalue().splitlines()]
        self.assertEqual([r["id"] for r in responses], [1, 2, 3, 4, 5, 6])
        self.assertEqual(responses[0]["result"]["serverInfo"]["name"], "ruszyna")
        tool_names = {t["name"] for t in responses[1]["result"]["tools"]}
        self.assertTrue({"state", "screenshot", "click", "command", "vehicle", "wait", "quit"} <= tool_names)
        self.assertIn("EP07-1001", responses[2]["result"]["content"][0]["text"])
        img_item = responses[3]["result"]["content"][0]
        self.assertEqual(img_item["type"], "image")
        self.assertEqual(img_item["mimeType"], "image/png")
        self.assertEqual(ruszyna_mcp.png_dimensions(base64.b64decode(img_item["data"])), (160, 90))
        self.assertIn("slippery rail", responses[4]["result"]["content"][0]["text"])
        self.assertIn("matched", responses[5]["result"]["content"][0]["text"])


if __name__ == "__main__":
    unittest.main()
