// SPDX-License-Identifier: MPL-2.0
//! Integration tests for the phone / tablet timetable and cab screen server.
//!
//! Every network socket in this test binds strictly to `127.0.0.1` with port `0` (ephemeral free port) so no firewall prompt can ever
//! appear. The made-up cab test uses a tiny self-contained scenery and vehicle in a temporary directory and runs on a headless GPU
//! (skipping cleanly when no GPU is available).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::content::files::mount;
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::content::{Content, LoadFailure, Watch, Wish};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::phone::Phone;
use rsz_app::phone::crypto;
use rsz_app::phone::page;
use rsz_app::phone::server::{PhoneSecrets, PhoneServer, PhoneTimes};
use rsz_app::play::Play;
use rsz_app::session::Ways;
use rsz_app::world::running::RunningMaker;
use rsz_app::world::{Act, Made, Me, News, Pace, Scene, World, WorldMaker};
use rsz_input::{Command, InputConfig, InputEvent, Key, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::{Language, Message};
use rsz_pyhost::Value;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_walk::VehicleWalk;

const STEP: f64 = 1.0 / 60.0;

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn http_exchange(port: u16, request: &[u8]) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect loopback");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("read timeout");
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .expect("write timeout");
    stream.write_all(request).expect("write request");
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let head_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(raw.len(), |p| p + 4);
    let head = String::from_utf8_lossy(&raw[..head_end]);
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(0);
    (status, raw[head_end..].to_vec())
}

fn http_get(port: u16, path: &str) -> (u16, Vec<u8>) {
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    http_exchange(port, req.as_bytes())
}

fn http_post_touch(port: u16, token: &str, key: &[u8], counter: u64, plain: &str) -> (u16, Vec<u8>) {
    let sealed = crypto::seal(plain.as_bytes(), key, counter).expect("seal touch");
    let message = crypto::hex(&sealed);
    let req = format!(
        "POST /touch?t={token}&m={message} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    http_exchange(port, req.as_bytes())
}

fn decrypt_base64(body: &[u8], key: &[u8]) -> Vec<u8> {
    let text = std::str::from_utf8(body).expect("utf8 base64").trim();
    let cipher = decode_base64(text);
    crypto::open(&cipher, key).expect("decrypt payload")
}

fn decode_base64(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buf = 0_u32;
    let mut bits = 0_u32;
    for b in text.bytes() {
        let val = match b {
            b'A'..=b'Z' => (b - b'A') as u32,
            b'a'..=b'z' => (b - b'a' + 26) as u32,
            b'0'..=b'9' => (b - b'0' + 52) as u32,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            other => panic!("invalid base64 byte {other}"),
        };
        buf = (buf << 6) | val;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    out
}

/// Opens the stream of a screen as the page does: each call with a message of its own, sealed with the key.
fn open_sse(port: u16, secrets: &PhoneSecrets, screen: usize) -> BufReader<TcpStream> {
    static NUMBER: AtomicU64 = AtomicU64::new(1 << 50);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let wish = format!(r#"{{"watch":"","screen":{screen}}}"#);
    let sealed = crypto::hex(&crypto::seal(wish.as_bytes(), &secrets.key, number).expect("seal"));
    let path = format!("/events?t={}&m={sealed}", secrets.token);
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect sse");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("sse timeout");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write sse request");
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).expect("status line");
    assert!(line.starts_with("HTTP/1.1 200"), "unexpected sse status: {line}");
    loop {
        line.clear();
        reader.read_line(&mut line).expect("header line");
        if line == "\r\n" || line.is_empty() {
            break;
        }
    }
    reader
}

fn read_sse_event(reader: &mut BufReader<TcpStream>) -> (String, String) {
    let mut event = String::new();
    let mut data = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        let n = reader.read_line(&mut line).expect("read sse line");
        assert!(n > 0, "sse stream closed unexpectedly");
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if !event.is_empty() || !data.is_empty() {
                return (event, data);
            }
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("event: ") {
            event = rest.to_owned();
        } else if let Some(rest) = trimmed.strip_prefix("data: ") {
            data = rest.to_owned();
        }
    }
}

#[test]
fn off_by_default_means_nothing_listens() {
    let settings = Settings::default();
    assert!(!settings.general.phone_view);
    assert_eq!(settings.general.phone_port, 7424);

    // Pick a loopback port we know is currently free.
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("probe free port");
    let free_port = probe.local_addr().expect("probe addr").port();
    drop(probe);

    let mut phone = Phone::default();
    assert!(!phone.is_running());
    assert_eq!(phone.port(), None);
    phone.configure(false, u32::from(free_port));
    assert!(!phone.is_running());
    assert_eq!(phone.port(), None);
    // Trying to connect while off must fail: no port is open and no server thread exists.
    assert!(TcpStream::connect(("127.0.0.1", free_port)).is_err());

    // After starting on loopback and switching off again, the port closes and the thread is joined.
    let started_port = phone
        .start_local(0, Language::English)
        .expect("start local server");
    assert!(phone.is_running());
    assert!(TcpStream::connect(("127.0.0.1", started_port)).is_ok());
    phone.configure(false, u32::from(free_port));
    assert!(!phone.is_running());
    assert_eq!(phone.port(), None);
    assert!(TcpStream::connect(("127.0.0.1", started_port)).is_err());
}

#[test]
fn token_encryption_paths_and_malformed_requests_on_loopback() {
    let secrets = PhoneSecrets {
        token: "a1b2c3d4e5f60718".to_owned(),
        key: vec![0x37; crypto::KEY_BYTES],
    };
    let html = page::phone_page(page::scan_again_text(Language::English));
    let server = PhoneServer::start(0, 1, html, true, secrets.clone(), PhoneTimes::default())
        .expect("start loopback server");
    let port = server.port();
    assert_ne!(port, 0);

    server.publish_timetable(r#"{"train":"101","stops":["Alpha","Beta"]}"#.to_owned());
    server.publish_frame(0, Box::new(|| Ok(b"jpeg-bytes".to_vec())));
    let ready_deadline = Instant::now() + Duration::from_secs(5);
    while !server.ready(0) && Instant::now() < ready_deadline {
        std::thread::sleep(Duration::from_millis(5));
    }
    std::thread::sleep(Duration::from_millis(20));

    // Valid token gets page and encrypted timetable.
    let (status, body) = http_get(port, &format!("/rozklad?t={}", secrets.token));
    assert_eq!(status, 200);
    assert!(String::from_utf8_lossy(&body).contains("<title>RuSzyna</title>"));

    let (status, body) = http_get(port, &format!("/api/timetable.json?t={}", secrets.token));
    assert_eq!(status, 200);
    let plain = String::from_utf8(decrypt_base64(&body, &secrets.key)).expect("utf8 json");
    assert!(plain.contains("\"train\":\"101\""));

    // Missing or wrong token returns only 403 refusal on every endpoint and leaks nothing.
    for path in [
        "/",
        "/rozklad",
        "/ekran",
        "/api/timetable.json",
        "/events",
        "/screen/0.jpg",
        "/rozklad?t=wrong",
        "/api/timetable.json?t=wrong",
        "/screen/0.jpg?t=wrong",
    ] {
        let (status, body) = http_get(port, path);
        assert_eq!(status, 403, "expected 403 for {path}");
        let text = String::from_utf8_lossy(&body);
        assert!(!text.contains("<title>"), "leaked page on {path}");
        assert!(!text.contains("101"), "leaked timetable on {path}");
        assert!(!text.contains("jpeg-bytes"), "leaked image on {path}");
    }
    let (status, _) = http_post_touch(
        port,
        "wrong",
        &secrets.key,
        1,
        r#"{"seat":"x","n":1,"screen":0,"x":0.5,"y":0.5}"#,
    );
    assert_eq!(status, 403);

    // Paths outside its own page are never answered, even with the right token.
    for path in [
        "/index.html",
        "/etc/passwd",
        "/../Cargo.toml",
        "/api/other",
        "/screen/99.jpg",
    ] {
        assert_eq!(
            http_get(port, &format!("{path}?t={}", secrets.token)).0,
            404,
            "path {path} must be 404"
        );
    }

    // Wrong, cut, and replayed encrypted touch messages do nothing.
    let mut sse = open_sse(port, &secrets, 0);
    let mut seat = String::new();
    for _ in 0..8 {
        let (event, data) = read_sse_event(&mut sse);
        if event == "seat" {
            let plain = String::from_utf8(decrypt_base64(data.as_bytes(), &secrets.key)).expect("seat utf8");
            seat = serde_json::from_str(&plain).expect("seat json string");
            break;
        }
    }
    assert!(!seat.is_empty());
    let wrong_key = vec![0x99; crypto::KEY_BYTES];
    assert_eq!(
        http_post_touch(
            port,
            &secrets.token,
            &wrong_key,
            1,
            &format!(r#"{{"seat":"{seat}","n":1,"screen":0,"x":0.5,"y":0.5}}"#),
        )
        .0,
        403
    );
    let sealed_good = crypto::hex(
        &crypto::seal(
            format!(r#"{{"seat":"{seat}","n":1,"screen":0,"x":0.5,"y":0.5}}"#).as_bytes(),
            &secrets.key,
            2,
        )
        .expect("seal"),
    );
    let cut_hex = &sealed_good[..sealed_good.len() / 2];
    let cut_req = format!(
        "POST /touch?t={}&m={cut_hex} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        secrets.token
    );
    assert_eq!(http_exchange(port, cut_req.as_bytes()).0, 403);
    assert!(server.take_touches().is_empty());

    // Valid touch accepted once, replay refused.
    let good_req = format!(
        "POST /touch?t={}&m={sealed_good} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        secrets.token
    );
    assert_eq!(http_exchange(port, good_req.as_bytes()).0, 200);
    assert_eq!(http_exchange(port, good_req.as_bytes()).0, 403);
    assert_eq!(server.take_touches().len(), 1);
    drop(sse);

    // Cut HTTP request (EOF before headers finish), broken requests, and oversized (> 8 KiB) requests do no harm.
    {
        let mut cut = TcpStream::connect(("127.0.0.1", port)).expect("connect cut");
        let _ = cut.write_all(b"GET /rozklad?t=");
    }
    let _ = http_exchange(port, b"NOT_HTTP\r\n\r\n");
    let _ = http_exchange(port, b"GET \xFF\xFE HTTP/1.1\r\n\r\n");
    let huge = format!(
        "GET /rozklad?t={} HTTP/1.1\r\nX-Pad: {}\r\n\r\n",
        secrets.token,
        "A".repeat(12_000)
    );
    let (status, _) = http_exchange(port, huge.as_bytes());
    assert!(status == 0 || status == 400 || status == 413 || status == 431);

    // Server stays healthy after malformed, cut, replayed, and oversized traffic.
    let (status, _) = http_get(port, &format!("/ekran?t={}", secrets.token));
    assert_eq!(status, 200);

    // Dropping the server stops listening immediately.
    drop(server);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

/// Builds a tiny, completely self-contained scenery and made-up cab in `root`:
/// - two equal-size quads (`dual_left`, `dual_right`) sharing one material (`screen_mat`) with a 2 px UV gap,
/// - one overlaid cab control button (`btn_dash` -> `instrumentlight_sw`) sitting 5 mm in front of the left half of `dual_left`,
/// - one Lua screen (`panel.lua`) drawing blue on the left half and green on the right half, turning the left half red when touched.
///
/// The names of the two quads begin with `screen`.
fn write_made_up_world(root: &Path, screen: &str) {
    let scenery = root.join("scenery");
    let vehicle = root.join("dynamic/phonecab");
    std::fs::create_dir_all(&scenery).expect("scenery dir");
    std::fs::create_dir_all(&vehicle).expect("vehicle dir");

    std::fs::write(
        scenery.join("phone_test.scn"),
        "FirstInit\n\
         node -1 0 long track normal 1000 1.435 0.15 25 20 0 flat unvis\n\
         0 0.2 0 0\n0 0 0\n0 0 0\n0 0.2 1000 0\n0\nendtrack\n\
         trainset pt101 long 300 0.1\n\
         node -1 0 PT1 dynamic phonecab none pt1 0 headdriver 0 0 enddynamic\n\
         endtrainset\n\
         time 12:00 4:30 20:00 endtime\n",
    )
    .expect("write scn");

    std::fs::write(
        scenery.join("pt101.txt"),
        " _______________________________________________________________________\n\
         [ Rodzaj i numer pociagu                         | 101                  ]\n\
         [________________________________________________|______________________]\n\
         [                                                | Testowo              ]\n\
         [ Relacja pociagu                                | Probowice            ]\n\
         [________________________________________________|______________________]\n\
         [ Wymagany % masy hamujacej / max predkosc       | 65% / 80             ]\n\
         [________________________________________________|______________________]\n\
         [ Seria i obciazenie lokomotywy                  | PT1 80               ]\n\
         [________________________________________________|______________________]\n\
         [   0.4 |    80 | Testowo                          1      | |      ]\n\
         [       |       | R1,H                             1  10.05 |      ]\n\
         [       |       |----------------------------------1--------|------]\n\
         [   3.4 |       | Probowice                        1  10.10 |      ]\n\
         [       |       | R1,H                             1      | |      ]\n\
         [_______|_______|__________________________________1________|______]\n",
    )
    .expect("write timetable");

    std::fs::write(
        vehicle.join("pt1.fiz"),
        "Param. Category=train M=80000 Mred=14000 Vmax=125 PWR=2000 SandCap=400 HeatingP=400 LightP=1\n\
         Dimensions: L=16 H=4.25 W=2.90 Cx=0.45 CoGH=1.75 Floor=1.45\n\
         Wheels: D=1.250 Tw=1.435 AIM=1800 Axle=Bo'Bo' BearingType=Roll Ad=2.9 Bd=8.6 Rmin=90\n\
         Brake: BrakeValve=LSt Size=16 NBpA=4 MBF=80 MaxBP=3.9 MaxLBP=3.8 MaxASBP=1.2 BCN=8 BCR=0.11 BCD=0.06 BCM=5.4 BCS=1.1 BSA=0.5 BRE=0.9 BM=P10-Bg Vv=0.80 MinCP=7.2 MaxCP=8.8 CompressorSpeed=0.055 HiPP=5.0 LoPP=3.4\n\
         Doors: OpenCtrl=Passenger CloseCtrl=Passenger OpenSpeed=70 CloseSpeed=60 DoorMaxShiftL=80 DoorMaxShiftR=80 DoorOpenMethod=Rotate\n\
         BuffCoupl. CType=Screw kB=9000 DmaxB=0.11 FmaxB=700 kC=5000 DmaxC=0.12 FmaxC=850 beta=0.55 AllowedFlag=103 ControlType=pt1\n\
         Cntrl. BrakeSystem=Pneumatic BCPN=6 BDelay1=20 BDelay2=8 BDelay3=42 BDelay4=20 BrakeDelays=GPR BrakeHandle=FV4a LocBrakeHandle=FD1 LocalBrake=PneumaticBrake ManualBrake=Yes ASB=Manual MCPN=25 SCPN=3 AutoRelay=No IniCDelay=0.4 SCDelay=0.25 SCDDelay=0.06 MaxTachoSpeed=150\n\
         -1 0.55 -1 13 Pneumatic\n0 0.5 -1 8 Pneumatic\n1 0.45 -1 8 Pneumatic\n2 0.42 -1 8 Pneumatic\n3 0.39 -1 8 Pneumatic\n4 0.36 -1 8 Pneumatic\n5 0.33 -1 9 Pneumatic\n6 0 -1 17 Pneumatic\n\
         Security: AwareSystem=Active,CabSignal AwareMinSpeed=12 AwareDelay=60 SoundSignalDelay=3 EmergencyBrakeDelay=3 MaxHoldTime=1.5 RadioStop=Yes\n\
         Clima: Heating=Main\n\
         Light: Light=Generator LGeneratorEngine=Main LMaxVoltage=110 LMaxCurrent=120 AlterLight=Accumulator AlterLCap=160 AlterLRS=Generator AlterLMaxVoltage=110\n\
         Power: EnginePower=CurrentCollector MaxVoltage=3600 MaxCurrent=1300 MinH=0.45 MaxH=2.25 CSW=1.35 MinV=1800 MinPress=3.5 MaxPress=5.0 PhysicalLayout=3\n\
         Engine: EngineType=ElectricSeriesMotor Volt=1500 Trans=19:73 WindingRes=0.2 nmax=2150\n\
         MotorParamTable:\n0 22.47 250 148.6 250\n1 18.9 285 125 285\nEND-MPT\n\
         Circuit: CircuitRes=0.1 IminLo=300 IminHi=400 ImaxLo=480 ImaxHi=640\n\
         RList: Size=1 RVent=Automatic RVentnmax=1800 RVentCutOff=0.5\n0 0 0 0 0\n1 11.6 1 4 1\nEND-RL\n",
    )
    .expect("write fiz");

    std::fs::write(
        vehicle.join("pt1.mmd"),
        "models: pt1_body.t3d\nendmodels\n\
         cab1definition:\n\
           cablight: 60 56 48 150 140 120 80 74 62\n\
           -1.35 1.45 2.0 1.35 1.45 5.0\n\
           driver1angle: 0 0\n\
           driver1pos: 0 2.8 3.0\n\
           driver1sitpos: 0 2.6 3.2\n\
           cab1model: pt1_cab.t3d\n\
           battery_sw: btn_bat rot 0.1 0 0\n\
           instrumentlight_sw: btn_dash mov -0.005 0 0\n\
           luascreen: { panel.lua target: dual_left }\n"
            .replace("dual", screen),
    )
    .expect("write mmd");

    std::fs::write(
        vehicle.join("pt1_body.t3d"),
        "parent: none\ntype: mesh\nname: body\nanim: false\n\
         ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\n\
         maxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n\
         numverts: 3\n0\n-1 0 1 0 0\n1 0 1 1 0\n0 0 2 0 1\n",
    )
    .expect("write body t3d");

    // In .t3d, turn_axes maps (x, y, z) -> (-x, z, y).
    // Quads at y = 4.0 face -Z in model space (normal (0, 0, -1) towards the driver at z = 3.2).
    // btn_dash sits at y = 3.995 (0.005 m in front of dual_left along its outward normal), covering
    // the left half of dual_left (x in [0.0, -0.2] in .t3d -> [0.0, 0.2] in model space).
    std::fs::write(
        vehicle.join("pt1_cab.t3d"),
        "parent: none\ntype: mesh\nname: dual_left\nanim: false\n\
         ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: true\nwire: false\nwiresize: 1\nopacity: 100\nmap: screen_mat\n\
         maxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n\
         numverts: 6\n\
         0\n\
         0.0 4.0 2.0 0.0 0.0\n\
         -0.4 4.0 2.4 0.4995 1.0\n\
         -0.4 4.0 2.0 0.4995 0.0\n\
         0\n\
         0.0 4.0 2.0 0.0 0.0\n\
         0.0 4.0 2.4 0.0 1.0\n\
         -0.4 4.0 2.4 0.4995 1.0\n\
         parent: none\ntype: mesh\nname: dual_right\nanim: false\n\
         ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: true\nwire: false\nwiresize: 1\nopacity: 100\nmap: screen_mat\n\
         maxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n\
         numverts: 6\n\
         0\n\
         -0.5 4.0 2.0 0.5005 0.0\n\
         -0.9 4.0 2.4 1.0 1.0\n\
         -0.9 4.0 2.0 1.0 0.0\n\
         0\n\
         -0.5 4.0 2.0 0.5005 0.0\n\
         -0.5 4.0 2.4 0.5005 1.0\n\
         -0.9 4.0 2.4 1.0 1.0\n\
         parent: none\ntype: mesh\nname: btn_dash\nanim: false\n\
         ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\n\
         maxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n\
         numverts: 6\n\
         0\n\
         0.0 3.995 2.0 0.0 0.0\n\
         -0.2 3.995 2.4 1.0 1.0\n\
         -0.2 3.995 2.0 1.0 0.0\n\
         0\n\
         0.0 3.995 2.0 0.0 0.0\n\
         0.0 3.995 2.4 0.0 1.0\n\
         -0.2 3.995 2.4 1.0 1.0\n\
         parent: none\ntype: mesh\nname: btn_bat\nanim: false\n\
         ambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0\n\
         selfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\n\
         maxdistance: -1\nmindistance: 0\n\
         transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\n\
         numverts: 3\n\
         0\n\
         0.5 3.9 2.0 0 0\n0.6 3.9 2.0 1 0\n0.5 3.9 2.1 0 1\n"
            .replace("dual", screen),
    )
    .expect("write cab t3d");

    std::fs::write(
        vehicle.join("panel.lua"),
        "local screen = {}\n\
         local touched = false\n\
         function screen.render(state)\n\
             for _, _ in ipairs(state.touches or {}) do\n\
                 touched = true\n\
             end\n\
             local img = eu07.image(512, 256, { 20, 200, 60 })\n\
             img:fill_rect(0, 0, 256, 256, touched and { 220, 40, 40 } or { 20, 60, 220 })\n\
             return img\n\
         end\n\
         return screen\n",
    )
    .expect("write panel.lua");
}

/// What is to happen to the world: [`LOST`] or [`BROKEN`].
type Fate = Arc<AtomicU8>;
/// The session is over, as its host would say.
const LOST: u8 = 1;
/// The world breaks.
const BROKEN: u8 = 2;

struct FatedMaker(RunningMaker, Fate);

struct Fated(Box<dyn World>, Fate);

impl WorldMaker for FatedMaker {
    fn prepare(&mut self, wish: Wish, watch: &Watch) -> Result<Wish, LoadFailure> {
        self.0.prepare(wish, watch)
    }

    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let mut made = Box::new(self.0).make(content, watch)?;
        made.world = Box::new(Fated(made.world, self.1));
        Ok(made)
    }
}

impl World for Fated {
    fn step(&mut self, dt: f64, me: &Me) {
        assert_ne!(
            self.1.load(Ordering::Acquire),
            BROKEN,
            "the world breaks for the test"
        );
        self.0.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        self.0.act(act);
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<VehicleWalk>) {
        self.0.know_form(kind, form);
    }

    fn show(&mut self, scene: &mut Scene) {
        self.0.show(scene);
    }

    fn take_news(&mut self) -> Vec<News> {
        let mut news = self.0.take_news();
        if self
            .1
            .compare_exchange(LOST, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            // with this reason Enter joins again
            news.push(News::Over(Message {
                key: "net.refused.password".to_owned(),
                ..Message::plain("no")
            }));
        }
        news
    }

    fn pace(&self, wanted: Pace) -> Pace {
        self.0.pace(wanted)
    }
}

fn begin_in(world: PathBuf, fate: Fate) -> Begin {
    let maker = RunningMaker {
        vehicle: Some("PT1".to_owned()),
        ..RunningMaker::default()
    };
    Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: "phone_test.scn".into(),
            seed: 1,
            ..Wish::default()
        },
        maker: Box::new(FatedMaker(maker, fate)),
        live_weather: false,
    }
}

struct MadeUpDrive {
    fate: Fate,
    _gpu: Gpu,
    game: Game,
    target: Offscreen,
    _home: tempfile::TempDir,
    _world: tempfile::TempDir,
}

impl MadeUpDrive {
    fn start(threaded: bool) -> Option<Self> {
        let gpu = match Gpu::headless(&GpuOptions::default()) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("headless gpu unavailable, skipping cab test: {error}");
                return None;
            }
        };
        let world = tempfile::tempdir().expect("world dir");
        write_made_up_world(world.path(), "dual");
        let home = tempfile::tempdir().expect("home dir");
        let folders = Folders::at(home.path()).expect("folders");
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::Low;
        let setup = Setup {
            settings,
            settings_dir: Some(folders.settings.clone()),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: Some(folders.cache.clone()),
            pictures: None,
            system_language: Some("en_GB".into()),
            sound: false,
            threaded,
            lent: Vec::new(),
        };
        let fate = Fate::default();
        let begin = begin_in(world.path().to_owned(), Arc::clone(&fate));
        let game = Game::new(&gpu, setup, begin).expect("start game");
        let target = Offscreen::new(&gpu, 320, 180);
        let mut drive = Self {
            fate,
            _gpu: gpu,
            game,
            target,
            _home: home,
            _world: world,
        };
        drive.load();
        Some(drive)
    }

    fn load(&mut self) {
        self.until("loaded", |drive| drive.game.progress() != Some(Progress::Loading));
        assert_eq!(
            self.game.progress(),
            Some(Progress::Playing),
            "{:?}",
            self.game.fault()
        );
        self.frames(30);
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&mut Self) -> bool) {
        let start = Instant::now();
        while !is_so(self) {
            self.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 120, "never {what}");
        }
    }

    /// The names of the screens the phone is offered, after there was time enough to look at the cab several times.
    fn screens(&mut self) -> Vec<String> {
        let phone = self.game.phone();
        let (port, secrets) = (phone.port().expect("it listens"), phone.secrets().clone());
        let _watching = open_sse(port, &secrets, 0);
        let begun = Instant::now();
        self.until("screens", |drive| {
            begun.elapsed() > Duration::from_secs(1) && !drive.game.phone().screen_names().is_empty()
        });
        self.game.phone().screen_names().to_vec()
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), STEP, &[]);
        }
    }

    fn play(&mut self) -> &mut Play {
        self.game.play().expect("playing")
    }

    fn told(&mut self, name: &str) -> Option<Value> {
        let scene = self.play().scene().clone();
        scene.displays.cab.as_ref()?.values.get(name).cloned()
    }
}

fn decode_jpeg_rgb_center(jpeg: &[u8]) -> [u8; 3] {
    let img = image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg)
        .expect("decode jpeg")
        .to_rgb8();
    let p = img.get_pixel(img.width() / 2, img.height() / 2);
    p.0
}

#[test]
fn made_up_cab_serves_timetable_splits_dual_screens_and_routes_taps_through_play() {
    let _turn = turn();
    let Some(mut drive) = MadeUpDrive::start(false) else {
        return;
    };

    // Off by default: nothing listens.
    assert!(!drive.game.phone().is_running());

    // Turn battery on so the cab Lua screen runs.
    for phase in [Phase::Press, Phase::Release] {
        drive
            .play()
            .act(Act::Input(InputEvent::new(Command::BatteryEnable, phase)));
        drive.frames(20);
    }
    assert_eq!(drive.told("battery"), Some(Value::Bool(true)));
    assert_eq!(drive.told("universal3"), Some(Value::Bool(false)));

    // Start phone server strictly on 127.0.0.1 with ephemeral port 0.
    let port = drive
        .game
        .phone()
        .start_local(0, Language::English)
        .expect("start local phone server");
    let secrets = drive.game.phone().secrets().clone();

    // Open SSE stream for screen 0 so the server marks screen 0 as watched and issues a seat secret.
    let mut sse0 = open_sse(port, &secrets, 0);
    let mut seat = String::new();
    for _ in 0..8 {
        let (event, data) = read_sse_event(&mut sse0);
        if event == "seat" {
            let plain = String::from_utf8(decrypt_base64(data.as_bytes(), &secrets.key)).expect("seat utf8");
            seat = serde_json::from_str(&plain).expect("seat json string");
            break;
        }
    }
    assert!(!seat.is_empty(), "SSE stream never delivered seat secret");

    // Pump frames with real wall-clock steps (> 200 ms) so timetable and screens publish.
    let deadline = Instant::now() + Duration::from_secs(10);
    while drive.game.phone().screen_names().len() < 2 {
        assert!(Instant::now() < deadline, "dual screens never appeared");
        drive.frames(5);
        std::thread::sleep(Duration::from_millis(40));
    }

    // Two equal-size quads sharing one texture are exposed as two selectable screens.
    assert_eq!(
        drive.game.phone().screen_names(),
        &["dual_left 1".to_owned(), "dual_left 2".to_owned()]
    );

    // Timetable arrives encrypted once Scene::facts.service publishes (every 500 ms) and contains the stops from pt101.txt.
    let tt_json = loop {
        assert!(Instant::now() < deadline, "timetable never populated");
        let (status, tt_body) = http_get(port, &format!("/api/timetable.json?t={}", secrets.token));
        assert_eq!(status, 200);
        let json = String::from_utf8(decrypt_base64(&tt_body, &secrets.key)).expect("tt utf8");
        if json.contains("Testowo") {
            break json;
        }
        drive.frames(5);
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(tt_json.contains("Probowice"), "timetable missing stop: {tt_json}");

    // Wait for first screen 0 JPEG frame (blue left half).
    let jpeg0 = loop {
        assert!(Instant::now() < deadline, "screen 0 frame never arrived");
        drive.frames(3);
        std::thread::sleep(Duration::from_millis(40));
        let (status, body) = http_get(port, &format!("/screen/0.jpg?t={}", secrets.token));
        if status == 200 && !body.is_empty() {
            break crypto::open(&body, &secrets.key).expect("decrypt jpeg 0");
        }
    };
    let [r, g, b] = decode_jpeg_rgb_center(&jpeg0);
    assert!(
        b > 150 && r < 80 && g < 110,
        "expected blue left screen, got [{r},{g},{b}]"
    );

    // Check screen 1 independently: crops the green right half of the shared texture.
    let _sse1 = open_sse(port, &secrets, 1);
    let jpeg1 = loop {
        assert!(Instant::now() < deadline, "screen 1 frame never arrived");
        drive.frames(3);
        std::thread::sleep(Duration::from_millis(40));
        let (status, body) = http_get(port, &format!("/screen/1.jpg?t={}", secrets.token));
        if status == 200 && !body.is_empty() {
            break crypto::open(&body, &secrets.key).expect("decrypt jpeg 1");
        }
    };
    let [r, g, b] = decode_jpeg_rgb_center(&jpeg1);
    assert!(
        g > 150 && r < 80 && b < 110,
        "expected green right screen, got [{r},{g},{b}]"
    );

    // Tap 1: on the left half of screen 0 where btn_dash (instrumentlight_sw) lies 5 mm in front.
    drive.frames(1);
    let (status, _) = http_post_touch(
        port,
        &secrets.token,
        &secrets.key,
        1,
        &format!(r#"{{"seat":"{seat}","n":1,"screen":0,"x":0.25,"y":0.5}}"#),
    );
    assert_eq!(status, 200);

    // Replaying the same touch number must be refused and must not toggle the switch back.
    let (replay_status, _) = http_post_touch(
        port,
        &secrets.token,
        &secrets.key,
        99,
        &format!(r#"{{"seat":"{seat}","n":1,"screen":0,"x":0.25,"y":0.5}}"#),
    );
    assert_eq!(replay_status, 403);

    let tap_deadline = Instant::now() + Duration::from_secs(5);
    while drive.told("universal3") != Some(Value::Bool(true)) {
        assert!(
            Instant::now() < tap_deadline,
            "tap on overlaid cab button never reached Play (universal3={:?})",
            drive.told("universal3")
        );
        drive.frames(4);
        std::thread::sleep(Duration::from_millis(20));
    }

    // Confirm the overlaid button intercepted the tap (screen 0 stays blue).
    std::thread::sleep(Duration::from_millis(250));
    drive.frames(10);
    let (status, body) = http_get(port, &format!("/screen/0.jpg?t={}", secrets.token));
    assert_eq!(status, 200);
    let [r, _g, b] = decode_jpeg_rgb_center(&crypto::open(&body, &secrets.key).expect("decrypt jpeg"));
    assert!(
        b > 150 && r < 80,
        "overlaid button should have intercepted touch, got r={r}, b={b}"
    );

    // Tap 2: on the right half of screen 0 (no button over it) reaches panel.lua and turns screen 0 red.
    let (status, _) = http_post_touch(
        port,
        &secrets.token,
        &secrets.key,
        2,
        &format!(r#"{{"seat":"{seat}","n":2,"screen":0,"x":0.75,"y":0.5}}"#),
    );
    assert_eq!(status, 200);

    let touch_deadline = Instant::now() + Duration::from_secs(6);
    loop {
        assert!(
            Instant::now() < touch_deadline,
            "screen touch never turned panel red"
        );
        drive.frames(4);
        std::thread::sleep(Duration::from_millis(50));
        let (status, body) = http_get(port, &format!("/screen/0.jpg?t={}", secrets.token));
        if status == 200 && !body.is_empty() {
            let [r, _g, b] =
                decode_jpeg_rgb_center(&crypto::open(&body, &secrets.key).expect("decrypt jpeg"));
            if r > 150 && b < 80 {
                break;
            }
        }
    }

    // Drain at least one SSE event to confirm SSE framing works end-to-end.
    let (event, _data) = read_sse_event(&mut sse0);
    assert!(!event.is_empty());

    // Turning phone off closes the port and leaves nothing listening.
    drop(sse0);
    drop(_sse1);
    drive.game.phone().configure(false, 7424);
    drive.frames(1);
    assert!(!drive.game.phone().is_running());
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err());
}

fn refuses(port: u16) -> bool {
    TcpStream::connect(("127.0.0.1", port)).is_err()
}

/// A drive after which comes another one in the same game, in a cab whose screens have other names.
fn two_drives() -> Option<(MadeUpDrive, tempfile::TempDir)> {
    let mut drive = MadeUpDrive::start(false)?;
    let second = tempfile::tempdir().expect("world dir");
    write_made_up_world(second.path(), "other");
    let (root, fate) = (second.path().to_owned(), Arc::clone(&drive.fate));
    drive.game.set_ways(Ways {
        again: Some(Arc::new(move |_| Ok(begin_in(root.clone(), Arc::clone(&fate))))),
        ..Ways::default()
    });
    Some((drive, second))
}

impl MadeUpDrive {
    /// The session is over: its page is shown, with the world still there.
    fn lose(&mut self) {
        self.fate.store(LOST, Ordering::Release);
        self.frames(5);
        assert_eq!(self.fate.load(Ordering::Acquire), 0, "the world hasn't told it");
        assert_eq!(self.game.progress(), Some(Progress::Playing));
    }

    /// The player presses the first button of that page.
    fn begin_second(&mut self) {
        self.game.event(Event::Key(Key::Enter, true));
        self.game.event(Event::Key(Key::Enter, false));
        self.frames(1);
        assert_eq!(self.game.progress(), Some(Progress::Loading));
    }
}

/// The phone is served only while something is played.
#[test]
fn phone_ends_with_the_session_and_begins_anew_with_the_next() {
    let _turn = turn();
    let Some((mut drive, _second)) = two_drives() else {
        return;
    };
    let port = drive
        .game
        .phone()
        .start_local(0, Language::English)
        .expect("start");
    let secrets = drive.game.phone().secrets().clone();
    drive.frames(3);
    assert!(drive.game.phone().is_running() && !refuses(port));
    drive.lose();
    assert!(!drive.game.phone().is_running() && refuses(port));
    drive.begin_second();
    assert!(!drive.game.phone().is_running() && refuses(port));
    drive.load();

    let again = drive.game.phone().port().expect("it listens again");
    let others = drive.game.phone().secrets().clone();
    assert!(others.token != secrets.token && others.key != secrets.key);
    assert_eq!(http_get(again, &format!("/?t={}", secrets.token)).0, 403);
}

/// Both cabs are the first of their drive, so their number is the same.
#[test]
fn second_drive_has_no_screens_of_the_first() {
    let _turn = turn();
    let Some((mut drive, _second)) = two_drives() else {
        return;
    };
    drive
        .game
        .phone()
        .start_local(0, Language::English)
        .expect("start");
    assert_eq!(drive.screens(), ["dual_left 1", "dual_left 2"]);
    drive.lose();
    drive.begin_second();
    drive.load();
    assert_eq!(drive.screens(), ["other_left 1", "other_left 2"]);
}

/// What the player sees then is the page of the fault.
#[test]
fn phone_ends_when_the_world_breaks() {
    let _turn = turn();
    let Some(mut drive) = MadeUpDrive::start(true) else {
        return;
    };
    let port = drive
        .game
        .phone()
        .start_local(0, Language::English)
        .expect("start");
    drive.frames(3);
    assert!(drive.game.phone().is_running() && !refuses(port));
    drive.fate.store(BROKEN, Ordering::Release);
    drive.until("broken", |drive| drive.game.fault().is_some());
    assert!(!drive.game.phone().is_running() && refuses(port));
}
