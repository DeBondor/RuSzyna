// SPDX-License-Identifier: MPL-2.0
//! The inside of the TEK-4: the cabs with everything the driver uses, and the machine room between them.

use super::dials::{self, FACES, SWEEP};
use super::loco::{DOOR, FLOOR, PARTITION, WIDE, WINDOW};
use crate::image::{Image, solid};
use crate::math::{V3, cos, num, rad, sin, v};
use crate::mesh::{Model, Paint, Part, Pivot, Wall};
use crate::palette::{cell, paint};
use std::fmt::Write;

/// The texture of the cab.
pub const TEXTURE: &str = "kabina";
/// That of the screen while no script draws on it: dark.
pub const SCREEN_TEXTURE: &str = "ekran";
/// The submodel of the screen, and the script which draws on it.
pub const SCREEN: &str = "ekran";
pub const SCRIPT: (&str, &str) = ("ekran.lua", include_str!("ekran.lua"));
/// The inner side of the walls, the ceiling, and the way from the cab into the machine room.
const INNER: f64 = WIDE - 0.08;
const CEILING: f64 = 3.38;
const PASSAGE: (f64, f64, f64) = (-1.18, -0.42, 3.35);
/// The desk: its edge towards the driver, its top, and the upper edge of the panel with the instruments.
const DESK: (f64, f64) = (6.45, 2.16);
const PANEL: (V3, V3) = (v(0.0, 6.86, 2.16), v(0.0, 7.10, 2.47));
/// The driver sits here; the eyes of who sits and of who stands.
pub const SEAT: (f64, f64) = (0.65, 5.97);
pub const EYES_SITTING: V3 = v(0.65, 6.05, 2.72);
pub const EYES_STANDING: V3 = v(0.65, 5.75, 3.10);

/// How the `.mmd` moves a part of the cab.
#[derive(Clone, Copy, Debug)]
enum Moves {
    /// Turns around the axis which points away from the driver, by this part of a full turn for 1.
    Turns(f64),
    /// Goes along the axis which points up from the desk, by so many metres for 1.
    Goes(f64),
    /// A lamp, made of a lit and a dark submodel.
    Lamp,
}

/// Something in the cab which the game moves or lights.
struct Device {
    /// The word of the `.mmd`.
    word: &'static str,
    name: String,
    moves: Moves,
}

fn own(name: &str) -> Part {
    Part::new(name, TEXTURE)
}

/// The walls, the floor, the ceiling and the furniture of the front cab.
fn room(name: &str) -> Vec<Part> {
    let mut p = own(name);
    let wall = paint(cell::PANEL);
    let lower = [(0.0, paint(cell::DESK)), (0.65, wall)];
    let up = v(0.0, 0.0, CEILING - FLOOR);
    let back = PARTITION + 0.03;
    let long = 7.0 - back;
    // the sides, seen from inside
    let turned = |o: [f64; 4]| [7.0 - o[2], o[1], 7.0 - o[0], o[3]];
    let ahead = |o: [f64; 4]| [o[0] - back, o[1], o[2] - back, o[3]];
    let door = [DOOR.0, 0.0, DOOR.1, DOOR.2 - FLOOR];
    let window = [WINDOW[0], WINDOW[1] - FLOOR, WINDOW[2], WINDOW[3] - FLOOR];
    for (corner, across, openings) in [
        (
            v(INNER, 7.0, FLOOR),
            v(0.0, -long, 0.0),
            [turned(door), turned(window)],
        ),
        (
            v(-INNER, back, FLOOR),
            v(0.0, long, 0.0),
            [ahead(door), ahead(window)],
        ),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &openings,
            bands: &lower,
            reveal: 0.05,
            frame: paint(cell::DARK_GREY),
        });
    }
    // the front: under the windows, around them, and the corners
    p.wall(&Wall {
        corner: v(-1.2, 7.33, FLOOR),
        across: v(2.4, 0.0, 0.0),
        up: v(0.0, 0.0, 2.25 - FLOOR),
        openings: &[],
        bands: &[(0.0, paint(cell::DESK))],
        reveal: 0.0,
        frame: wall,
    });
    p.wall(&Wall {
        corner: v(-1.2, 7.33, 2.25),
        across: v(2.4, 0.0, 0.0),
        up: v(0.0, -0.3, 1.13),
        openings: &[[0.10, 0.14, 1.14, 1.02], [1.26, 0.14, 2.30, 1.02]],
        bands: &[(0.0, wall)],
        reveal: 0.09,
        frame: wall,
    });
    for side in [-1.0, 1.0] {
        // upright under the edge of the windows, and leaning back above it
        for (z0, y0, z1, y1) in [(FLOOR, 7.33, 2.25, 7.33), (2.25, 7.33, CEILING, 7.03)] {
            let q = [
                v(side * 1.2, y0, z0),
                v(side * INNER, 7.0, z0),
                v(side * INNER, 7.0, z1),
                v(side * 1.2, y1, z1),
            ];
            p.quad(if side > 0.0 { q } else { [q[1], q[0], q[3], q[2]] }, wall);
        }
    }
    p.quad(
        [
            v(-INNER, back, FLOOR),
            v(INNER, back, FLOOR),
            v(INNER, 7.33, FLOOR),
            v(-INNER, 7.33, FLOOR),
        ],
        paint(cell::FLOOR),
    );
    p.quad(
        [
            v(-INNER, 7.1, CEILING),
            v(INNER, 7.1, CEILING),
            v(INNER, back, CEILING),
            v(-INNER, back, CEILING),
        ],
        paint(cell::CEILING),
    );
    vec![p, furniture(&format!("meble_{name}"))]
}

fn furniture(name: &str) -> Part {
    let mut p = own(name);
    let desk = paint(cell::DESK);
    let (edge, top) = DESK;
    let (a, b) = PANEL;
    let far = 7.30;
    // the desk leaves room for the knees of the driver
    for (l, r) in [(-1.26, 0.28), (1.02, 1.30)] {
        p.sides(v(l, edge + 0.05, FLOOR), v(r, far, top - 0.04), "lrb", desk);
    }
    p.sides(v(0.28, 7.0, FLOOR), v(1.02, far, top - 0.04), "b", desk);
    p.sides(
        v(-1.28, edge, top - 0.04),
        v(1.32, a.y, top),
        "lrbtd",
        paint(cell::GREY),
    );
    let x = |p: V3, x: f64| v(x, p.y, p.z);
    p.quad([x(a, -1.28), x(a, 1.32), x(b, 1.32), x(b, -1.28)], desk);
    p.quad(
        [x(b, -1.28), x(b, 1.32), v(1.32, far, b.z), v(-1.28, far, b.z)],
        paint(cell::BLACK),
    );
    p.sides(v(-1.28, a.y, a.z - 0.05), v(1.32, far, b.z), "lr", desk);
    for seat in [SEAT, (-0.75, SEAT.1)] {
        chair(&mut p, seat);
    }
    // a cupboard and a fire extinguisher at the back wall, flat enough to pass behind the seats
    let back = PARTITION + 0.03;
    p.sides(
        v(-0.30, back, FLOOR),
        v(0.35, back + 0.12, 2.5),
        "lrft",
        paint(cell::PANEL),
    );
    let bottle = v(0.47, back + 0.08, 1.75);
    p.knob(
        bottle,
        bottle + v(0.0, 0.0, 0.45),
        (0.07, 0.07),
        8,
        paint(cell::RED),
    );
    p
}

fn chair(p: &mut Part, (x, y): (f64, f64)) {
    let (cloth, steel) = (paint(cell::SEAT), paint(cell::DARK_GREY));
    p.knob(v(x, y, FLOOR), v(x, y, FLOOR + 0.42), (0.16, 0.05), 8, steel);
    p.block(
        v(x - 0.24, y - 0.22, FLOOR + 0.42),
        v(x + 0.24, y + 0.24, FLOOR + 0.50),
        cloth,
    );
    p.block(
        v(x - 0.23, y - 0.29, FLOOR + 0.52),
        v(x + 0.23, y - 0.21, FLOOR + 1.12),
        cloth,
    );
    p.block(
        v(x - 0.03, y - 0.27, FLOOR + 0.40),
        v(x + 0.03, y - 0.23, FLOOR + 0.55),
        steel,
    );
}

/// The door between the cab and the machine room, whose frame is part of the partition.
fn passage_door(name: &str, sign: f64) -> Part {
    let mut p = own(name);
    let (l, r, top) = PASSAGE;
    let y = sign * PARTITION;
    p.block(v(l, y - 0.02, FLOOR), v(r, y + 0.02, top), paint(cell::GREY));
    p.block(
        v(r - 0.12, y - 0.05, 2.45),
        v(r - 0.06, y + 0.05, 2.48),
        paint(cell::STEEL),
    );
    p
}

/// The wall between a cab and the machine room, seen from both sides.
fn partition(p: &mut Part, sign: f64) {
    let y = sign * PARTITION;
    let (l, r, top) = PASSAGE;
    let up = v(0.0, 0.0, CEILING - FLOOR);
    let bands = [(0.0, paint(cell::PANEL))];
    for (corner, across, opening) in [
        (
            v(-INNER, y - 0.03, FLOOR),
            v(2.0 * INNER, 0.0, 0.0),
            [l + INNER, 0.0, r + INNER, top - FLOOR],
        ),
        (
            v(INNER, y + 0.03, FLOOR),
            v(-2.0 * INNER, 0.0, 0.0),
            [INNER - r, 0.0, INNER - l, top - FLOOR],
        ),
    ] {
        p.wall(&Wall {
            corner,
            across,
            up,
            openings: &[opening],
            bands: &bands,
            reveal: 0.03,
            frame: paint(cell::DARK_GREY),
        });
    }
}

/// The inside as it is seen from outside and walked through: both cabs without instruments, and the machine room.
pub fn interior() -> Model {
    let mut parts = room("cab1");
    for mut p in room("cab2") {
        p.half_turn();
        parts.push(p);
    }
    let mut p = own("cab0");
    let end = PARTITION - 0.03;
    let level =
        |l: f64, r: f64, from: f64, to: f64, z: f64| [v(l, from, z), v(r, from, z), v(r, to, z), v(l, to, z)];
    // the floor goes up to those of the cabs, through the doors, but not under the cabinets, where nobody can stand
    let (edge, last) = (PARTITION + 0.03, 4.4);
    for (r, from, to) in [(INNER, -edge, -last), (-0.28, -last, last), (INNER, last, edge)] {
        p.quad(level(-INNER, r, from, to, FLOOR), paint(cell::DARK_GREY));
    }
    let c = level(-INNER, INNER, -end, end, CEILING);
    p.quad([c[3], c[2], c[1], c[0]], paint(cell::PANEL));
    p.sides(
        v(-0.28, -last, FLOOR),
        v(INNER, last, CEILING),
        "l",
        paint(cell::BLACK),
    );
    p.sides(
        v(INNER, -end, FLOOR),
        v(INNER + 0.01, end, CEILING),
        "l",
        paint(cell::PANEL),
    );
    p.sides(
        v(-INNER - 0.01, -end, FLOOR),
        v(-INNER, end, CEILING),
        "r",
        paint(cell::PANEL),
    );
    partition(&mut p, 1.0);
    partition(&mut p, -1.0);
    // cabinets up to the ceiling on the right, the corridor on the left
    for (from, to, colour) in [
        (-4.4, -2.6, cell::GREY),
        (-2.4, -0.6, cell::LIGHT_GREY),
        (-0.4, 1.2, cell::GREEN),
        (1.4, 2.8, cell::LIGHT_GREY),
        (3.0, 4.4, cell::GREY),
    ] {
        p.sides(v(-0.30, from, FLOOR), v(INNER, to, CEILING), "lfb", paint(colour));
        p.block(
            v(-0.33, from + 0.15, 2.2),
            v(-0.30, to - 0.15, 2.7),
            paint(cell::DARK_GREY),
        );
    }
    p.knob(
        v(-0.34, -4.6, 2.35),
        v(-0.34, 4.6, 2.35),
        (0.018, 0.018),
        6,
        paint(cell::YELLOW),
    );
    parts.push(p);
    parts.push(passage_door("drzwi_maszynowni1", 1.0));
    parts.push(passage_door("drzwi_maszynowni2", -1.0));
    Model::new(parts)
}

/// Up along the panel with the instruments, and into it, away from the driver.
fn panel_axes() -> (V3, V3) {
    let up = (PANEL.1 - PANEL.0).unit();
    (up, up.cross(v(1.0, 0.0, 0.0)).unit())
}

/// A place on the panel, `up` metres from its lower edge.
fn on_panel(x: f64, up: f64) -> V3 {
    let (along, into) = panel_axes();
    v(x, 0.0, 0.0) + PANEL.0 + along * up - into * 0.004
}

/// A device and the parts it consists of.
struct Kit {
    parts: Vec<Part>,
    fixed: Part,
    devices: Vec<Device>,
    /// The faces of the instruments, which the light of the desk lights.
    faces: Vec<([V3; 4], Paint)>,
}

impl Kit {
    fn add(&mut self, word: &'static str, moves: Moves, part: Part) {
        self.devices.push(Device {
            word,
            name: part.name.clone(),
            moves,
        });
        self.parts.push(part);
    }

    /// A round instrument on the panel. `per_unit` is what the game gives for 1 of the scale.
    fn dial(&mut self, word: &'static str, name: &str, face: &str, x: f64, radius: f64, per_unit: f64) {
        let (up, into) = panel_axes();
        let c = on_panel(x, 0.165);
        let side = v(radius, 0.0, 0.0);
        let u = up * radius;
        self.fixed.knob(
            c + into * 0.01,
            c - into * 0.014,
            (radius * 1.06, radius * 1.02),
            20,
            paint(cell::DARK_GREY),
        );
        // the face lies on the closed end of the ring
        let lift = into * -0.016;
        let front = [c - side - u, c + side - u, c + side + u, c - side + u].map(|p| p + lift);
        self.faces.push((front, dials::face(face)));
        let full = FACES.iter().find(|f| f.key == face).map_or(1.0, |f| f.full);
        let c = c - into * 0.02;
        let mut needle = Part::moving(name, TEXTURE, Pivot::facing(c, into, up));
        // at rest it points to the beginning of the scale
        let a = rad(-SWEEP * 0.5);
        let way = side.unit() * sin(a) + up * cos(a);
        let across = side.unit() * cos(a) - up * sin(a);
        needle.tri(
            [
                c - way * (radius * 0.2) - across * 0.004,
                c - way * (radius * 0.2) + across * 0.004,
                c + way * (radius * 0.86),
            ],
            paint(cell::RED),
        );
        needle.knob(
            c + into * 0.002,
            c - into * 0.006,
            (0.008, 0.008),
            8,
            paint(cell::GREY),
        );
        let turn = SWEEP / 360.0 / (full * per_unit);
        self.add(word, Moves::Turns(turn), needle);
    }

    /// A push button on the desk.
    fn button(&mut self, word: &'static str, label: &str, at: V3, colour: u8) {
        self.fixed.knob(
            at,
            at + v(0.0, 0.0, 0.008),
            (0.021, 0.021),
            10,
            paint(cell::DARK_GREY),
        );
        self.label(label, at);
        let mut p = Part::moving(&format!("przycisk_{label}"), TEXTURE, Pivot::at(at));
        p.knob(at, at + v(0.0, 0.0, 0.02), (0.015, 0.014), 10, paint(colour));
        self.add(word, Moves::Goes(-0.009), p);
    }

    /// A switch which is tipped away from the driver to switch on.
    fn switch(&mut self, word: &'static str, label: &str, at: V3) {
        self.fixed
            .knob(at, at + v(0.0, 0.0, 0.01), (0.016, 0.014), 8, paint(cell::STEEL));
        self.label(label, at);
        let pivot = Pivot::facing(at, v(-1.0, 0.0, 0.0), v(0.0, 0.0, 1.0));
        let mut p = Part::moving(&format!("przelacznik_{label}"), TEXTURE, pivot);
        let tip = v(0.0, -sin(rad(22.0)), cos(rad(22.0))) * 0.045;
        p.knob(at, at + tip, (0.005, 0.008), 8, paint(cell::LIGHT_GREY));
        self.add(word, Moves::Turns(44.0 / 360.0), p);
    }

    fn label(&mut self, key: &str, at: V3) {
        let c = at + v(0.0, -0.042, 0.0025);
        let (x, y) = (v(0.048, 0.0, 0.0), v(0.0, 0.0115, 0.0));
        self.fixed
            .quad([c - x - y, c + x - y, c + x + y, c - x + y], dials::label(key));
    }

    /// A lamp on the panel above the instruments.
    fn lamp(&mut self, word: &'static str, name: &str, x: f64, colour: u8) {
        let (_, into) = panel_axes();
        let c = on_panel(x, 0.352);
        for (state, colour) in [("on", colour), ("off", cell::LAMP_OFF)] {
            let mut p = own(&format!("lampka_{name}_{state}"));
            p.shines = state == "on";
            p.knob(
                c + into * 0.005,
                c - into * 0.01,
                (0.014, 0.012),
                8,
                paint(colour),
            );
            self.parts.push(p);
        }
        self.devices.push(Device {
            word,
            name: format!("lampka_{name}"),
            moves: Moves::Lamp,
        });
    }

    /// The faces of the instruments: they are printed, and shine once the light of the desk is on.
    fn light_faces(&mut self) {
        for state in ["on", "off"] {
            let mut p = own(&format!("tarcze_{state}"));
            p.shines = state == "on";
            for (corners, paint) in &self.faces {
                p.disc(*corners, 24, *paint);
            }
            self.parts.push(p);
        }
        self.devices.push(Device {
            word: "i-instrumentlight:",
            name: "tarcze".to_owned(),
            moves: Moves::Lamp,
        });
    }

    /// A handle which turns over the desk: its axis points down into it, away from the driver's hand.
    fn handle(&mut self, word: &'static str, name: &str, at: V3, turn: f64, build: impl Fn(&mut Part)) {
        let pivot = Pivot::facing(at, v(0.0, 0.0, -1.0), v(0.0, 1.0, 0.0));
        let mut p = Part::moving(name, TEXTURE, pivot);
        build(&mut p);
        self.add(word, Moves::Turns(turn), p);
    }
}

/// Everything the driver uses, for the front cab.
fn devices() -> Kit {
    let mut kit = Kit {
        parts: Vec::new(),
        fixed: own("pulpit"),
        faces: vec![(clock_face(), dials::face("clock"))],
        devices: Vec::new(),
    };
    // the game gives pressures in tenths of a megapascal, a tenth of what is written on the scales
    kit.dial("tachometer:", "wsk_predkosc", "speed", 0.73, 0.115, 1.0);
    kit.dial("hvcurrent1:", "wsk_prad", "current", 0.98, 0.085, 1.0);
    kit.dial("hvoltage:", "wsk_napiecie", "voltage", 1.18, 0.085, 1000.0);
    kit.dial("brakepress:", "wsk_cylinder", "cylinder", 0.48, 0.085, 0.1);
    kit.dial("pipepress:", "wsk_przewod", "pipe", 0.28, 0.085, 0.1);
    kit.dial("compressor:", "wsk_zbiornik", "tank", 0.08, 0.085, 0.1);
    kit.dial("lvoltage:", "wsk_bateria", "battery", -0.55, 0.085, 1.0);
    let top = DESK.1;
    let black = paint(cell::BLACK);
    let at = |x: f64, y: f64| v(x, y, top);
    // the main controller is a wheel on a column, the others are levers
    let c = at(0.30, 6.62);
    kit.handle("mainctrl:", "nastawnik_glowny", c, 1.0 / 32.0, |p| {
        p.knob(c, c + v(0.0, 0.0, 0.09), (0.03, 0.025), 10, black);
        for i in 0..10 {
            let rim = |k: i32| {
                let a = rad(36.0 * f64::from(k));
                c + v(sin(a) * 0.12, cos(a) * 0.12, 0.10)
            };
            p.knob(rim(i), rim(i + 1), (0.012, 0.012), 6, black);
        }
        for i in 0..3 {
            let a = rad(120.0 * f64::from(i));
            let end = c + v(sin(a) * 0.12, cos(a) * 0.12, 0.10);
            p.knob(c + v(0.0, 0.0, 0.085), end, (0.01, 0.01), 5, paint(cell::STEEL));
        }
        p.knob(
            c + v(0.0, 0.12, 0.10),
            c + v(0.0, 0.12, 0.15),
            (0.015, 0.017),
            8,
            paint(cell::RED),
        );
    });
    let lever = |c: V3, long: f64, knob: u8| {
        move |p: &mut Part| {
            p.knob(c, c + v(0.0, 0.0, 0.05), (0.022, 0.018), 8, paint(cell::STEEL));
            let end = c + v(0.0, -long, 0.07);
            p.knob(c + v(0.0, 0.0, 0.045), end, (0.009, 0.009), 6, paint(cell::STEEL));
            p.knob(end, end + v(0.0, 0.0, 0.045), (0.014, 0.017), 8, paint(knob));
        }
    };
    let c = at(0.10, 6.60);
    kit.handle("scndctrl:", "bocznik", c, 1.0 / 12.0, lever(c, 0.09, cell::BLUE));
    let c = at(0.52, 6.58);
    kit.handle("dirkey:", "kierunek", c, 1.0 / 9.0, lever(c, 0.07, cell::GREEN));
    let c = at(1.00, 6.64);
    kit.handle(
        "brakectrl:",
        "hamulec_zespolony",
        c,
        1.0 / 18.0,
        lever(c, 0.13, cell::BLACK),
    );
    let c = at(1.20, 6.64);
    kit.handle(
        "localbrake:",
        "hamulec_pomocniczy",
        c,
        0.25,
        lever(c, 0.10, cell::RED),
    );

    for (i, (word, label, colour)) in [
        ("security_reset_bt:", "security", cell::RED),
        ("horn_bt:", "horn", cell::BLACK),
        ("sand_bt:", "sand", cell::YELLOW),
        ("releaser_bt:", "releaser", cell::GREEN),
        ("antislip_bt:", "antislip", cell::BLUE),
    ]
    .into_iter()
    .enumerate()
    {
        kit.button(word, label, at(0.42 + 0.115 * i as f64, 6.80), colour);
    }
    for (i, (word, label, colour)) in [
        ("main_on_bt:", "breaker_close", cell::GREEN),
        ("main_off_bt:", "breaker_open", cell::RED),
        ("stlinoff_bt:", "contactors", cell::ORANGE),
        ("fuse_bt:", "fuse", cell::BLACK),
    ]
    .into_iter()
    .enumerate()
    {
        kit.button(word, label, at(-0.40 + 0.115 * i as f64, 6.53), colour);
    }
    for (i, (word, label)) in [
        ("battery_sw:", "battery"),
        ("pantfront_sw:", "pant_front"),
        ("pantrear_sw:", "pant_rear"),
        ("converter_sw:", "converter"),
        ("compressor_sw:", "compressor"),
        ("trainheating_sw:", "heating"),
        ("door_left_sw:", "door_left"),
        ("door_right_sw:", "door_right"),
        ("upperlight_sw:", "lamp_top"),
        ("leftlight_sw:", "lamp_left"),
        ("rightlight_sw:", "lamp_right"),
        ("leftend_sw:", "end_left"),
        ("rightend_sw:", "end_right"),
        ("cablight_sw:", "cab_light"),
        ("instrumentlight_sw:", "desk_light"),
    ]
    .into_iter()
    .enumerate()
    {
        let (row, column) = (i / 8, i % 8);
        kit.switch(
            word,
            label,
            at(-1.18 + 0.115 * column as f64, 6.80 - 0.11 * row as f64),
        );
    }
    for (i, (word, name, colour)) in [
        ("i-mainbreaker:", "wylacznik", cell::GREEN_LAMP),
        ("i-contactors:", "styczniki", cell::GREEN_LAMP),
        ("i-resistors:", "opory", cell::ORANGE_LAMP),
        ("i-converter:", "przetwornica", cell::GREEN_LAMP),
        ("i-compressor:", "sprezarka", cell::GREEN_LAMP),
        ("i-slippery:", "poslizg", cell::ORANGE_LAMP),
        ("i-motor_ovld:", "nadmiar", cell::RED_LAMP),
        ("i-trainheating:", "ogrzewanie", cell::ORANGE_LAMP),
        ("i-security_aware:", "czuwak", cell::RED_LAMP),
        ("i-security_cabsignal:", "samoczynne", cell::ORANGE_LAMP),
        ("i-door_left:", "drzwi_l", cell::GREEN_LAMP),
        ("i-door_right:", "drzwi_p", cell::GREEN_LAMP),
    ]
    .into_iter()
    .enumerate()
    {
        kit.lamp(word, name, 0.02 + 0.105 * i as f64, colour);
    }
    kit.light_faces();
    kit
}

/// Half of the width of the clock.
const CLOCK: f64 = 0.085;

/// The middle of the clock on the panel.
fn clock_middle() -> V3 {
    on_panel(-0.76, 0.165)
}

/// The corners of its face, which lies on the closed end of its ring.
fn clock_face() -> [V3; 4] {
    let (up, into) = panel_axes();
    let (c, side, u) = (clock_middle(), v(CLOCK, 0.0, 0.0), up * CLOCK);
    [c - side - u, c + side - u, c + side + u, c - side + u].map(|p| p - into * 0.016)
}

/// The screen left of the gauges, in a frame which stands out of the panel.
fn screen() -> [Part; 2] {
    let (up, into) = panel_axes();
    // as wide and as high as the picture of the script, 3 to 2
    let (side, u) = (v(0.165, 0.0, 0.0), up * 0.11);
    let c = on_panel(-0.24, 0.165);
    let around = |by: f64, out: f64| {
        let (side, u, c) = (side * by, u * by, c - into * out);
        [c - side - u, c + side - u, c + side + u, c - side + u]
    };
    let mut frame = own("ramka_ekranu");
    let (back, front) = (around(1.08, 0.0), around(1.08, 0.012));
    let dark = paint(cell::BLACK);
    frame.quad(front, dark);
    for (one, next) in [(0, 1), (1, 2), (2, 3), (3, 0)] {
        frame.quad([back[one], back[next], front[next], front[one]], dark);
    }
    let mut face = Part::new(SCREEN, SCREEN_TEXTURE);
    face.screen = true;
    face.quad(around(1.0, 0.014), Paint::Piece([0.0, 0.0, 1.0, 1.0]));
    [frame, face]
}

/// The picture of the screen while nothing is on it.
pub fn dark_screen() -> Image {
    Image::new(16, 16, solid([6, 8, 10]))
}

/// The model of a cab: the front one is 1.
pub fn cab(number: usize) -> Model {
    let mut parts = room("kabina");
    let mut kit = devices();
    parts.append(&mut kit.parts);
    parts.push(kit.fixed);
    // the clock on the panel
    let (up, into) = panel_axes();
    let (c, r) = (clock_middle(), CLOCK);
    let mut face = own("zegar");
    face.knob(
        c + into * 0.01,
        c - into * 0.014,
        (r * 1.06, r * 1.02),
        20,
        paint(cell::DARK_GREY),
    );
    parts.push(face);
    for (name, long, thick, lift) in [
        ("ClockHhand", 0.55, 0.006, 0.018),
        ("ClockMhand", 0.88, 0.004, 0.020),
    ] {
        let c = c - into * lift;
        let mut hand = Part::moving(name, TEXTURE, Pivot::facing(c, into, up));
        let x = v(thick, 0.0, 0.0);
        let (low, high) = (up * (-0.15 * r), up * (long * r));
        hand.quad(
            [c - x + low, c + x + low, c + x + high, c - x + high],
            paint(cell::WHITE),
        );
        parts.push(hand);
    }
    parts.extend(screen());
    let sign = if number == 2 { -1.0 } else { 1.0 };
    if number == 2 {
        for p in &mut parts {
            p.half_turn();
        }
    }
    // the wall behind the driver with its closed door, which is on the same side of the locomotive in both cabs
    let mut behind = own("sciana");
    partition(&mut behind, sign);
    parts.push(behind);
    parts.push(passage_door(&format!("drzwi_maszynowni{number}"), sign));
    Model::new(parts)
}

/// The lines of the `.mmd` which tie the names of the game to the submodels.
pub fn gauges() -> String {
    let mut out = String::new();
    for d in devices().devices {
        // writing into a String can't fail
        let _ = match d.moves {
            Moves::Turns(k) => writeln!(out, "  {} {} rot {} 0 0", d.word, d.name, num(k, 7)),
            Moves::Goes(k) => writeln!(out, "  {} {} mov {} 0 0", d.word, d.name, num(k, 4)),
            Moves::Lamp => writeln!(out, "  {} {}", d.word, d.name),
        };
    }
    let _ = writeln!(
        out,
        "  clock: analog\n  luascreen: {{ {} target: {SCREEN} }}",
        SCRIPT.0
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_device_is_in_the_model() {
        for number in [1, 2] {
            let model = cab(number);
            for d in devices().devices {
                let names = match d.moves {
                    Moves::Lamp => vec![format!("{}_on", d.name), format!("{}_off", d.name)],
                    _ => vec![d.name.clone()],
                };
                // the game hides what ends with these until a lamp is lit, a button for good
                let is_lamp = matches!(d.moves, Moves::Lamp);
                assert!(
                    is_lamp || !["_on", "_off"].iter().any(|end| d.name.ends_with(end)),
                    "{}",
                    d.name
                );
                for name in names {
                    let found: Vec<_> = model.parts.iter().filter(|p| p.name == name).collect();
                    assert_eq!(found.len(), 1, "{name}");
                    assert_eq!(found[0].animated, !matches!(d.moves, Moves::Lamp), "{name}");
                }
            }
        }
    }

    #[test]
    fn the_screen_faces_the_driver_and_shows_its_picture_upright() {
        for number in [1, 2] {
            let model = cab(number);
            let face = model.parts.iter().find(|p| p.name == SCREEN).unwrap();
            assert_eq!(face.triangles.len(), 2);
            let eyes = if number == 1 {
                EYES_SITTING
            } else {
                v(-EYES_SITTING.x, -EYES_SITTING.y, EYES_SITTING.z)
            };
            for t in &face.triangles {
                let [a, b, c] = t.corners.each_ref().map(|corner| corner.at);
                assert!((b - a).cross(c - a).dot(eyes - a) > 0.0, "seen from the seat");
                for corner in &t.corners {
                    // the upper edge of the picture is the upper edge of the screen, its left one is on the left of the driver
                    let to_right = (corner.at.x - face.triangles[0].corners[0].at.x) * eyes.x;
                    assert_eq!(corner.uv[0] > 0.5, to_right > 0.01, "{:?}", corner.uv);
                    assert_eq!(corner.uv[1] > 0.5, corner.at.z > a.z + 0.01, "{:?}", corner.uv);
                }
            }
        }
    }

    #[test]
    fn needles_turn_with_the_clock_for_the_driver() {
        let model = cab(1);
        let p = model
            .parts
            .iter()
            .find(|p| p.name == "wsk_predkosc")
            .unwrap()
            .pivot
            .unwrap();
        // away from the driver, who sits behind and above
        assert!(p.y.dot(EYES_SITTING - p.at) < 0.0);
        assert!(p.z.z > 0.0 && p.x.x > 0.99);
    }

    #[test]
    fn devices_do_not_overlap() {
        let kit = devices();
        let places: Vec<(String, V3)> = kit
            .parts
            .iter()
            .filter_map(|p| p.pivot.map(|q| (p.name.clone(), q.at)))
            .collect();
        for (i, a) in places.iter().enumerate() {
            for b in &places[i + 1..] {
                assert!((a.1 - b.1).length() > 0.05, "{} {}", a.0, b.0);
            }
        }
    }
}
