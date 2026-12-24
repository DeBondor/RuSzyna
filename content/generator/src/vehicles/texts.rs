// SPDX-License-Identifier: MPL-2.0
//! The definitions of the vehicles: what they can do (`.fiz`), what of their models moves and how the cabs are worked
//! (`.mmd`), and what one can walk on and sit on (`.walk.toml`).
//!
//! The figures are made up, but they fit each other: the motors reach the power at the voltage, the brakes hold the mass.

use std::fmt::Write;

use super::coach;
use super::inside::{self, Inside};
use super::{cab, loco, wagons};
use crate::math::{V3, num};

/// The name of a file and what is in it.
type Text = (String, String);

/// All files, by their names in the folder of the vehicles.
pub fn all() -> Vec<Text> {
    let own = |name: &str, text: String| (name.to_owned(), text);
    vec![
        own("tek4.fiz", loco_fiz()),
        own("tek4.mmd", loco_mmd()),
        own("tek4.walk.toml", loco_walk()),
        own(cab::SCRIPT.0, cab::SCRIPT.1.to_owned()),
        own("twp2a.fiz", coach_fiz("siedzenia otwarte / open saloon", 64)),
        own("twp2a.mmd", coach_mmd("twp2a")),
        own("twp2a.walk.toml", coach_walk(Inside::Open)),
        own("twp2b.fiz", coach_fiz("przedzialy / compartments", 48)),
        own("twp2b.mmd", coach_mmd("twp2b")),
        own("twp2b.walk.toml", coach_walk(Inside::Compartments)),
        own("twe1.fiz", wagon_fiz(&OPEN)),
        own("twe1.mmd", wagon_mmd("twe1", "  loads: { coal: twe1_wegiel }\n")),
        own("twk1.fiz", wagon_fiz(&COVERED)),
        own("twk1.mmd", wagon_mmd("twk1", "")),
    ]
}

/// The positions of the controller: with the motors in one row, and in two.
const SERIES: usize = 14;
const PARALLEL: usize = 11;

/// The starting resistors: a row has the position, the resistance, the branches, the motors in each, and whether the
/// relay may go on by itself.
fn resistors() -> String {
    let mut out = String::from("0 0 0 0 0\n");
    let mut row = |i: usize, ohms: f64, branches: usize, motors: usize| {
        let _ = writeln!(out, "{i} {} {branches} {motors} 1", num(ohms, 2));
    };
    let left = |i: usize, of: usize| (of - i) as f64 / of as f64;
    for i in 1..=SERIES {
        // the steps get smaller as the speed rises
        let x = left(i, SERIES) * SERIES as f64 / (SERIES - 1) as f64;
        row(i, 11.6 * x * (0.55 + 0.45 * x), 1, 4);
    }
    for i in 1..=PARALLEL {
        let x = left(i, PARALLEL) * PARALLEL as f64 / (PARALLEL - 1) as f64;
        row(SERIES + i, 2.9 * x * (0.6 + 0.4 * x), 2, 2);
    }
    out
}

fn loco_fiz() -> String {
    let positions = SERIES + PARALLEL;
    format!(
        "// TEK-4: an invented electric locomotive, 80 t, 2000 kW, 125 km/h. Written by content-generator.\n\
         Param. Category=train M=80000 Mred=14000 Vmax=125 PWR=2000 SandCap=400 HeatingP=400 LightP=1\n\
         Dimensions: L={length} H=4.25 W=2.90 Cx=0.45 CoGH=1.75 Floor=1.45\n\
         Wheels: D=1.250 Tw=1.435 AIM=1800 Axle=Bo'Bo' BearingType=Roll Ad={base} Bd={pivots} Rmin=90\n\
         Brake: BrakeValve=LSt Size=16 NBpA=4 MBF=80 MaxBP=3.9 MaxLBP=3.8 MaxASBP=1.2 BCN=8 BCR=0.11 BCD=0.06 BCM=5.4 BCS=1.1 \
         BSA=0.5 BRE=0.9 BM=P10-Bg Vv=0.80 MinCP=7.2 MaxCP=8.8 CompressorSpeed=0.055 HiPP=5.0 LoPP=3.4\n\
         Doors: OpenCtrl=Passenger CloseCtrl=Passenger OpenSpeed=70 CloseSpeed=60 DoorMaxShiftL=80 DoorMaxShiftR=80 \
         DoorOpenMethod=Rotate\n\
         BuffCoupl. CType=Screw kB=9000 DmaxB=0.11 FmaxB=700 kC=5000 DmaxC=0.12 FmaxC=850 beta=0.55 AllowedFlag=103 \
         ControlType=tek4\n\
         \n\
         Cntrl. BrakeSystem=Pneumatic BCPN=6 BDelay1=20 BDelay2=8 BDelay3=42 BDelay4=20 BrakeDelays=GPR BrakeHandle=FV4a \
         LocBrakeHandle=FD1 LocalBrake=PneumaticBrake ManualBrake=Yes ASB=Manual MCPN={positions} SCPN=3 \
         AutoRelay=No IniCDelay=0.4 SCDelay=0.25 SCDDelay=0.06 MaxTachoSpeed=150\n\
         {table}\n\
         Security: AwareSystem=Active,CabSignal AwareMinSpeed=12 AwareDelay=60 SoundSignalDelay=3 EmergencyBrakeDelay=3 \
         MaxHoldTime=1.5 RadioStop=Yes\n\
         Clima: Heating=Main\n\
         Light: Light=Generator LGeneratorEngine=Main LMaxVoltage=110 LMaxCurrent=120 AlterLight=Accumulator AlterLCap=160 \
         AlterLRS=Generator AlterLMaxVoltage=110\n\
         Power: EnginePower=CurrentCollector MaxVoltage=3600 MaxCurrent=1300 MinH=0.45 MaxH=2.25 CSW=1.35 \
         MinV=1800 MinPress=3.5 MaxPress=5.0 PhysicalLayout=3\n\
         Engine: EngineType=ElectricSeriesMotor Volt=1500 Trans=19:73 WindingRes=0.2 nmax=2150\n\
         \n\
         MotorParamTable:\n{motors}END-MPT\n\
         \n\
         Circuit: CircuitRes=0.1 IminLo=300 IminHi=400 ImaxLo=480 ImaxHi=640\n\
         \n\
         RList: Size={positions} RVent=Automatic RVentnmax=1800 RVentCutOff=0.5\n{resistors}END-RL\n",
        length = num(2.0 * loco::HALF, 2),
        base = num(loco::BOGIE.base, 2),
        pivots = num(2.0 * loco::BOGIE.y, 2),
        table = brake_table(),
        motors = motors(),
        resistors = resistors(),
    )
}

/// The pressures at the positions of the driver's brake valve. A blank line ends the table.
fn brake_table() -> String {
    let mut out = String::new();
    for (position, pipe, flow) in [
        (-1, 0.55, 13),
        (0, 0.50, 8),
        (1, 0.45, 8),
        (2, 0.42, 8),
        (3, 0.39, 8),
        (4, 0.36, 8),
        (5, 0.33, 9),
        (6, 0.0, 17),
    ] {
        let _ = writeln!(out, "{position} {} -1 {flow} Pneumatic", num(pipe, 2));
    }
    out
}

/// The motors at the full field and with it weakened: the moment and the voltage per current and turn, with the currents
/// at which half of the iron is saturated.
fn motors() -> String {
    let mut out = String::new();
    for (i, (voltage, current)) in [(148.6, 250.0), (125.0, 285.0), (105.0, 325.0), (88.0, 370.0)]
        .into_iter()
        .enumerate()
    {
        let moment = 0.95 * voltage / (2.0 * std::f64::consts::PI);
        let _ = writeln!(
            out,
            "{i} {} {} {} {}",
            num(moment, 2),
            num(current, 0),
            num(voltage, 1),
            num(current, 0)
        );
    }
    out
}

/// A place of a model as the game has it: x to the left, y up, z to the front.
fn game(p: V3) -> String {
    [-p.x, p.z, p.y].map(|c| num(c, 3)).join(" ")
}

/// A place of a model as a list of a `.walk.toml`.
fn place(x: f64, y: f64, z: f64) -> String {
    format!("[{}, {}, {}]", num(-x, 3), num(z, 3), num(y, 3))
}

/// The sound a wheelset makes at each joint of the rails, for the wheelsets at these places from the front to the rear.
fn clatter(places: &[f64]) -> String {
    let mut out = String::from("  wheel_clatter: 25\n");
    for y in places {
        // here ahead of the middle is negative
        let _ = writeln!(out, "    {} testowo/stukot", num(-y, 2));
    }
    out + "  end\n"
}

fn bogie_axles(b: &super::running::Bogie) -> [f64; 4] {
    let half = b.base * 0.5;
    [b.y + half, b.y - half, -b.y + half, -b.y - half]
}

fn loco_mmd() -> String {
    let axles = bogie_axles(&loco::BOGIE);
    let listed = axles.map(|y| num(-y, 2)).join(" ");
    let doors = (loco::DOOR.0 + loco::DOOR.1) * 0.5;
    let mut out = format!(
        "// TEK-4, written by content-generator.\n\
         models: tek4.t3d\n\
         \x20 animations: 4 4 0 4 2 2 0 0 0 0 -1\n\
         \x20 lowpolyinterior: tek4_wnetrze.t3d\n\
         \x20 animwheelprefix: wheel\n\
         \x20 animpantrd1prefix: pantrd1_\n\
         \x20 animpantrd2prefix: pantrd2_\n\
         \x20 animpantrg1prefix: pantrg1_\n\
         \x20 animpantrg2prefix: pantrg2_\n\
         \x20 animpantslprefix: pantsl_\n\
         \x20 pantfactors: {pant} -{pant} 0.1 0.1\n\
         \x20 animdoorprefix: drzwi_kabiny\n\
         endmodels\n\
         locations:\n\
         \x20 doors: -{doors} both {doors} both end\n\
         \x20 tractionmotors: {listed} end\n\
         \x20 bogies: -{bogie} {bogie} end\n\
         endlocations\n\
         // the sounds have names, but no files yet\n\
         sounds:\n{clatter}\
         \x20 tractionmotor: testowo/silnik 150 1 0 0.024 0.2\n\
         \x20 ventilator: testowo/wentylator 100 1 0 1 0\n\
         \x20 brake: testowo/hamulec 100 1 0\n\
         \x20 unbrake: testowo/luzowanie 60\n\
         \x20 releaser: testowo/odluzniacz_start testowo/odluzniacz testowo/odluzniacz_stop 60\n\
         \x20 horn1: testowo/syrena_niska_start testowo/syrena_niska testowo/syrena_niska_stop 900\n\
         \x20 horn2: testowo/syrena_wysoka_start testowo/syrena_wysoka testowo/syrena_wysoka_stop 900\n\
         \x20 pantographup: testowo/pantograf_gora\n\
         \x20 pantographdown: testowo/pantograf_dol\n\
         \x20 compressor: testowo/sprezarka_start testowo/sprezarka testowo/sprezarka_stop 100\n\
         \x20 converter: testowo/przetwornica_start testowo/przetwornica testowo/przetwornica_stop 80\n\
         \x20 dooropen: testowo/drzwi_otwieranie\n\
         \x20 doorclose: testowo/drzwi_zamykanie\n\
         \x20 outernoise: testowo/szum_jazdy 1 0 0.5 0.6\n\
         endsounds\n\
         internaldata:\n\
         \x20 buzzer: testowo/brzeczyk\n\
         \x20 switch: testowo/przelacznik\n\
         \x20 ctrl: testowo/przelacznik\n\
         \x20 relay: testowo/stycznik\n\
         \x20 airsound: testowo/luzowanie 1 0\n\
         \x20 airsound2: testowo/luzowanie 1 0\n",
        pant = num(loco::PANTOGRAPH.0, 2),
        doors = num(doors, 2),
        bogie = num(loco::BOGIE.y, 2),
        clatter = clatter(&axles),
    );
    let gauges = cab::gauges();
    // the box in which the driver may move, as wide as the cab
    let (wide, back, front) = (1.35, loco::PARTITION + 0.1, 7.0);
    for (number, sign) in [(1, 1.0), (2, -1.0)] {
        let floor = loco::FLOOR;
        let (z0, z1) = if sign > 0.0 {
            (back, front)
        } else {
            (-front, -back)
        };
        let turned = |p: V3| V3 {
            x: p.x * sign,
            y: p.y * sign,
            z: p.z,
        };
        let _ = write!(
            out,
            "\ncab{number}definition:\n\
             \x20 cablight: 60 56 48 150 140 120 80 74 62\n\
             \x20 {} {} {} {} {} {}\n\
             \x20 driver{number}angle: 0 -8\n\
             \x20 driver{number}pos: {}\n\
             \x20 driver{number}sitpos: {}\n\
             \x20 cab{number}model: tek4_kabina{number}.t3d\n{gauges}",
            num(-wide, 2),
            num(floor, 2),
            num(z0, 2),
            num(wide, 2),
            num(floor, 2),
            num(z1, 2),
            game(turned(cab::EYES_STANDING)),
            game(turned(cab::EYES_SITTING)),
        );
    }
    out
}

fn loco_walk() -> String {
    let mut out = String::from(
        "# TEK-4: what one can walk through. Written by content-generator.\nversion = 1\n\n\
         # everything is listed here, so nothing needs to be guessed\n[guess]\ndoors = false\npassages = false\n\
         seats = false\nladders = false\n",
    );
    let middle = (loco::DOOR.0 + loco::DOOR.1) * 0.5;
    let width = loco::DOOR.1 - loco::DOOR.0;
    let height = loco::DOOR.2 - loco::FLOOR;
    for (cab, sign) in [(0, 1.0), (1, -1.0)] {
        for (side, number, facing) in [(-1.0, 1, "left"), (1.0, 2, "right")] {
            let name = format!("drzwi_kabiny{}", 2 * cab + number);
            let _ = write!(
                out,
                "\n[[door]]\nname = \"{name}\"\nkind = \"manual\"\nsubmodels = [\"{name}\"]\nposition = {}\n\
                 facing = \"{facing}\"\nwidth = {}\nheight = {}\n\
                 \n[[ladder]]\nname = \"stopnie{}\"\ndoor = \"{name}\"\nbottom = {}\ntop = {}\n",
                place(side * loco::WIDE, sign * middle, loco::FLOOR),
                num(width, 2),
                num(height, 2),
                2 * cab + number,
                place(side * (loco::WIDE + 0.12), sign * middle, loco::STEPS[0]),
                place(side * (loco::WIDE - 0.45), sign * middle, loco::FLOOR),
            );
        }
        let (x, y) = cab::SEAT;
        let _ = write!(
            out,
            "\n[[seat]]\nname = \"maszynista{number}\"\nposition = {}\nfacing = {}\neye = {}\ncushion = 0.5\ndriver = {number}\n",
            place(sign * x, sign * y, loco::FLOOR),
            if sign > 0.0 { "0" } else { "180" },
            num(cab::EYES_SITTING.z - loco::FLOOR, 2),
            number = cab + 1,
        );
        let _ = write!(
            out,
            "\n[[door]]\nname = \"drzwi_maszynowni{number}\"\nkind = \"interior\"\nsubmodels = [\"drzwi_maszynowni{number}\"]\n",
            number = cab + 1,
        );
    }
    out
}

fn coach_fiz(inside: &str, seats: u32) -> String {
    format!(
        "// TWP-2: an invented coach for passengers, {inside}. Written by content-generator.\n\
         Param. Category=train M=36000 Mred=1600 Vmax=140 PWR=0 HeatingP=36 LightP=1\n\
         Load: LoadAccepted=passengers MaxLoad={seats} LoadQ=passengers OverLoadFactor=0.8 LoadSpeed=2.5 UnLoadSpeed=3\n\
         Dimensions: L={length} H=4.05 W=2.84 Cx=0.22 CoGH=1.55 Floor=1.15\n\
         Wheels: D=0.920 Tw=1.435 AIM=520 Axle=2'2' BearingType=Roll Ad={base} Bd={pivots} Rmin=120\n\
         Brake: BrakeValve=ESt3 Size=16 NBpA=4 MBF=48 MaxBP=3.8 BCN=4 BCR=0.12 BCD=0.08 BCM=5.6 BCS=1.0 BSA=0.4 BRE=0.88 BM=P10-Bg \
         Vv=0.12 HiPP=5.0 LoPP=3.4\n\
         Doors: OpenCtrl=Mixed CloseCtrl=Mixed OpenSpeed=0.6 CloseSpeed=0.5 DoorOpenDelay=0.3 DoorCloseDelay=1 \
         DoorMaxShiftL={slide} DoorMaxShiftR={slide} DoorMaxShiftPlug={plug} DoorOpenMethod=Plug DoorClosureWarning=Yes \
         DoorBlocked=Yes\n\
         BuffCoupl. CType=Screw kB=6500 DmaxB=0.11 FmaxB=500 kC=4200 DmaxC=0.12 FmaxC=850 beta=0.5 AllowedFlag=115\n\
         Cntrl. BrakeSystem=Pneumatic BDelay1=20 BDelay2=8 BDelay3=42 BDelay4=20 BrakeDelays=GPR LocalBrake=ManualBrake \
         ManualBrake=Yes\n\
         Clima: Heating=PowerCable HPowerTrans=ElectricPower HMaxVoltage=3000\n\
         Light: Light=Generator LGeneratorEngine=WheelsDriven LMaxVoltage=24 LMaxCurrent=150 AlterLight=Accumulator \
         AlterLCap=300 AlterLRS=Generator AlterLMaxVoltage=24\n",
        length = num(2.0 * coach::HALF, 2),
        base = num(coach::BOGIE.base, 2),
        pivots = num(2.0 * coach::BOGIE.y, 2),
        slide = num(coach::SLIDE, 2),
        plug = num(coach::PLUG, 2),
    )
}

fn coach_mmd(name: &str) -> String {
    let axles = bogie_axles(&coach::BOGIE);
    format!(
        "// {name}, written by content-generator.\n\
         models: twp2.t3d\n\
         \x20 animations: 4 4 0 4 2 0 0 0 0 0 -1\n\
         \x20 lowpolyinterior: {name}_wnetrze.t3d\n\
         \x20 animwheelprefix: wheel\n\
         \x20 animdoorprefix: door\n\
         endmodels\n\
         locations:\n\
         \x20 doors: -{door} both {door} both end\n\
         \x20 bogies: -{bogie} {bogie} end\n\
         endlocations\n\
         // the sounds have names, but no files yet\n\
         sounds:\n{clatter}\
         \x20 brake: testowo/hamulec 100 1 0\n\
         \x20 unbrake: testowo/luzowanie 60\n\
         \x20 departuresignal: testowo/sygnal_odjazdu testowo/sygnal_odjazdu testowo/sygnal_odjazdu 40\n\
         \x20 dooropen: testowo/drzwi_otwieranie\n\
         \x20 doorclose: testowo/drzwi_zamykanie\n\
         \x20 outernoise: testowo/szum_jazdy 1 0 0.5 0.6\n\
         endsounds\n",
        door = num(coach::DOOR, 2),
        bogie = num(coach::BOGIE.y, 2),
        clatter = clatter(&axles),
    )
}

fn coach_walk(kind: Inside) -> String {
    let mut out = String::from(
        "# TWP-2: what one can walk through. Written by content-generator.\nversion = 1\n\n\
         # the doors are found by their names in the .mmd\n[guess]\npassages = false\nseats = false\nladders = false\n",
    );
    for (end, sign) in [("front", 1.0), ("rear", -1.0)] {
        let _ = write!(
            out,
            "\n[[gangway]]\nend = \"{end}\"\nposition = {}\nwidth = 0.9\nheight = 2\n",
            place(0.0, sign * coach::HALF, coach::FLOOR),
        );
    }
    for (i, seat) in inside::seats(kind).iter().enumerate() {
        let _ = write!(
            out,
            "\n[[seat]]\nname = \"miejsce{}\"\nposition = {}\nfacing = {}\neye = 1.2\ncushion = 0.46\n",
            i + 1,
            place(seat.x, seat.y, coach::FLOOR),
            if seat.ahead { "0" } else { "180" },
        );
    }
    out
}

struct Wagon {
    what: &'static str,
    mass: u32,
    load: &'static str,
    height: &'static str,
    drag: &'static str,
    gravity: &'static str,
}

const OPEN: Wagon = Wagon {
    what: "TWE-1: an invented open freight wagon",
    mass: 12500,
    load: "Load: LoadAccepted=coal MaxLoad=26 OverLoadFactor=0.1 LoadSpeed=2 UnLoadSpeed=1\n",
    height: "2.85",
    drag: "0.6",
    gravity: "1.2",
};

const COVERED: Wagon = Wagon {
    what: "TWK-1: an invented covered freight wagon",
    mass: 13500,
    load: "Load: LoadAccepted=crates,parcels MaxLoad=24 OverLoadFactor=0.1 LoadSpeed=0.5 UnLoadSpeed=0.5\n",
    height: "3.85",
    drag: "0.5",
    gravity: "1.35",
};

fn wagon_fiz(w: &Wagon) -> String {
    format!(
        "// {}. Written by content-generator.\n\
         Param. Category=train M={} Mred=700 Vmax=100 PWR=0\n\
         {}\
         Dimensions: L={} H={} W=2.90 Cx={} CoGH={} Floor=1.24\n\
         Wheels: D=0.920 Tw=1.435 AIM=240 Axle=1'1 BearingType=Roll Ad=0 Bd={} Rmin=75\n\
         Brake: BrakeValve=ESt3 Size=12 NBpA=4 MBF=52 MaxBP=3.8 TareMaxBP=1.9 BCN=1 BCR=0.15 BCD=0.10 BCM=9.4 BCS=1.4 BSA=0.4 \
         BRE=0.85 BM=P10-Bg Vv=0.06 HiPP=5.0 LoPP=3.4\n\
         BuffCoupl. CType=Screw kB=6000 DmaxB=0.105 FmaxB=590 kC=4200 DmaxC=0.10 FmaxC=850 beta=0.5 AllowedFlag=35\n\
         Cntrl. BrakeSystem=Pneumatic BDelay1=24 BDelay2=7 BDelay3=50 BDelay4=22 BrakeDelays=GP LocalBrake=ManualBrake \
         ManualBrake=Yes MaxBPMass=36000\n",
        w.what,
        w.mass,
        w.load,
        num(2.0 * wagons::HALF, 2),
        w.height,
        w.drag,
        w.gravity,
        num(wagons::BASE, 2),
    )
}

fn wagon_mmd(name: &str, loads: &str) -> String {
    let half = wagons::BASE * 0.5;
    format!(
        "// {name}, written by content-generator.\n\
         models: {name}.t3d\n\
         \x20 animations: 2 0 0 4 0 0 0 0 0 0 -1\n\
         {loads}\
         \x20 animwheelprefix: wheel\n\
         endmodels\n\
         // the sounds have names, but no files yet\n\
         sounds:\n{}\
         \x20 brake: testowo/hamulec 100 1 0\n\
         \x20 unbrake: testowo/luzowanie 60\n\
         \x20 outernoise: testowo/szum_jazdy 1 0 0.5 0.6\n\
         endsounds\n",
        clatter(&[half, -half]),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_resistors_go_down_to_nothing_twice() {
        let text = resistors();
        let rows: Vec<Vec<f64>> = text
            .lines()
            .map(|l| l.split(' ').map(|w| w.parse().unwrap()).collect())
            .collect();
        assert_eq!(rows.len(), SERIES + PARALLEL + 1);
        for (i, r) in rows.iter().enumerate() {
            assert_eq!(r[0], i as f64);
            assert_eq!(r.len(), 5);
            if i > 0 {
                assert_eq!(r[2] * r[3], 4.0, "all motors work at every position");
            }
        }
        for part in [&rows[1..=SERIES], &rows[SERIES + 1..]] {
            assert!(part.windows(2).all(|w| w[1][1] < w[0][1]));
            assert_eq!(part.last().unwrap()[1], 0.0);
        }
    }

    #[test]
    fn the_first_position_does_not_trip_the_relay() {
        let text = resistors();
        let ohms = |row: usize| -> f64 {
            text.lines()
                .nth(row)
                .and_then(|l| l.split(' ').nth(1))
                .and_then(|w| w.parse().ok())
                .unwrap()
        };
        let current = 3300.0 / (ohms(1) + 0.1 + 4.0 * 0.2);
        assert!((200.0..300.0).contains(&current), "{current} A at a stand");
    }

    #[test]
    fn no_line_of_a_table_is_broken() {
        for (name, text) in all() {
            assert!(text.ends_with('\n') && !text.contains('\r'), "{name}");
            assert!(!text.contains("\\"), "{name}");
        }
    }
}
