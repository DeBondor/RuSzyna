// SPDX-License-Identifier: MPL-2.0
//! An invented game: lines, trains and vehicles nobody will find on a map, written as files the way MaSzyna has them. The
//! launcher reads them as it reads the real ones.

use std::fmt::Write as _;
use std::io;
use std::path::Path;

use rsz_text::encode_1250;

use super::pictures::{LIVERIES, Shape, landscape, vehicle};

/// How much there is in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// Sceneries.
    pub sceneries: usize,
    /// Skins of each type of vehicle.
    pub skins: usize,
}

impl Size {
    /// As much as the real game has.
    pub const FULL: Self = Self {
        sceneries: 161,
        skins: 110,
    };
    /// Enough for a test.
    pub const SMALL: Self = Self {
        sceneries: 9,
        skins: 3,
    };
}

struct Kind {
    /// The letter in `textures.txt`.
    letter: char,
    model: &'static str,
    name: &'static str,
    shape: Shape,
    /// m
    length: f32,
    /// t
    mass: f32,
    /// km/h
    speed: u32,
    /// kW
    power: u32,
    /// The kinds of load and how much of them, in tonnes or people.
    load: Option<(&'static str, u32)>,
    /// The settings of the brake.
    brake: &'static str,
    /// What the ends have: 3 for the coupler and the brake pipe, more for more.
    ends: u32,
}

#[rustfmt::skip]
const KINDS: [Kind; 28] = [
    engine('e', "le12", "LE12", 15.9, 80.0, 125, 2000),
    engine('e', "le16", "LE16", 16.8, 83.0, 160, 3200),
    engine('e', "le21", "LE21", 19.2, 120.0, 100, 3000),
    engine('e', "le40", "LE40", 18.9, 84.0, 200, 6000),
    engine('s', "ls5", "LS5", 14.2, 70.0, 90, 590),
    engine('s', "ls9", "LS9", 17.5, 116.0, 100, 1470),
    engine('s', "lm2", "LM2", 9.7, 36.0, 40, 220),
    Kind { load: Some(("people", 90)), shape: Shape::Coach, ..engine('a', "ws1", "WS1", 24.4, 52.0, 120, 390) },
    Kind { load: Some(("people", 160)), shape: Shape::Coach, ends: 0x7f, ..engine('z', "ze3", "ZE3", 21.6, 57.0, 110, 740) },
    Kind { load: Some(("people", 190)), shape: Shape::Coach, ends: 0x7f, ..engine('z', "ze7", "ZE7", 24.6, 48.0, 160, 1200) },
    Kind { ends: 0x3, ..engine('r', "rt4", "RT4", 12.6, 38.0, 80, 260) },
    coach('A', "wa1", "WA1", 24.5, 41.0, 54),
    coach('B', "wb2", "WB2", 24.5, 39.0, 80),
    coach('B', "wb3", "WB3", 26.4, 44.0, 66),
    coach('B', "wp1", "WP1", 26.8, 42.0, 120),
    coach('D', "wd6", "WD6", 24.5, 37.0, 20),
    coach('W', "ws8", "WS8", 26.4, 50.0, 33),
    coach('W', "wr4", "WR4", 26.4, 49.0, 40),
    wagon('E', "ge1", "GE1", Shape::Open, 14.0, 21.5, "coal", 58),
    wagon('E', "ge4", "GE4", Shape::Open, 15.7, 23.8, "coal", 66),
    wagon('F', "gf2", "GF2", Shape::Open, 12.5, 24.0, "gravel", 56),
    wagon('G', "gg3", "GG3", Shape::Closed, 14.0, 23.0, "crates", 50),
    wagon('H', "gh5", "GH5", Shape::Closed, 21.7, 27.5, "crates", 62),
    wagon('R', "gr1", "GR1", Shape::Flat, 19.9, 24.5, "timber", 55),
    wagon('S', "gs3", "GS3", Shape::Flat, 21.4, 26.0, "steel", 64),
    wagon('S', "gs7", "GS7", Shape::Flat, 26.7, 29.0, "containers", 61),
    wagon('Z', "gz2", "GZ2", Shape::Tank, 14.0, 24.0, "oil", 56),
    wagon('Z', "gz6", "GZ6", Shape::Tank, 16.4, 25.5, "oil", 64),
];

const fn engine(
    letter: char,
    model: &'static str,
    name: &'static str,
    length: f32,
    mass: f32,
    speed: u32,
    power: u32,
) -> Kind {
    Kind {
        letter,
        model,
        name,
        shape: Shape::Engine,
        length,
        mass,
        speed,
        power,
        load: None,
        brake: "GPR",
        ends: 0x67,
    }
}

const fn coach(
    letter: char,
    model: &'static str,
    name: &'static str,
    length: f32,
    mass: f32,
    seats: u32,
) -> Kind {
    Kind {
        load: Some(("people", seats)),
        shape: Shape::Coach,
        brake: "PR",
        ends: 0x73,
        ..engine(letter, model, name, length, mass, 160, 0)
    }
}

#[expect(clippy::too_many_arguments, reason = "a row of a table")]
const fn wagon(
    letter: char,
    model: &'static str,
    name: &'static str,
    shape: Shape,
    length: f32,
    mass: f32,
    load: &'static str,
    most: u32,
) -> Kind {
    Kind {
        load: Some((load, most)),
        shape,
        brake: "GP",
        ends: 0x3,
        ..engine(letter, model, name, length, mass, 100, 0)
    }
}

/// Stations of the invented lines.
pub const STATIONS: [&str; 24] = [
    "Brzozów Dolny",
    "Stara Łąka",
    "Kamienna Woda",
    "Jelonki Wielkie",
    "Szumin",
    "Olszyna Leśna",
    "Wierzbowo",
    "Dębowa Góra",
    "Nowe Młyny",
    "Żabi Róg",
    "Cicha Dolina",
    "Piaski Małe",
    "Zielony Most",
    "Wrzosowisko",
    "Głęboki Jar",
    "Mokradła",
    "Sosnowy Bór",
    "Krzywa Wieś",
    "Lipowe Pole",
    "Grzybowo Górne",
    "Modra Rzeka",
    "Ptasi Gaj",
    "Śnieżna Przełęcz",
    "Złote Kłosy",
];

/// Groups, in Polish and in English.
const GROUPS: [(&str, &str); 6] = [
    ("Linie nizinne", "Lines of the plains"),
    ("Linie podgórskie", "Lines of the hills"),
    ("Ruch towarowy", "Goods traffic"),
    ("Kolej podmiejska", "Suburban lines"),
    ("Stacje i manewry", "Stations and shunting"),
    ("Bocznice", "Sidings"),
];

/// The first drive, in both languages.
const TEACHING: [(&str, &str); 2] = [
    ("Pierwsza jazda", "The first drive"),
    (
        "Krótki szlak dla początkujących. Pociąg stoi gotowy przy peronie, a droga jest wolna aż do ostatniej stacji.",
        "A short line for beginners. The train stands ready at the platform, and the way is clear to the last station.",
    ),
];

fn put(root: &Path, name: &str, content: &[u8]) -> io::Result<()> {
    let path = root.join(name);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(path, content)
}

/// Writes the game into a folder.
pub fn write(root: &Path, size: Size) -> io::Result<()> {
    for (name, content) in [
        ("models/line.t3d", "invented"),
        ("sounds/horn.ogg", "invented"),
        ("fonts/letters", "invented"),
        ("eu07-x64_2026-12-20_0123456ab.exe", "invented"),
        (
            "data/load_weights.txt",
            "coal 1000\ngravel 1000\ncrates 1000\ntimber 1000\nsteel 1000\ncontainers 1000\noil 1000\npeople 80\n",
        ),
        (
            "eu07.ini",
            "sound.volume 0.8\nfullscreen yes\nwidth 1920\nheight 1080\n",
        ),
        ("docs/regulamin.pdf", "invented"),
    ] {
        put(root, name, content.as_bytes())?;
    }
    for kind in &KINDS {
        vehicle_files(root, kind, size)?;
    }
    for number in 0..size.sceneries.min(14) {
        put(
            root,
            &format!("scenery/images/view{number}.bmp"),
            &landscape(number),
        )?;
    }
    for number in 0..size.sceneries {
        scenery(root, number, size)?;
    }
    Ok(())
}

fn vehicle_files(root: &Path, kind: &Kind, size: Size) -> io::Result<()> {
    let folder = format!("dynamic/made/{}", kind.model);
    let mut fiz = format!(
        "// {}, an invented vehicle\nParam. Category=train M={} Vmax={} PWR={}\nDimensions: L={} H=4.2 W=2.9\n\
         BuffCoupl. CType=Screw AllowedFlag={} ControlType={}\n\
         Cntrl. BrakeSystem=Pneumatic BrakeDelays={} BrakeHandle=FV4a\n",
        kind.name,
        kind.mass * 1000.0,
        kind.speed,
        kind.power,
        kind.length,
        kind.ends,
        if kind.power > 0 { kind.model } else { "none" },
        kind.brake,
    );
    if let Some((load, most)) = kind.load {
        let unit = if load == "people" { "Pieces" } else { "Tonns" };
        let _ = writeln!(fiz, "Load: LoadAccepted={load} MaxLoad={most} LoadQ={unit}");
    }
    if kind.power > 0 {
        let motor = if matches!(kind.letter, 'e' | 'z') {
            "ElectricSeriesMotor"
        } else {
            "DieselElectric"
        };
        let _ = writeln!(fiz, "Engine: EngineType={motor}");
    }
    put(root, &format!("{folder}/{}.fiz", kind.model), fiz.as_bytes())?;

    let mut textures = format!("!={},{}\n", kind.letter, kind.model);
    for number in 0..size.skins {
        let livery = number % LIVERIES.len();
        let home = STATIONS[(number * 7 + kind.model.len()) % STATIONS.len()].replace(' ', "_");
        let _ = writeln!(
            textures,
            "{model}-{number:03}.mat={model},{name},{model}-{livery}//v1,{name}-{number:03},RSZ,{home},{:02}.{:02}.{},\
             Warsztat,{},{}",
            number % 28 + 1,
            number % 12 + 1,
            1962 + number % 60,
            AUTHORS[number % AUTHORS.len()],
            AUTHORS[number / 3 % AUTHORS.len()],
            model = kind.model,
            name = kind.name,
        );
    }
    let _ = writeln!(textures, "@{}={}", kind.model, u8::from(kind.power > 0));
    put(root, &format!("{folder}/textures.txt"), &encode_1250(&textures))?;
    for livery in 0..LIVERIES.len().min(size.skins) {
        let picture = vehicle(kind.shape, kind.length, livery);
        put(
            root,
            &format!("textures/mini/{}-{livery}.bmp", kind.model),
            &picture,
        )?;
    }
    Ok(())
}

const AUTHORS: [&str; 5] = ["Semafor", "Zwrotniczka", "Tarcza", "Podkład", "Buforek"];

/// What an invented train is made of: model and how many of it.
type Composition = &'static [(&'static str, usize)];

/// Kind and number of the train, speed, its vehicles, what it is in Polish and in English, and whether it calls everywhere.
#[rustfmt::skip]
const TRAINS: [(&str, u32, Composition, &str, &str); 7] = [
    ("Os", 110, &[("ze3", 1), ("ze3", 1)], "Osobowy, zatrzymuje się wszędzie", "Stopping train, calls everywhere"),
    ("Pp", 125, &[("le12", 1), ("wb2", 4), ("wa1", 1)], "Pospieszny z sześcioma pojazdami", "Fast train with six vehicles"),
    ("TM", 80, &[("le21", 1), ("ge1", 24)], "Węgiel z kopalni do elektrowni", "Coal from the mine to the power station"),
    ("Ex", 160, &[("le16", 1), ("wb3", 5), ("wr4", 1), ("wa1", 2)], "Ekspres bez postoju do ostatniej stacji", "Express, no stop before the last station"),
    ("TK", 60, &[("ls9", 1), ("gg3", 5), ("gz2", 4), ("gr1", 3)], "Pociąg zdawczy z wagonami dla bocznic", "Local goods with wagons for the sidings"),
    ("Os", 100, &[("ws1", 1)], "Szynobus na bocznej linii", "Railcar on a branch line"),
    ("Lt", 40, &[("lm2", 1)], "Lokomotywa manewrowa czeka na polecenia", "Shunter waiting for orders"),
];

/// The file of a scenery without its ending.
fn stem(number: usize) -> String {
    if number == 0 {
        return "szkolenie_pierwsza_jazda".to_owned();
    }
    let [from, to] = ends(number).map(|name| {
        let word = name.split(' ').next().unwrap_or(name).to_lowercase();
        let plain = |letter| match letter {
            'ą' => 'a',
            'ć' => 'c',
            'ę' => 'e',
            'ł' => 'l',
            'ń' => 'n',
            'ó' => 'o',
            'ś' => 's',
            'ź' | 'ż' => 'z',
            other => other,
        };
        word.chars().map(plain).collect::<String>()
    });
    format!("{from}_{to}_{number:03}")
}

fn ends(number: usize) -> [&'static str; 2] {
    let from = number * 5 % STATIONS.len();
    let to = (from + 1 + number * 3 % (STATIONS.len() - 1)) % STATIONS.len();
    [STATIONS[from], STATIONS[to]]
}

fn scenery(root: &Path, number: usize, size: Size) -> io::Result<()> {
    let stem = stem(number);
    let [from, to] = ends(number);
    let group = GROUPS[number * number % GROUPS.len()];
    let kilometres = 12 + number * 7 % 60;
    let (title, about) = if number == 0 {
        let [title, about] = TEACHING;
        (
            (title.0.to_owned(), title.1.to_owned()),
            (about.0.to_owned(), about.1.to_owned()),
        )
    } else {
        let title = [from, to].join(" – ");
        let polish = format!(
            "Jednotorowa linia długości {kilometres} km przez las i pola. Mijanka w połowie drogi, a dalej wzniesienie, na \
             którym ciężkie pociągi tracą rozpęd. Rozkład na dzień powszedni."
        );
        let english = format!(
            "A single track of {kilometres} km through forest and fields. There is a loop half way, and then a climb on which \
             heavy trains lose their speed. The timetable is that of a working day."
        );
        ((title.clone(), title), (polish, english))
    };
    let mut text = format!(
        "//$n @title\n//$d @about\n//$l @group\n//$i view{}.bmp\n",
        number % 14
    );
    let _ = writeln!(text, "//$f pl docs/{stem}.txt @document");
    if number % 9 == 4 {
        text.push_str("//$f pl docs/regulamin.pdf @rules\n");
    }
    // every eighth one is an old one
    if number % 8 == 7 {
        text.push_str("//$a\n");
    }
    let begins = (5 + number * 5 % 17, number * 10 % 60);
    let _ = writeln!(
        text,
        "time {}:{:02} 06:00 20:00 endtime\nFirstInit",
        begins.0, begins.1
    );

    let trains = if number == 0 { 1 } else { 1 + number * 3 % 6 };
    let mut told = [String::new(), String::new()];
    for place in 0..trains {
        let which = if number == 0 {
            0
        } else {
            (number + place) % TRAINS.len()
        };
        let (kind, speed, vehicles, polish, english) = &TRAINS[which];
        let name = format!("{kind}{}{:02}", number + 10, place * 2 + 1);
        let driven = number % 11 != 10 && place * 2 <= trains;
        let _ = writeln!(text, "trainset {name} t{place} 0 0");
        let _ = writeln!(text, "//$o {}@train{place}", if driven { "" } else { "- " });
        for (told, words) in told.iter_mut().zip([polish, english]) {
            let _ = write!(told, ", \"train{place}\": \"{words}, {name}\"");
        }
        train(&mut text, number + place, vehicles, driven, size);
        text.push_str("endtrainset\n");
        if *kind != "Lt" {
            let timetable = timetable(&name, kind, *speed, number + place, begins);
            put(root, &format!("scenery/{name}.txt"), &encode_1250(&timetable))?;
        }
    }
    put(root, &format!("scenery/{stem}.scn"), &encode_1250(&text))?;
    let words = [
        (
            "pl",
            &title.0,
            &about.0,
            group.0,
            "Opis linii",
            "Regulamin stacji",
        ),
        (
            "en",
            &title.1,
            &about.1,
            group.1,
            "About the line",
            "Rules of the station",
        ),
    ];
    for ((language, title, about, group, document, rules), told) in words.into_iter().zip(told) {
        let text = format!(
            "{{\"title\": \"{title}\", \"about\": \"{about}\", \"group\": \"{group}\", \"document\": \"{document}\", \
             \"rules\": \"{rules}\"{told}}}"
        );
        put(
            root,
            &format!("scenery/i18n/{stem}_{language}.json"),
            text.as_bytes(),
        )?;
    }
    let document = format!(
        "{}\n\n{}\n\nPrędkość szlakowa wynosi {} km/h. Na mijance obowiązuje 40 km/h.\n\n\
         Radiotelefon: kanał {}.\n",
        title.0,
        about.0,
        70 + number % 6 * 10,
        1 + number % 8,
    );
    put(root, &format!("docs/{stem}.txt"), &encode_1250(&document))
}

fn train(text: &mut String, seed: usize, vehicles: Composition, driven: bool, size: Size) {
    let count: usize = vehicles.iter().map(|(_, count)| count).sum();
    let mut place = 0;
    for (model, many) in vehicles {
        let kind = KINDS.iter().find(|kind| kind.model == *model);
        for _ in 0..*many {
            let crew = if place == 0 && driven {
                "headdriver"
            } else {
                "nobody"
            };
            let coupling = if place + 1 == count { 0 } else { 3 };
            let load = match kind.and_then(|kind| kind.load) {
                Some((load, most)) if load != "people" => format!("{} {load}", most * 3 / 4),
                _ => "0".to_owned(),
            };
            let skin = (seed * 3 + place * 5) % size.skins;
            let _ = writeln!(
                text,
                "node -1 0 {model}_{seed}_{place} dynamic made/{model} {model}-{skin:03} {model} 0 {crew} {coupling} {load} \
                 enddynamic"
            );
            place += 1;
        }
    }
}

fn timetable(name: &str, kind: &str, speed: u32, seed: usize, begins: (usize, usize)) -> String {
    let begin = seed * 5 % STATIONS.len();
    let stops = 4 + seed % 7;
    let station = |place: usize| STATIONS[(begin + place) % STATIONS.len()].replace(' ', "_");
    let rule = format!("[{}|{}]\n", "_".repeat(48), "_".repeat(18));
    let row = |left: &str, right: &str| format!("[ {left:<46} | {right:<16} ]\n");
    let mut text = format!(" {}\n", "_".repeat(67));
    text.push_str(&row("Rodzaj i numer pociagu", name));
    text.push_str(&row("Kategoria", kind));
    text.push_str(&rule);
    text.push_str(&row("", &station(0)));
    text.push_str(&row("Relacja pociagu", &station(stops - 1)));
    text.push_str(&rule);
    text.push_str(&row("Wymagany % ciezaru hamujacego", "60%"));
    text.push_str(&row("Seria i najwieksze obciazenie", "LE12 450"));
    text.push_str(&rule);
    let mut minute = begins.0 * 60 + begins.1 + 6;
    let mut kilometre = 0.4;
    for place in 0..stops {
        let (first, last) = (place == 0, place + 1 == stops);
        let clock = |minute: usize| format!("{:2}.{:02}", minute / 60 % 24, minute % 60);
        let arrival = if first { "  |  ".to_owned() } else { clock(minute) };
        let halt = if kind == "Os" || place % 3 == 0 {
            1 + place % 2
        } else {
            0
        };
        let leaves = if last {
            "  |  ".to_owned()
        } else {
            clock(minute + halt)
        };
        let limit = if place % 3 == 0 {
            speed.to_string()
        } else {
            String::new()
        };
        let _ = write!(
            text,
            "[ {kilometre:<5.1} | {limit:<3} | {:<32} 1 {arrival:<6}  | {:<6} ]\n[       |     | {:<32} 1 {leaves:<6}  | {:<6} ]\n",
            station(place),
            if first {
                String::new()
            } else {
                (5 + place).to_string()
            },
            if place % 2 == 1 { "po" } else { "R2,H" },
            if halt > 0 && !first && !last {
                halt.to_string()
            } else {
                String::new()
            },
        );
        if !last {
            text.push_str("[       |     |----------------------------------1---------|--------]\n");
        }
        minute += halt + 6 + place % 4;
        kilometre += 5.3 + place as f64 * 0.9;
    }
    text.push_str("[_______|_____|__________________________________1_________|________]\n");
    text
}
