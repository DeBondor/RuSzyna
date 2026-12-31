#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
# Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tools/mcp/maszyna_mcp.py
"""Standard-library-only MCP server for the RuSzyna diagnostic channel.

Connects to a running RuSzyna instance on 127.0.0.1 only (started with
--diagnostics-port <port> and optionally --diagnostics-token <token>).

Environment variables:
    RUSZYNA_DIAGNOSTICS_PORT   Loopback port (default: 7007)
    RUSZYNA_DIAGNOSTICS_TOKEN  Authentication token, if enabled on the simulator
"""

from __future__ import annotations

import argparse
import base64
import json
import os
import socket
import struct
import sys
import time
import zlib
from pathlib import Path
from typing import Any, BinaryIO, TextIO

DEFAULT_PORT = 7007
LONGEST_HOLD = 10.0
SHORTEST_HOLD = 0.15
SCREENSHOT_WAIT = 10.0
PROTOCOL_VERSION = "2024-11-05"
SERVER_NAME = "ruszyna"
SERVER_VERSION = "0.1.0"

# the longest the simulator lets a `wait` last, and what the way there and back may take beside it
LONGEST_WAIT = 60.0
WAIT_MARGIN = 2.0

PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
PNG_END = b"\x00\x00\x00\x00IEND\xaeB`\x82"


class SimulatorError(Exception):
    """Error returned by the simulator or raised while talking to the diagnostic channel."""


class Channel:
    """Line-oriented TCP connection to the RuSzyna diagnostic channel on 127.0.0.1."""

    def __init__(self, port: int, token: str | None = None, timeout: float = 5.0):
        self.port = port
        self.token = token or None
        self.timeout = timeout
        self.sock: socket.socket | None = None
        self.pending = b""

    def _connect(self) -> None:
        sock = socket.create_connection(("127.0.0.1", self.port), self.timeout)
        sock.settimeout(self.timeout)
        self.sock = sock
        self.pending = b""
        if self.token is not None:
            if "\n" in self.token or "\r" in self.token:
                self.close()
                raise SimulatorError("authentication token must not contain newlines")
            self.sock.sendall(f"auth {self.token}\n".encode("utf-8"))
            reply = json.loads(self.read_line())
            if "error" in reply:
                self.close()
                raise SimulatorError(f"authentication failed: {reply['error']}")

    def ask(self, *words: object, timeout: float | None = None) -> dict[str, Any]:
        line = " ".join(str(word) for word in words)
        if "\n" in line or "\r" in line:
            raise SimulatorError("a command must be a single line")
        effective_timeout = self.timeout if timeout is None else timeout
        for attempt in (1, 2):
            reused = self.sock is not None
            try:
                if self.sock is None:
                    self._connect()
                assert self.sock is not None
                self.sock.settimeout(effective_timeout)
                self.sock.sendall(line.encode("utf-8") + b"\n")
                reply = json.loads(self.read_line())
                break
            except TimeoutError as error:
                self.close()
                raise SimulatorError(
                    f"the simulator did not answer {words[0]} in {effective_timeout:g} s (still loading?)"
                ) from error
            except json.JSONDecodeError as error:
                self.close()
                raise SimulatorError(
                    f"the simulator answered {words[0]} with invalid JSON"
                ) from error
            except SimulatorError:
                raise
            except OSError as error:
                self.close()
                if attempt == 2 or not reused:
                    raise SimulatorError(
                        f"no RuSzyna simulator on 127.0.0.1:{self.port}: "
                        f"start it with --diagnostics-port {self.port}"
                    ) from error
        if "error" in reply:
            raise SimulatorError(str(reply["error"]))
        return reply

    def read_line(self) -> str:
        assert self.sock is not None
        while b"\n" not in self.pending:
            chunk = self.sock.recv(65536)
            if not chunk:
                raise ConnectionResetError("the simulator closed the connection")
            self.pending += chunk
        line, self.pending = self.pending.split(b"\n", 1)
        return line.decode("utf-8")

    def close(self) -> None:
        if self.sock is not None:
            try:
                self.sock.close()
            except OSError:
                pass
        self.sock = None
        self.pending = b""

    def screenshot(self) -> bytes:
        """Captures the window as PNG bytes scaled to window coordinates."""
        state = self.ask("state")
        folder_text = state.get("screenshots", "")
        folder = Path(folder_text) if folder_text else None
        before = set(folder.glob("*.png")) if (folder and folder.is_dir()) else set()

        reply = self.ask("screenshot")
        if "png_base64" in reply:
            raw = base64.b64decode(reply["png_base64"])
        elif "path" in reply:
            path = Path(reply["path"])
            raw = _wait_and_read_file(path, SCREENSHOT_WAIT)
        else:
            if folder is None or not folder.is_dir():
                raise SimulatorError("screenshots directory is not available")
            deadline = time.monotonic() + SCREENSHOT_WAIT
            while True:
                made = set(folder.glob("*.png")) - before
                if made:
                    break
                if time.monotonic() > deadline:
                    raise SimulatorError(f"no screenshot appeared in {folder}")
                time.sleep(0.05)
            path = max(made, key=lambda each: each.stat().st_mtime)
            raw = _wait_and_read_file(path, SCREENSHOT_WAIT)

        window = state.get("window")
        if (
            isinstance(window, list)
            and len(window) == 2
            and isinstance(window[0], int)
            and isinstance(window[1], int)
            and window[0] > 0
            and window[1] > 0
        ):
            raw = resize_png_if_needed(raw, window[0], window[1])
        return raw

    def click(self, x: int, y: int, button: str = "left") -> None:
        self.ask("mouse", x, y)
        # Allow a few frames for control picking under the moved cursor.
        time.sleep(0.15)
        self.ask("button", button, "press")
        time.sleep(0.05)
        self.ask("button", button, "release")

    def log(self, lines: int = 60, contains: str | None = None) -> str:
        if contains:
            reply = self.ask("log", lines, contains)
        else:
            reply = self.ask("log", lines)
        entries = reply.get("lines", [])
        return "\n".join(str(entry) for entry in entries)


def _wait_and_read_file(path: Path, timeout: float) -> bytes:
    """Reads a picture once it is written to its end, and deletes it. Whatever isn't a whole PNG is left where it is: the name
    comes from whoever listens on the port."""
    deadline = time.monotonic() + timeout
    while True:
        try:
            with path.open("rb") as file:
                data = file.read(len(PNG_SIGNATURE))
                if data and not PNG_SIGNATURE.startswith(data):
                    raise SimulatorError(f"the screenshot is no PNG: {path}")
                data += file.read()
        except OSError:
            data = b""
        if data.startswith(PNG_SIGNATURE) and data.endswith(PNG_END):
            break
        if time.monotonic() > deadline:
            raise SimulatorError(f"no whole screenshot appeared as {path}")
        time.sleep(0.05)
    try:
        path.unlink()
    except OSError:
        pass
    return data


def png_dimensions(data: bytes) -> tuple[int, int] | None:
    """Reads (width, height) from a PNG header, or None if not a valid PNG."""
    if len(data) < 24 or data[:8] != PNG_SIGNATURE or data[12:16] != b"IHDR":
        return None
    width, height = struct.unpack(">II", data[16:24])
    return width, height


def _paeth(a: int, b: int, c: int) -> int:
    p = a + b - c
    pa = abs(p - a)
    pb = abs(p - b)
    pc = abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    if pb <= pc:
        return b
    return c


def _decode_png_rgb_or_rgba(data: bytes) -> tuple[int, int, int, bytes] | None:
    """Decodes an 8-bit non-interlaced RGB or RGBA PNG using stdlib zlib only."""
    if len(data) < 33 or data[:8] != PNG_SIGNATURE:
        return None
    pos = 8
    width = height = bit_depth = color_type = interlace = 0
    idat = bytearray()
    while pos + 8 <= len(data):
        length, chunk_type = struct.unpack(">I4s", data[pos : pos + 8])
        pos += 8
        if pos + length + 4 > len(data):
            return None
        chunk = data[pos : pos + length]
        pos += length + 4
        if chunk_type == b"IHDR":
            if len(chunk) != 13:
                return None
            width, height, bit_depth, color_type, _comp, _filt, interlace = struct.unpack(
                ">IIBBBBB", chunk
            )
        elif chunk_type == b"IDAT":
            idat.extend(chunk)
        elif chunk_type == b"IEND":
            break
    if bit_depth != 8 or interlace != 0 or color_type not in (2, 6) or width <= 0 or height <= 0:
        return None
    bpp = 3 if color_type == 2 else 4
    stride = width * bpp
    try:
        raw = zlib.decompress(bytes(idat))
    except zlib.error:
        return None
    if len(raw) < height * (stride + 1):
        return None

    pixels = bytearray(height * stride)
    prev_row = bytes(stride)
    in_pos = 0
    for y in range(height):
        filt = raw[in_pos]
        in_pos += 1
        row = bytearray(raw[in_pos : in_pos + stride])
        in_pos += stride
        if filt == 1:  # Sub
            for i in range(bpp, stride):
                row[i] = (row[i] + row[i - bpp]) & 0xFF
        elif filt == 2:  # Up
            for i in range(stride):
                row[i] = (row[i] + prev_row[i]) & 0xFF
        elif filt == 3:  # Average
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + ((left + prev_row[i]) >> 1)) & 0xFF
        elif filt == 4:  # Paeth
            for i in range(stride):
                left = row[i - bpp] if i >= bpp else 0
                up = prev_row[i]
                up_left = prev_row[i - bpp] if i >= bpp else 0
                row[i] = (row[i] + _paeth(left, up, up_left)) & 0xFF
        elif filt != 0:
            return None
        pixels[y * stride : (y + 1) * stride] = row
        prev_row = bytes(row)
    return width, height, color_type, bytes(pixels)


def _png_chunk(chunk_type: bytes, payload: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + payload) & 0xFFFFFFFF
    return struct.pack(">I", len(payload)) + chunk_type + payload + struct.pack(">I", crc)


def _encode_png(width: int, height: int, color_type: int, pixels: bytes) -> bytes:
    bpp = 3 if color_type == 2 else 4
    stride = width * bpp
    raw = bytearray()
    for y in range(height):
        raw.append(0)  # Filter type None
        raw.extend(pixels[y * stride : (y + 1) * stride])
    ihdr = struct.pack(">IIBBBBB", width, height, 8, color_type, 0, 0, 0)
    compressed = zlib.compress(bytes(raw), level=6)
    return (
        PNG_SIGNATURE
        + _png_chunk(b"IHDR", ihdr)
        + _png_chunk(b"IDAT", compressed)
        + _png_chunk(b"IEND", b"")
    )


def resize_png_if_needed(data: bytes, target_width: int, target_height: int) -> bytes:
    """Scales an 8-bit RGB/RGBA PNG to (target_width, target_height) if its dimensions differ."""
    dims = png_dimensions(data)
    if dims is None or dims == (target_width, target_height):
        return data
    decoded = _decode_png_rgb_or_rgba(data)
    if decoded is None:
        return data
    src_w, src_h, color_type, src = decoded
    bpp = 3 if color_type == 2 else 4
    dst = bytearray(target_width * target_height * bpp)
    src_stride = src_w * bpp
    dst_stride = target_width * bpp
    for dy in range(target_height):
        sy = min(src_h - 1, (dy * src_h) // target_height)
        src_row_off = sy * src_stride
        dst_row_off = dy * dst_stride
        for dx in range(target_width):
            sx = min(src_w - 1, (dx * src_w) // target_width)
            s_off = src_row_off + sx * bpp
            d_off = dst_row_off + dx * bpp
            dst[d_off : d_off + bpp] = src[s_off : s_off + bpp]
    return _encode_png(target_width, target_height, color_type, bytes(dst))


TOOLS: list[dict[str, Any]] = [
    {
        "name": "state",
        "description": (
            "Window and framebuffer sizes, cursor, cab picking mode, camera position, folders, "
            "and current simulation, vehicle, and frame-time snapshots."
        ),
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "screenshot",
        "description": (
            "Captures the simulator window (including UI) scaled to window coordinates so its "
            "pixels match click and move coordinates."
        ),
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "click",
        "description": "Moves the mouse to (x, y) in screenshot pixels and clicks.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "x": {"type": "integer"},
                "y": {"type": "integer"},
                "button": {
                    "type": "string",
                    "enum": ["left", "right", "middle"],
                    "default": "left",
                },
            },
            "required": ["x", "y"],
            "additionalProperties": False,
        },
    },
    {
        "name": "move",
        "description": "Moves the mouse to (x, y) in screenshot pixels without clicking.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "x": {"type": "integer"},
                "y": {"type": "integer"},
            },
            "required": ["x", "y"],
            "additionalProperties": False,
        },
    },
    {
        "name": "scroll",
        "description": "Turns the mouse wheel (positive scrolls up).",
        "inputSchema": {
            "type": "object",
            "properties": {"amount": {"type": "number"}},
            "required": ["amount"],
            "additionalProperties": False,
        },
    },
    {
        "name": "key",
        "description": (
            "Presses, releases, or taps a key by its binding name (a-z, 0-9, f1-f24, num_0-num_9, "
            "page_up, left, ctrl, shift, alt, esc, enter, backspace, del, space, tab)."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "action": {
                    "type": "string",
                    "enum": ["tap", "press", "release"],
                    "default": "tap",
                },
            },
            "required": ["name"],
            "additionalProperties": False,
        },
    },
    {
        "name": "type_text",
        "description": "Types text into the focused field of the interface.",
        "inputSchema": {
            "type": "object",
            "properties": {"text": {"type": "string"}},
            "required": ["text"],
            "additionalProperties": False,
        },
    },
    {
        "name": "command",
        "description": (
            "Sends a simulation command by name (e.g. mastercontrollerincrease, "
            "independentbrakeincrease, reverserincrease). Tap holds for at least 0.15 s."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "name": {"type": "string"},
                "param1": {"type": "number", "default": 0.0},
                "param2": {"type": "number", "default": 0.0},
                "hold": {"type": "number", "default": 0.0},
                "action": {
                    "type": "string",
                    "enum": ["tap", "press", "release"],
                    "default": "tap",
                },
            },
            "required": ["name"],
            "additionalProperties": False,
        },
    },
    {
        "name": "camera",
        "description": "Moves the free camera to world coordinates (x, y, z) in driver mode.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "x": {"type": "number"},
                "y": {"type": "number"},
                "z": {"type": "number"},
            },
            "required": ["x", "y", "z"],
            "additionalProperties": False,
        },
    },
    {
        "name": "log",
        "description": "Returns the last lines of the simulator log, optionally filtered by text.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "lines": {"type": "integer", "default": 60},
                "contains": {"type": ["string", "null"], "default": None},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "vehicle",
        "description": "Returns the current controlled vehicle state snapshot.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "simulation",
        "description": "Returns the current simulation state snapshot.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "frame_times",
        "description": "Returns the latest frame and pass timing measurements.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
    {
        "name": "read_value",
        "description": "Reads a single named diagnostic value (e.g. vehicle.speed_kmh, picking).",
        "inputSchema": {
            "type": "object",
            "properties": {"key": {"type": "string"}},
            "required": ["key"],
            "additionalProperties": False,
        },
    },
    {
        "name": "wait",
        "description": (
            "Waits without blocking the simulator either for a number of frames (`frames`) or "
            "until `key` satisfies `op` against `expected`."
        ),
        "inputSchema": {
            "type": "object",
            "properties": {
                "frames": {"type": ["integer", "null"], "default": None},
                "key": {"type": ["string", "null"], "default": None},
                "op": {
                    "type": ["string", "null"],
                    "enum": ["==", "!=", "<", "<=", ">", ">=", "contains", None],
                    "default": None,
                },
                "expected": {"default": None},
                "timeout": {"type": "number", "default": 10.0},
            },
            "additionalProperties": False,
        },
    },
    {
        "name": "quit",
        "description": "Requests a clean shutdown of the running simulator.",
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": False},
    },
]

INSTRUCTIONS = (
    "Sees and drives a running RuSzyna simulator. Take a screenshot first: the x and y of click "
    "and move are pixels of the screenshot. In the cab mouse tools switch picking mode on "
    "(state.picking), so the mouse clicks cab controls without turning the view; turn the view "
    "with command viewturn <dx> <dy>. Simulation commands (command) drive the vehicle directly."
)


class McpServer:
    """Minimal JSON-RPC 2.0 MCP server over newline-delimited stdio."""

    def __init__(self, channel: Channel):
        self.channel = channel

    def call_tool(self, name: str, arguments: dict[str, Any] | None = None) -> dict[str, Any]:
        args = arguments or {}
        try:
            content = self._dispatch_tool(name, args)
            return {"content": content, "isError": False}
        except SimulatorError as error:
            return {"content": [{"type": "text", "text": str(error)}], "isError": True}
        except (KeyError, TypeError, ValueError, OverflowError) as error:
            return {"content": [{"type": "text", "text": f"invalid arguments: {error}"}], "isError": True}

    def _dispatch_tool(self, name: str, args: dict[str, Any]) -> list[dict[str, Any]]:
        if name == "state":
            return [{"type": "text", "text": json.dumps(self.channel.ask("state"))}]
        if name == "screenshot":
            png_bytes = self.channel.screenshot()
            return [
                {
                    "type": "image",
                    "data": base64.b64encode(png_bytes).decode("ascii"),
                    "mimeType": "image/png",
                }
            ]
        if name == "click":
            self.channel.click(int(args["x"]), int(args["y"]), _one_of(args, "button", "left", BUTTONS))
            return [{"type": "text", "text": "clicked"}]
        if name == "move":
            self.channel.ask("mouse", int(args["x"]), int(args["y"]))
            return [{"type": "text", "text": "moved"}]
        if name == "scroll":
            self.channel.ask("wheel", float(args["amount"]))
            return [{"type": "text", "text": "scrolled"}]
        if name == "key":
            action = _one_of(args, "action", "tap", ACTIONS)
            key_name = str(args["name"])
            self.channel.ask(action, key_name)
            return [{"type": "text", "text": f"{action} {key_name}"}]
        if name == "type_text":
            self.channel.ask("type", str(args["text"]))
            return [{"type": "text", "text": "typed"}]
        if name == "command":
            cmd_name = str(args["name"])
            param1 = float(args.get("param1", 0.0))
            param2 = float(args.get("param2", 0.0))
            action = _one_of(args, "action", "tap", ACTIONS)
            if action != "tap":
                self.channel.ask("command", cmd_name, param1, param2, action)
                return [{"type": "text", "text": f"{action} {cmd_name}"}]
            hold = min(max(float(args.get("hold", 0.0)), SHORTEST_HOLD), LONGEST_HOLD)
            self.channel.ask("command", cmd_name, param1, param2, "press")
            try:
                time.sleep(hold)
            finally:
                self.channel.ask("command", cmd_name, param1, param2, "release")
            text = f"sent {cmd_name}" if hold == SHORTEST_HOLD else f"held {cmd_name} for {hold} s"
            return [{"type": "text", "text": text}]
        if name == "camera":
            self.channel.ask("camera", float(args["x"]), float(args["y"]), float(args["z"]))
            return [{"type": "text", "text": "moved the camera"}]
        if name == "log":
            lines = int(args.get("lines", 60))
            contains = args.get("contains")
            text = self.channel.log(lines, None if contains is None else str(contains))
            return [{"type": "text", "text": text}]
        if name == "vehicle":
            return [{"type": "text", "text": json.dumps(self.channel.ask("vehicle"))}]
        if name == "simulation":
            return [{"type": "text", "text": json.dumps(self.channel.ask("simulation"))}]
        if name == "frame_times":
            return [{"type": "text", "text": json.dumps(self.channel.ask("frame_times"))}]
        if name == "read_value":
            return [{"type": "text", "text": json.dumps(self.channel.ask("value", str(args["key"])))}]
        if name == "wait":
            timeout = float(args.get("timeout", 10.0))
            frames = args.get("frames")
            if frames is not None:
                # giving up earlier would close the connection, and with it let go of what is held
                reply = self.channel.ask("wait", "frames", int(frames), timeout=LONGEST_WAIT + WAIT_MARGIN)
                return [{"type": "text", "text": json.dumps(reply)}]
            key = args.get("key")
            op = args.get("op")
            if not key or not op or "expected" not in args or args["expected"] is None:
                raise ValueError("wait requires either `frames` or (`key`, `op`, `expected`)")
            expected = args["expected"]
            expected_token = json.dumps(expected) if isinstance(expected, (bool, int, float)) else str(expected)
            reply = self.channel.ask(
                "wait",
                str(key),
                str(op),
                expected_token,
                timeout,
                timeout=max(self.channel.timeout, min(timeout, LONGEST_WAIT) + WAIT_MARGIN),
            )
            return [{"type": "text", "text": json.dumps(reply)}]
        if name == "quit":
            self.channel.ask("quit")
            return [{"type": "text", "text": "quit requested"}]
        raise SimulatorError(f"unknown tool: {name}")

    def handle_message(self, message: dict[str, Any]) -> dict[str, Any] | None:
        method = message.get("method")
        req_id = message.get("id")
        params = message.get("params") or {}

        # JSON-RPC notifications (no "id") receive no response.
        if req_id is None:
            return None
        if not isinstance(params, dict):
            return _rpc_error(req_id, -32602, "`params` must be an object")

        if method == "initialize":
            client_version = params.get("protocolVersion") or PROTOCOL_VERSION
            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": {
                    "protocolVersion": client_version,
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": SERVER_NAME, "version": SERVER_VERSION},
                    "instructions": INSTRUCTIONS,
                },
            }
        if method == "ping":
            return {"jsonrpc": "2.0", "id": req_id, "result": {}}
        if method == "tools/list":
            return {"jsonrpc": "2.0", "id": req_id, "result": {"tools": TOOLS}}
        if method == "tools/call":
            tool_name = params.get("name")
            if not isinstance(tool_name, str):
                return _rpc_error(req_id, -32602, "tools/call requires string parameter `name`")
            arguments = params.get("arguments")
            if arguments is not None and not isinstance(arguments, dict):
                return _rpc_error(req_id, -32602, "tools/call `arguments` must be an object")
            return {
                "jsonrpc": "2.0",
                "id": req_id,
                "result": self.call_tool(tool_name, arguments),
            }
        return _rpc_error(req_id, -32601, f"method not found: {method}")

    def serve_stdio(self, stdin: TextIO | None = None, stdout: TextIO | None = None) -> None:
        in_stream = sys.stdin if stdin is None else stdin
        out_stream = sys.stdout if stdout is None else stdout
        for raw_line in in_stream:
            line = raw_line.strip()
            if not line:
                continue
            try:
                message = json.loads(line)
            except json.JSONDecodeError:
                response = _rpc_error(None, -32700, "parse error")
                out_stream.write(json.dumps(response) + "\n")
                out_stream.flush()
                continue
            if not isinstance(message, dict):
                response = _rpc_error(None, -32600, "invalid request")
                out_stream.write(json.dumps(response) + "\n")
                out_stream.flush()
                continue
            response = self.handle_message(message)
            if response is not None:
                out_stream.write(json.dumps(response) + "\n")
                out_stream.flush()


BUTTONS = ("left", "right", "middle")
ACTIONS = ("tap", "press", "release")


def _one_of(args: dict[str, Any], name: str, usual: str, known: tuple[str, ...]) -> str:
    """An argument with few values. It becomes a word of a line, so any other text would be another command."""
    value = args.get(name, usual)
    if value not in known:
        raise ValueError(f"{name} is one of {', '.join(known)}, not {value!r}")
    return value


def _rpc_error(req_id: Any, code: int, message: str) -> dict[str, Any]:
    return {
        "jsonrpc": "2.0",
        "id": req_id,
        "error": {"code": code, "message": message},
    }


def make_server(channel: Channel) -> McpServer:
    """Creates an MCP server wrapping a diagnostic channel."""
    return McpServer(channel)


def main(argv: list[str] | None = None) -> None:
    parser = argparse.ArgumentParser(description="MCP server for the RuSzyna diagnostic channel")
    parser.add_argument(
        "--port",
        type=int,
        default=int(os.environ.get("RUSZYNA_DIAGNOSTICS_PORT", DEFAULT_PORT)),
        help="Loopback port of the RuSzyna diagnostic channel",
    )
    parser.add_argument(
        "--token",
        default=os.environ.get("RUSZYNA_DIAGNOSTICS_TOKEN"),
        help="Authentication token for the RuSzyna diagnostic channel",
    )
    parser.add_argument(
        "--timeout",
        type=float,
        default=5.0,
        help="Socket timeout in seconds",
    )
    args = parser.parse_args(argv)
    # MCP is UTF-8 with bare line feeds; Windows would read and write in the code page of the system
    sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    sys.stdout.reconfigure(encoding="utf-8", newline="\n")
    channel = Channel(args.port, token=args.token, timeout=args.timeout)
    try:
        make_server(channel).serve_stdio()
    finally:
        channel.close()


if __name__ == "__main__":
    main()
