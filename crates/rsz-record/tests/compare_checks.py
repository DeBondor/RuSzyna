# SPDX-License-Identifier: MPL-2.0
"""Makes up runs and lets the runner of the original judge them, for the test `the_same_as_the_original`.

    python -B compare_checks.py FOLDER_OF_THE_CPP FOLDER_TO_WRITE_TO [COUNT]
"""
import json
import math
import random
import struct
import sys
from pathlib import Path

cpp, out = Path(sys.argv[1]), Path(sys.argv[2])
count = int(sys.argv[3]) if len(sys.argv) > 3 else 300
sys.path.insert(0, str(cpp / "tests/scenarios"))
import run  # noqa: E402

rng = random.Random(7)
pick = rng.choice
near = lambda value, spread=0.3: round(value * rng.uniform(1 - spread, 1 + spread), 2)


def tape():
    """The lines of a physics log: a train which moves off, stops, slips and brakes at random."""
    lines, t, v, goal, slip, trac, brake, indep = ["header"], 0.0, 0.0, 0.0, 0, 0.0, 0.0, 0.0
    old = rng.random() < 0.1
    for _ in range(rng.randint(3, 60) * 20):
        if rng.random() < 0.02:
            goal = pick([0.0, 0.0, 0.0, 30.0, 60.0, 90.0, -2.0])
            trac = pick([0.0, 80000.0, 150000.0])
            brake = pick([0.0, 0.0, 1.5])
            indep = pick([0.0, 0.0, 0.5, 1.0])
        slip = pick([0, 1]) if rng.random() < 0.01 else slip
        v += max(-1.0, min(1.0, goal - v))
        row = [t, abs(v) * (1.2 if slip else 1), 0, 0, 0, trac, 0, 0, brake * rng.random() * 2, 4.5, 0]
        text = " ".join(f"{x:.4f}" for x in row) + f" {int(trac / 1e4)} 0 {brake:.4f} {indep:.4f} 1 none 0.0 0.0 0 {slip}"
        text += " 50.0 45.0 50.0 40.0" + ("" if old else f" {v:.4f}")
        lines.append(text)
        t += 0.05
    lines.append("12.0 1.0")
    return "\n".join(lines)


def row_checks(rows):
    end, way = rows[-1][0], max(run._distances(rows)[-1], 1.0)
    top = max(r[1] for r in rows)
    speed = lambda: round(rng.uniform(0, top * 1.1), 1)
    slow = lambda: pick([0.0, 0.5, 1.0, 5.0])
    span = sorted(round(rng.uniform(0, way * 1.1), 1) for _ in range(2))
    maybe = lambda key, value: {key: value} if rng.random() < 0.5 else {}
    return [
        {"type": "starts", "min_speed": speed(), "within": near(end / 2), **maybe("after", near(end / 6))},
        {"type": "max_speed", "limit": near(top), "tolerance": 1},
        {"type": "brakes", "min_pressure": near(2.5), **maybe("moving_speed", speed())},
        {"type": "train_brake_alone", "min_applications": pick([0, 1, 2])},
        {"type": "stops", "moving_speed": speed(), "stop_speed": slow(), "hold": pick([0, 1, 3]), **maybe("nth", 2),
         **maybe("min_distance", span[0]), **maybe("max_distance", span[1]), **maybe("max_time", near(end))},
        {"type": "stays_stopped", "moving_speed": speed(), "stop_speed": slow()},
        {"type": "distance", **maybe("min", near(way)), "max": near(way)},
        {"type": "slips", **maybe("within", near(end / 2))},
        {"type": "slip_clears", "moving_speed": speed(), "stop_speed": slow(), "within": pick([0, 1, 5])},
        {"type": "holds_still", "moving_speed": speed(), "stop_speed": slow(), "max_distance": near(way / 2)},
        {"type": "ends_moving", "min_speed": near(max(rows[-1][1], 0.1))},
        {"type": "keeps_moving", "moving_speed": speed(), "min_speed": slow(), "from_distance": span[0], "until_distance": span[1]},
        {"type": "starts_again", "after": near(end / 3), "min_speed": pick([5, 20]), "within": near(end / 3),
         **maybe("max_rollback", pick([0.1, 1.0, 5.0]))},
        {"type": "traction", "from_distance": span[0], "to_distance": span[1], **maybe("reaches", pick([80, 81, 150])),
         **maybe("at_most", pick([0, 80, 150])), **maybe("at_least", pick([0, 80]))},
        {"type": "master_controller", "from_distance": span[0], "to_distance": span[1], "at_most": pick([0, 8, 15])},
        {"type": "traction_power", "max_kw": near(1500, 0.9), **maybe("min_peak_kw", near(700, 0.9))},
    ]


class Box:
    """Writes a black box as docs/blackbox_doc.md has it."""

    def __init__(self):
        self.data = b"EU07BBX\0" + struct.pack("<HH", 1, 0)

    def add(self, kind, content):
        self.data += struct.pack("<BI", kind, len(content)) + content


def text(value):
    return bytes([len(value)]) + value.encode()


def recording():
    """Four vehicles on two tracks joined by a switch, coupled and parted, driven, left alone and derailed at random."""
    box = Box()
    lines = [
        (0, "a", 0, 0, [(0, 0), (0, 50), (0, 100)]), (1, "sw", 1, 0, [(0, 100), (0, 130)]),
        (1, "sw", 1, 1, [(0, 100), (2, 115), (4, 130)]), (2, "b", 0, 0, [(0, 130), (0, 400)]), (3, "", 0, 0, [(4, 130), (4, 400)]),
    ]
    for number, name, kind, way, points in lines:
        content = struct.pack("<I", number) + text(name) + struct.pack("<BBBI", kind, way, 1, len(points))
        box.add(0x10, content + b"".join(struct.pack("<3f", x, 0, z) for x, z in points))
    names = ["Loco", "loco_1", "loco_2", "far"]
    for number, name in enumerate(names, 1):
        box.add(0x12, struct.pack("<I", number) + text(name) + text("t") + text("") + struct.pack("<ffB", 15, 3, 1))
    held = {}

    def couple(t, vehicle, side, other):
        before = held.get((vehicle, side), 0)
        flags = lambda o: 3 if o else 0
        box.add(0x37, struct.pack("<dIBIBBBI3d", t, vehicle, side, other, 0, flags(other), flags(before), before, 0, 0, 0))
        held[(vehicle, side)] = other

    for vehicle in (1, 2):
        if rng.random() < 0.5:
            couple(0.0, vehicle, 1, vehicle + 1)
    drivers = {n: pick([0, 1, 2]) for n in range(1, 5)}
    z = {n: 200.0 - 18 * n for n in range(1, 5)}
    v = pick([10.0, 0.0, -8.0])
    off = {n: 0.0 for n in range(1, 5)}
    side = {n: 0.0 for n in range(1, 5)}
    for second in range(rng.randint(5, 150)):
        t = float(second)
        if rng.random() < 0.08:
            v = pick([0.0, 0.0, 0.0, 10.0, -8.0])
        states = []
        for n in range(1, 5):
            if rng.random() < 0.02:
                drivers[n] = pick([0, 1, 2])
            if rng.random() < 0.002:
                off[n] = pick([0.3, 0.9])
            if rng.random() < 0.004:
                side[n] = 4.0 - side[n]
            z[n] = max(5.0, min(395.0, z[n] + v))
            x = side[n] * max(0.0, min(1.0, (z[n] - 100) / 30)) + off[n]
            if v or second % 60 == 0 or rng.random() < 0.3:
                states.append(struct.pack("<I3fffB", n, x, 0, z[n], 0, v * 3.6, drivers[n]))
        if states:
            box.add(0x21, struct.pack("<dBI", t, second % 60 == 0, len(states)) + b"".join(states))
        if rng.random() < 0.05:
            vehicle = pick([1, 2])
            couple(t, vehicle, 1, 0 if held.get((vehicle, 1), 0) else vehicle + 1)
    for n in range(1, 5):
        if rng.random() < 0.6:
            for phase in (2, 0, 1)[: pick([1, 2, 3, 3, 3])]:
                values = (t + phase, n, phase, pick([1, 2, 5]), rng.uniform(-9, 9), 0, rng.uniform(-9, 9), rng.uniform(-3.1, 3.1),
                          40, rng.uniform(-9, 9), 1.5, rng.uniform(0, 60), pick([0, 1]))
                box.add(0x38, struct.pack("<dIBB3dfffffB", *values) + b"\x06" + text("t"))
    box.add(0x3F, struct.pack("<d", t))
    return box.data


def box_checks():
    vehicle = lambda: pick(["loco", "LOCO_1", "loco_2", "far", "far", "nobody"] if rng.random() < 0.2 else ["loco", "loco_1", "loco_2"])
    maybe = lambda key, value: {key: value} if rng.random() < 0.3 else {}
    checks = []
    for _ in range(3):
        checks += [
            {"type": "couples", "vehicle": vehicle(), "other": vehicle()},
            {"type": "parts", "vehicle": vehicle(), "other": vehicle(), **maybe("before", 40)},
            {"type": "driver_changes", "vehicle": vehicle(), "to": pick(["none", "ai", "user"]), **maybe("after", 10), **maybe("before", 90)},
            {"type": "stops_driverless", "vehicle": vehicle(), "min_speed": pick([0, 5, 30]), "within": pick([1, 10, 60]),
             "hold": pick([0, 5, 60]), **maybe("max_creep", 100), **maybe("min_deceleration", 0.5), **maybe("max_deceleration", 1.0)},
            {"type": "moves", "vehicle": vehicle(), "min_speed": pick([20, 30]), **maybe("direction", "rear")},
            {"type": "leaves_track", "vehicle": vehicle(), **maybe("cause", "overturned"), **maybe("min_offset", 3),
             **maybe("max_offset", 6), **maybe("min_distance", 20), **maybe("max_distance", 40), **maybe("lying", True)},
            {"type": "derails_at", "vehicle": vehicle(), "point": [0, 0], "max_distance": pick([5, 8])},
            {"type": "consist_folds", "vehicles": "loco, loco_1,loco_2, far", "min_bend": pick([10, 30, 60]),
             **maybe("min_folds", 2), **maybe("alternate", True), **maybe("both_sides", True)},
            {"type": "on_track", "vehicles": pick(["loco", "LOCO_", "far", "x"]), **maybe("max_offset", 1.0),
             **maybe("max_detour", 100.0), **maybe("exclude", "loco_2")},
        ]
    return checks


def judge(checks, table, evidence):
    judged = []
    for check in checks:
        params = {key: value for key, value in check.items() if key != "type"}
        passed, detail = table[check["type"]](evidence, **params)
        judged.append({"check": check, "passed": bool(passed), "detail": detail})
    return judged


out.mkdir(parents=True, exist_ok=True)
runs = []
for number in range(count):
    (out / f"{number}.dat").write_text(tape(), encoding="ascii")
    (out / f"{number}.blackbox").write_bytes(recording())
    rows = run.read_physicslog(out / f"{number}.dat")
    box = run.read_blackbox(out / f"{number}.blackbox")
    checks = judge(row_checks(rows), run.CHECKS, rows) + judge(box_checks(), run.BLACKBOX_CHECKS, box)
    runs.append({"name": str(number), "checks": checks})
(out / "runs.json").write_text(json.dumps(runs), encoding="utf-8")
total = {}
for one in runs:
    for check in one["checks"]:
        both = total.setdefault(check["check"]["type"], [0, 0])
        both[check["passed"]] += 1
print("failed and passed of each type:", total)
