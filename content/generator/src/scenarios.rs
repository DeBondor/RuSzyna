// SPDX-License-Identifier: MPL-2.0
//! The two scenarios, their timetables and the pictures the launchers show for them.

use std::fmt::Write;

use crate::Files;
use crate::buildings::PLATFORM;
use crate::image::{Image, shade, solid};
use crate::line::Line;
use crate::math::{V3, deg, num, v};
use crate::places::{PLATFORM_A, PLATFORM_B};
use crate::signals::{STATION_A, STATION_B};
use crate::vehicles::FOLDER;

/// A stop of a timetable: the kilometre, the station, and when the train comes and goes.
struct Stop {
    at: f64,
    station: &'static str,
    arrives: Option<&'static str>,
    leaves: Option<&'static str>,
}

/// A timetable, drawn the way the game reads it.
struct Timetable {
    train: &'static str,
    number: &'static str,
    engine: &'static str,
    load: u32,
    speed: u32,
    /// The least share of the mass which has to be braked [%].
    braked: u32,
    stops: Vec<Stop>,
}

/// A vehicle of a trainset: its name, livery and type, who is in it, how it is coupled to the next one, and its load.
struct Vehicle(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    u32,
    &'static str,
);

/// Vehicles on a track: the front one with its front at a place, facing station B, and the others behind it.
struct Trainset {
    timetable: &'static str,
    track: &'static str,
    /// From the start of the track to the front [m].
    front: f64,
    /// Initial speed [km/h]; `0.1` or `-0.1` stands ready in that direction, `0` is parked.
    speed: f64,
    vehicles: Vec<Vehicle>,
    /// What the launchers say about it.
    about: [&'static str; 2],
    /// What the player is told to do, in Polish and English.
    task: Option<[&'static str; 2]>,
}

/// Couplings: the screw coupler and the brakes, and for passengers also the air supply, the heating and the gangway.
const GOODS: u32 = 1 + 2;
const ENGINE: u32 = 1 + 2 + 32 + 64;
const COACHES: u32 = ENGINE + 16;

/// Kilometres in the timetable count like the posts beside the line.
fn kilometre(platform: (f64, f64)) -> f64 {
    (platform.0 + platform.1) * 0.0005
}

fn timetables() -> Vec<Timetable> {
    let (a, b) = (kilometre(PLATFORM_A), kilometre(PLATFORM_B));
    let there = |train, number, leaves, arrives| Timetable {
        train,
        number,
        engine: "TEK4",
        load: 80,
        speed: 80,
        braked: 65,
        stops: vec![
            Stop {
                at: a,
                station: STATION_A,
                arrives: None,
                leaves: Some(leaves),
            },
            Stop {
                at: b,
                station: STATION_B,
                arrives: Some(arrives),
                leaves: None,
            },
        ],
    };
    vec![
        there("te101", "101", "10.05", "10.10"),
        there("te103", "103", "10.15", "10.20"),
        Timetable {
            train: "te602",
            number: "602",
            engine: "TEK4",
            load: 90,
            speed: 60,
            braked: 40,
            stops: vec![
                Stop {
                    at: b,
                    station: STATION_B,
                    arrives: None,
                    leaves: Some("10.26"),
                },
                Stop {
                    at: a,
                    station: STATION_A,
                    arrives: Some("10.32"),
                    leaves: None,
                },
            ],
        },
    ]
}

impl Timetable {
    fn text(&self) -> String {
        let mut out = String::new();
        let mut line = |text: String| {
            out.push_str(text.trim_end());
            out.push('\n');
        };
        let row = |left: &str, right: &str| format!("[ {left:<46} | {right:<20} ]");
        let rule = || format!("[{}|{}]", "_".repeat(48), "_".repeat(22));
        let ends = |s: Option<&Stop>| s.map_or("", |s| s.station);
        line(format!(" {}", "_".repeat(71)));
        line(row("Rodzaj i numer pociagu", self.number));
        line(rule());
        line(row("", ends(self.stops.first())));
        line(row("Relacja pociagu", ends(self.stops.last())));
        line(rule());
        line(row(
            "Wymagany % masy hamujacej / max predkosc",
            &format!("{}% / {}", self.braked, self.speed),
        ));
        line(rule());
        line(row(
            "Seria i obciazenie lokomotywy",
            &format!("{} {}", self.engine, self.load),
        ));
        line(rule());
        for (i, s) in self.stops.iter().enumerate() {
            let last = i + 1 == self.stops.len();
            let speed = if i == 0 {
                self.speed.to_string()
            } else {
                String::new()
            };
            let time = |t: Option<&str>| t.unwrap_or("|").to_owned();
            line(format!(
                "[ {:>5} | {speed:>5} | {:<32} 1 {:>6} |      ]",
                num(s.at, 1),
                s.station,
                time(s.arrives)
            ));
            line(format!(
                "[ {:>5} | {:>5} | {:<32} 1 {:>6} |      ]",
                "",
                "",
                "R1,H",
                time(s.leaves)
            ));
            let fill = if last { "_" } else { "-" };
            let (first, gap) = if last {
                ("_".repeat(7), "_".repeat(7))
            } else {
                (" ".repeat(7), " ".repeat(7))
            };
            line(format!(
                "[{first}|{gap}|{}1{}|{}]",
                fill.repeat(34),
                fill.repeat(8),
                fill.repeat(6)
            ));
        }
        out
    }
}

/// The track of the first platform and the one where the freight train of station B waits.
const TRACK_A: &str = "te_t1_0300";
const SIDING_A: &str = "te_a_t3_0290";
const TRACK_B: &str = "te_b_t2_3350";

/// How far the front of a passenger train is from the start of the track at the platform.
const FRONT: f64 = 170.0;

fn passenger_train(timetable: &'static str, task: Option<[&'static str; 2]>) -> Trainset {
    Trainset {
        timetable,
        track: TRACK_A,
        front: FRONT,
        speed: 0.1,
        vehicles: vec![
            Vehicle("TEK4-007", "tek4_sliwka", "tek4", "headdriver", ENGINE, "0"),
            Vehicle(
                "TWP2-011",
                "twp2_wilga",
                "twp2a",
                "nobody",
                COACHES,
                "24 passengers",
            ),
            Vehicle("TWP2-012", "twp2_wilga", "twp2b", "nobody", 0, "17 passengers"),
        ],
        about: [
            "Lokomotywa TEK-4 i dwa wagony TWP-2",
            "Locomotive TEK-4 with two coaches TWP-2",
        ],
        task,
    }
}

fn goods_wagons() -> Trainset {
    Trainset {
        timetable: "none",
        track: SIDING_A,
        front: 60.0,
        speed: 0.0,
        vehicles: vec![
            Vehicle("TWE1-0231", "twe1_rdza", "twe1", "nobody", GOODS, "24 coal"),
            Vehicle("TWE1-0232", "twe1_rdza", "twe1", "nobody", GOODS, "0"),
            Vehicle("TWK1-0417", "twk1_oliwka", "twk1", "nobody", 0, "10 crates"),
        ],
        about: ["Odstawione wagony towarowe", "Freight wagons, parked"],
        task: None,
    }
}

/// The freight train at station B. Its engine is at the end towards station A, with somebody at the desk there.
fn goods_train(runs: bool) -> Trainset {
    let driver = if runs { "reardriver" } else { "nobody" };
    Trainset {
        timetable: if runs { "te602" } else { "none" },
        track: TRACK_B,
        front: 110.0,
        speed: if runs { -0.1 } else { 0.0 },
        vehicles: vec![
            Vehicle("TWK1-0420", "twk1_oliwka", "twk1", "nobody", GOODS, "12 parcels"),
            Vehicle("TWE1-0240", "twe1_rdza", "twe1", "nobody", GOODS, "22 coal"),
            Vehicle("TWE1-0241", "twe1_rdza", "twe1", "nobody", GOODS, "26 coal"),
            Vehicle("TEK4-012", "tek4_mieta", "tek4", driver, 0, "0"),
        ],
        about: ["Pociąg towarowy w Próbowicach", "Freight train at Próbowice"],
        task: None,
    }
}

impl Trainset {
    fn text(&self) -> String {
        let mut out = format!(
            "trainset {} {} {} {}\n",
            self.timetable,
            self.track,
            num(self.front, 1),
            num(self.speed, 1)
        );
        for about in self.about {
            let _ = writeln!(out, "//$o {about}");
        }
        if let Some([pl, en]) = self.task {
            let _ = writeln!(out, "assignment\n pl \"{pl}\"\n en \"{en}\"\nendassignment");
        }
        for Vehicle(name, skin, kind, crew, coupling, load) in &self.vehicles {
            let _ = writeln!(
                out,
                "node -1 0 {name} dynamic {FOLDER} {skin} {kind} 0 {crew} {coupling} {load} enddynamic"
            );
        }
        out + "endtrainset\n"
    }
}

/// A scenario.
struct Scenario {
    file: &'static str,
    title: &'static str,
    about: &'static [&'static str],
    time: &'static str,
    /// Where the free camera starts, and what it looks at.
    camera: (V3, V3),
    /// Signals which clear by themselves: when, and the event which does it.
    clears: &'static [(&'static str, &'static str)],
    trains: Vec<Trainset>,
}

/// What a scenario includes, in this order.
const PARTS: [&str; 9] = [
    "teren", "tory", "siec", "sygnaly", "przejazd", "stacja_a", "stacja_b", "szlak", "przyroda",
];

fn scenarios(line: &Line) -> [Scenario; 2] {
    let eyes = 1.68 + PLATFORM;
    // on the platform beside the doors of the first coach, looking along the train to its engine
    let front = PLATFORM_A.0 + FRONT;
    let walker = line.beside(front - 27.0, 4.1, eyes);
    let engine = line.beside(front - 6.0, 0.6, 2.4);
    let stairs = line.beside(front - 50.0, 5.2, eyes + 0.6);
    let train = line.beside(front - 12.0, 0.0, 1.9);
    [
        Scenario {
            file: "testowo_jazda",
            title: "Testowo: Pierwsza jazda / First drive",
            about: &[
                "Poprowadź pociąg osobowy 101 z Testowa do Próbowic: lokomotywa TEK-4 i dwa wagony, 3 kilometry, \
                 jeden tunel i jeden przejazd.",
                "Semafor wyjazdowy podaje sygnał zezwalający o 10:03, odjazd o 10:05.",
                "Drive the passenger train 101 from Testowo to Próbowice: a TEK-4 locomotive and two coaches, \
                 3 kilometres, one tunnel and one level crossing.",
                "The exit signal clears at 10:03, the departure is at 10:05.",
            ],
            time: "10:00",
            camera: (stairs, train),
            clears: &[("1003", "te_a_wyjazd1")],
            trains: vec![
                passenger_train(
                    "te101",
                    Some([
                        "Zabierz podróżnych i odjedź o 10:05, gdy semafor wskaże jazdę. Na szlaku przestrzegaj \
                         wskaźników ograniczenia prędkości, przed przejazdem użyj syreny. Zatrzymaj się w Próbowicach \
                         przy wskaźniku W4 o 10:10.",
                        "Take the passengers and leave at 10:05, when the signal is clear. Keep to the speed boards on \
                         the line and sound the horn before the level crossing. Stop at Próbowice at the W4 board at \
                         10:10.",
                    ]),
                ),
                goods_wagons(),
                goods_train(false),
            ],
        },
        Scenario {
            file: "testowo_spacer",
            title: "Testowo: Spacer / A walk",
            about: &[
                "Stoisz na peronie w Testowie obok pociągu 103. Wsiądź i przejdź się po wagonach, wejdź na kładkę \
                 albo zostań i popatrz: pociąg odjeżdża o 10:15.",
                "Później z Próbowic przyjeżdża pociąg towarowy.",
                "You stand on the platform at Testowo beside the train 103. Get on and walk through the coaches, climb \
                 the footbridge, or stay and watch: the train leaves at 10:15.",
                "Later a freight train comes from Próbowice.",
            ],
            time: "10:05",
            camera: (walker, engine),
            clears: &[("1013", "te_a_wyjazd1"), ("1024", "te_b_wyjazd2")],
            trains: vec![passenger_train("te103", None), goods_wagons(), goods_train(true)],
        },
    ]
}

/// The angles of the free camera which looks from one point to another. Without a turn it looks towards -z.
fn angles(from: V3, to: V3) -> V3 {
    let d = to - from;
    let flat = v(d.x, 0.0, d.z).length();
    v(deg(d.y.atan2(flat)), deg((-d.x).atan2(-d.z)), 0.0)
}

impl Scenario {
    fn text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "//$n {}", self.title);
        for about in self.about {
            let _ = writeln!(out, "//$d {about}");
        }
        let _ = writeln!(out, "//$i {}.png\n//$l RuSzyna", self.file);
        out += "// CC0. Written by content/generator, change that instead.\n\n";
        let (from, to) = self.camera;
        let turned = angles(from, to);
        let _ = writeln!(
            out,
            "atmo 0.60 0.74 0.90 900 4000 0.72 0.80 0.88 0.25 endatmo\n\
             sky none endsky\n\
             time {} 6:00 19:30 endtime\n\
             camera {} {} {} {} {} 0 0 endcamera\n",
            self.time,
            num(from.x, 2),
            num(from.y, 2),
            num(from.z, 2),
            num(turned.x, 1),
            num(turned.y, 1),
        );
        for part in PARTS {
            let _ = writeln!(out, "include testowo/{part}.inc end");
        }
        out += "\n// signals which clear at a time of the day\n";
        for (time, event) in self.clears {
            let _ = writeln!(
                out,
                "node -1 0 te_o_{time} eventlauncher 0 0 0 -1 none {time} {event} none end"
            );
        }
        out += "\nFirstInit\n";
        for t in &self.trains {
            out.push('\n');
            out += &t.text();
        }
        out
    }
}

/// How wide and high the pictures are.
const PICTURE: (usize, usize) = (480, 270);

/// A poster: hills, a line, a train, and what the scenario is called.
fn poster(names: [&str; 2], walk: bool) -> Image {
    let (w, h) = (PICTURE.0 as i64, PICTURE.1 as i64);
    let mut p = Image::new(PICTURE.0, PICTURE.1, solid([138, 190, 226]));
    for (i, y) in (0..h / 2).step_by(12).enumerate() {
        p.rect(0, y, w, 12, solid(shade([128, 184, 226], 0.035 * i as f64)));
    }
    p.disc(400, 52, 22, solid([250, 226, 140]));
    for (x, y, r, colour) in [
        (60, 268, 120, [96, 140, 92]),
        (230, 300, 150, [84, 128, 84]),
        (420, 290, 140, [104, 148, 92]),
    ] {
        p.disc(x, y, r, solid(colour));
    }
    p.rect(0, 210, w, 60, solid([120, 160, 84]));
    p.rect(0, 212, w, 14, solid([128, 118, 108]));
    p.rect(0, 209, w, 3, solid([74, 66, 62]));
    // the wire and its masts
    p.rect(0, 96, w, 1, solid([60, 60, 64]));
    for x in (30..w).step_by(150) {
        p.rect(x, 90, 4, 122, solid([96, 104, 104]));
        p.rect(x, 92, 26, 2, solid([96, 104, 104]));
    }
    let (plum, cream, amber, dark) = (
        solid([104, 46, 96]),
        solid([238, 228, 200]),
        solid([232, 168, 44]),
        solid([40, 52, 62]),
    );
    let body = |p: &mut Image, x: i64, long: i64, low: [u8; 4]| {
        p.rect(x, 136, long, 62, low);
        p.rect(x, 142, long, 26, cream);
        p.rect(x + 2, 131, long - 4, 5, solid([124, 126, 128]));
        p.rect(x, 198, long, 4, solid([46, 46, 50]));
        for wheel in [14, 34, long - 34, long - 14] {
            p.disc(x + wheel, 203, 7, solid([70, 64, 62]));
            p.disc(x + wheel, 203, 3, solid([150, 150, 152]));
        }
    };
    body(&mut p, 306, 130, plum);
    p.rect(418, 170, 18, 26, amber);
    for x in [314, 408] {
        p.rect(x, 144, 20, 20, dark);
    }
    for x in [346, 364, 382] {
        p.rect(x, 146, 14, 14, solid([170, 166, 152]));
    }
    // the raised pantograph
    for i in 0..18 {
        p.rect(330 + i, 130 - i, 2, 2, solid([180, 40, 36]));
        p.rect(348 - i, 113 - i, 2, 2, solid([180, 40, 36]));
    }
    p.rect(318, 95, 28, 2, solid([60, 60, 64]));
    for x in [146, -14] {
        body(&mut p, x, 150, amber);
        for i in 0..6 {
            p.rect(x + 28 + i * 16, 146, 12, 16, dark);
        }
        for door in [8, 130] {
            p.rect(x + door, 142, 13, 56, plum);
        }
    }
    if walk {
        // the platform with somebody on it
        p.rect(0, 226, w, 44, solid([170, 168, 160]));
        p.rect(0, 226, w, 4, solid([238, 206, 70]));
        p.disc(92, 186, 7, solid([226, 184, 152]));
        p.rect(84, 194, 17, 30, solid([44, 110, 132]));
        p.rect(85, 222, 6, 24, solid([52, 54, 72]));
        p.rect(94, 222, 6, 24, solid([52, 54, 72]));
    }
    let [pl, en] = names;
    p.rect(0, 0, w, 40, solid([36, 44, 58]));
    p.text(12, 7, 3, pl, cream);
    p.text(w - 12 - 12 * en.chars().count() as i64, 13, 2, en, amber);
    p
}

/// Puts the scenarios with all they need into `out`.
pub fn write(line: &Line, out: &mut Files) -> Result<(), png::EncodingError> {
    for s in scenarios(line) {
        out.insert(format!("scenery/{}.scn", s.file), s.text().into_bytes());
    }
    for t in timetables() {
        out.insert(format!("scenery/{}.txt", t.train), t.text().into_bytes());
    }
    for (name, names, walk) in [
        ("testowo_jazda", ["Pierwsza jazda", "First drive"], false),
        ("testowo_spacer", ["Spacer", "A walk"], true),
    ] {
        out.insert(format!("scenery/images/{name}.png"), poster(names, walk).png()?);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vehicles::{coach, loco, wagons};

    fn length(vehicle: &Vehicle) -> f64 {
        2.0 * match vehicle.2 {
            "tek4" => loco::HALF,
            "twe1" | "twk1" => wagons::HALF,
            _ => coach::HALF,
        }
    }

    #[test]
    fn trains_fit_on_their_tracks() {
        let line = Line::new();
        for s in scenarios(&line) {
            for t in s.trains {
                let long: f64 = t.vehicles.iter().map(length).sum();
                assert!(t.front > long, "{} at {}: {long} m", t.timetable, t.track);
            }
        }
    }

    #[test]
    fn only_the_last_vehicle_has_no_coupling() {
        let line = Line::new();
        for t in scenarios(&line).into_iter().flat_map(|s| s.trains) {
            let (last, others) = t.vehicles.split_last().unwrap();
            assert_eq!(last.4, 0);
            assert!(others.iter().all(|v| v.4 & 3 == 3));
        }
    }

    #[test]
    fn the_camera_looks_where_it_should() {
        let a = angles(v(0.0, 2.0, 0.0), v(0.0, 2.0, 5.0));
        assert!(a.x.abs() < 1e-9 && (a.y.abs() - 180.0).abs() < 1e-9);
        let a = angles(v(0.0, 0.0, 0.0), v(-5.0, 5.0, 0.0));
        assert!((a.x - 45.0).abs() < 1e-9 && (a.y - 90.0).abs() < 1e-9);
    }

    #[test]
    fn the_rear_cab_freight_train_heads_backwards() {
        assert!(
            goods_train(true)
                .text()
                .starts_with("trainset te602 te_b_t2_3350 110 -0.1\n")
        );
        assert!(
            goods_train(false)
                .text()
                .starts_with("trainset none te_b_t2_3350 110 0\n")
        );
    }
}
