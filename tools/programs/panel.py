# SPDX-License-Identifier: MPL-2.0
"""A small program beside RuSzyna: shows the speed and the brake pipe, lists the signals, and gives commands.

First let other programs in: Pause, Devices, Other programs. That page names the file with the word.

    python panel.py --token-file C:/.../programs-token.txt                      # the gauges, until Ctrl+C
    python panel.py --token-file ... --signals                                  # what the signals show
    python panel.py --token-file ... --command batterytoggle
    python panel.py --token-file ... --command independentbrakeset --value 0.5

What can be said is described in crates/rsz-app/src/devices/programs/README.md.
"""

import argparse
import json
import socket
import sys


class Game:
    """The connection: an object of JSON to a line, both ways."""

    def __init__(self, port, token):
        self.socket = socket.create_connection(("127.0.0.1", port), timeout=20)
        self.lines = self.socket.makefile("r", encoding="utf-8", newline="\n")
        self.number = 0
        self.ask("hello", token=token, name="panel.py")

    def say(self, what, **fields):
        self.number += 1
        line = {"id": self.number, "do": what, **fields}
        self.socket.sendall((json.dumps(line) + "\n").encode("utf-8"))
        return self.number

    def hear(self):
        line = self.lines.readline()
        if not line:
            raise ConnectionError("the game shut the door")
        return json.loads(line)

    def ask(self, what, **fields):
        """Asks, and waits for the answer. What is told meanwhile is passed over."""
        number = self.say(what, **fields)
        while True:
            heard = self.hear()
            if heard.get("id") == number:
                if not heard["ok"]:
                    raise RuntimeError(f"{heard['error']}: {heard['text']}")
                return heard


def gauges(game):
    game.ask("watch", what=["drive", "events"], every=0.2)
    while True:
        heard = game.hear()
        if heard.get("tell") == "events":
            print(f"\nevent {heard['events']['name']}")
        elif heard.get("tell") == "drive":
            drive = heard["drive"]
            if drive is None:
                text = "nobody drives"
            else:
                lamps = [name for name in ("shp", "alerter", "line_breaker", "wheelslip") if drive[name]]
                text = (
                    f"{drive['vehicle']}  {drive['velocity']:5.1f} km/h  "
                    f"pipe {drive['pipe_pressure']:4.2f} bar  {' '.join(lamps)}"
                )
            print(f"\r{text:<78}", end="", flush=True)


def main():
    words = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    words.add_argument("--port", type=int, default=40755)
    words.add_argument("--token-file", required=True, help="programs-token.txt in the folder of the settings")
    words.add_argument("--signals", action="store_true", help="list the signals")
    words.add_argument("--command", help="a command, as `commands` lists them")
    words.add_argument("--value", type=float, help="the position for a command which takes one")
    words = words.parse_args()

    with open(words.token_file, encoding="utf-8") as file:
        game = Game(words.port, file.read().strip())
    if words.signals:
        for signal in game.ask("get", what="signals")["signals"]:
            speed = "" if signal["speed"] is None else f" {signal['speed']:.0f} km/h"
            print(f"{signal['name']}: {signal['aspect']}{speed}")
    elif words.command:
        value = {} if words.value is None else {"value": words.value}
        game.ask("command", name=words.command, **value)
    else:
        gauges(game)


if __name__ == "__main__":
    try:
        main()
    except KeyboardInterrupt:
        print()
    except (OSError, RuntimeError, ValueError) as error:
        sys.exit(str(error))
