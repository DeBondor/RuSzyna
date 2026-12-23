// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/physicslog.cpp, utilities/physicslog.cpp
//! The logs of the drivers, `<vehicle>.dat`: a line of numbers every 0.05 s, from which today's tools draw the tape of a speed
//! recorder, and by which test runs are judged.

use std::collections::HashMap;
use std::fmt::Write;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::blackbox::{BackgroundFile, State};

/// Seconds between the lines.
pub const TAPE_INTERVAL: f64 = 0.05;
/// How many files are written at once.
const MOST_TAPES: usize = 256;
/// So much is collected before it goes to the file.
const PART: usize = 16 * 1024;

/// The first line. Readers go by the places of the columns, so a new one goes to the end. The units in it are wrong, as they
/// have always been: see [`TapeRow`] for the right ones.
pub const HEADER: &str = "Time[s] Velocity[m/s] Acceleration[m/ss] Coupler.Dist[m] Coupler.Force[N] TractionForce[kN] \
FrictionForce[kN] BrakeForce[kN] BrakePress[MPa] PipePress[MPa] MotorCurrent[A] MCP SCP BCP LBP Direction Command CVal1 CVal2 \
Security Wheelslip EngineTemp[Deg] OilTemp[Deg] WaterTemp[Deg] WaterAuxTemp[Deg] VehicleVelocity[km/h]";

/// A line of the log.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TapeRow {
    /// Seconds since the driver began.
    pub time: f64,
    /// The speed of the wheels \[km/h\], without a sign: 0 while they are locked in a skid.
    pub wheel_speed_kmh: f64,
    /// The acceleration \[m/s2\].
    pub acceleration: f64,
    /// The gap at the rear coupler \[m\].
    pub coupler_distance: f64,
    /// The force in it \[N\].
    pub coupler_force: f64,
    /// The traction \[N\].
    pub traction_force: f64,
    /// The resistance \[N\].
    pub friction_force: f64,
    /// The force of the brakes \[N\].
    pub brake_force: f64,
    /// The pressure in the brake cylinder \[bar\].
    pub brake_cylinder: f64,
    /// The pressure in the brake pipe \[bar\].
    pub brake_pipe: f64,
    /// The current of the motors \[A\].
    pub motor_current: f64,
    /// The position of the master controller.
    pub main_controller: i32,
    /// The position of the secondary controller.
    pub secondary_controller: i32,
    /// The position of the driver's brake valve.
    pub train_brake: f64,
    /// The local brake, 0 to 1.
    pub local_brake: f64,
    /// The direction: -1, 0 or 1.
    pub direction: i32,
    /// The command the vehicle got, empty for none.
    pub command: String,
    /// Its two values.
    pub command_values: [f64; 2],
    /// The lamp of the train protection blinks.
    pub security: bool,
    /// The wheels slip.
    pub wheel_slip: bool,
    /// The diesel engine \[deg C\].
    pub engine_temperature: f64,
    /// Its oil.
    pub oil_temperature: f64,
    /// Its water.
    pub water_temperature: f64,
    /// The water of the second circuit.
    pub second_water_temperature: f64,
    /// The speed of the vehicle \[km/h\], with its sign. Logs of old versions haven't got it.
    pub vehicle_speed_kmh: Option<f64>,
}

impl TapeRow {
    /// The line, without its end.
    pub fn line(&self) -> String {
        let mut line = String::with_capacity(320);
        // writing into a text can't fail
        let mut put = |text: std::fmt::Arguments<'_>| _ = line.write_fmt(text);
        for value in [
            self.time,
            self.wheel_speed_kmh.abs(),
            self.acceleration,
            self.coupler_distance,
            self.coupler_force,
            self.traction_force,
            self.friction_force,
            self.brake_force,
            self.brake_cylinder,
            self.brake_pipe,
            self.motor_current,
        ] {
            put(format_args!("{value:.4} "));
        }
        put(format_args!(
            "{} {} ",
            self.main_controller, self.secondary_controller
        ));
        put(format_args!(
            "{:.4} {:.4} {} ",
            self.train_brake, self.local_brake, self.direction
        ));
        let command: String = self.command.split_whitespace().collect::<Vec<_>>().join("_");
        put(format_args!(
            "{} ",
            if command.is_empty() { "none" } else { &command }
        ));
        let [first, second] = self.command_values;
        put(format_args!(
            "{first:.4} {second:.4} {} {}",
            u8::from(self.security),
            u8::from(self.wheel_slip)
        ));
        for value in [
            self.engine_temperature,
            self.oil_temperature,
            self.water_temperature,
            self.second_water_temperature,
        ] {
            put(format_args!(" {value:.4}"));
        }
        if let Some(speed) = self.vehicle_speed_kmh {
            put(format_args!(" {speed:.4}"));
        }
        line
    }

    /// Reads a line. `None` for one which is cut short: it is still being written, or it is the header.
    pub fn parse(line: &str) -> Option<Self> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |column: usize| words.get(column).and_then(|word| word.parse::<f64>().ok());
        // the columns up to the brake cylinder were always there, what isn't there of the others is nothing
        let needed = |column: usize| number(column).filter(|value| value.is_finite());
        let other = |column: usize| number(column).unwrap_or(0.0);
        Some(Self {
            time: needed(0)?,
            wheel_speed_kmh: needed(1)?,
            acceleration: needed(2)?,
            coupler_distance: needed(3)?,
            coupler_force: needed(4)?,
            traction_force: needed(5)?,
            friction_force: needed(6)?,
            brake_force: needed(7)?,
            brake_cylinder: needed(8)?,
            brake_pipe: other(9),
            motor_current: other(10),
            main_controller: other(11) as i32,
            secondary_controller: other(12) as i32,
            train_brake: other(13),
            local_brake: other(14),
            direction: other(15) as i32,
            command: words
                .get(16)
                .filter(|word| **word != "none")
                .map(|word| (*word).to_owned())
                .unwrap_or_default(),
            command_values: [other(17), other(18)],
            security: other(19) != 0.0,
            wheel_slip: other(20) != 0.0,
            engine_temperature: other(21),
            oil_temperature: other(22),
            water_temperature: other(23),
            second_water_temperature: other(24),
            vehicle_speed_kmh: needed(25),
        })
    }
}

/// Reads a whole log. Its header and lines which are cut short are passed over.
pub fn parse_tape(text: &str) -> Vec<TapeRow> {
    text.lines().skip(1).filter_map(TapeRow::parse).collect()
}

/// The name of the file of a log. What no file may be called on Windows is replaced, on every system: a vehicle may be named
/// `spawn:1`, or `con`.
pub fn tape_file_name(vehicle: &str) -> String {
    let bad = |letter: char| u32::from(letter) < 0x20 || "<>:\"/\\|?*".contains(letter);
    let name: String = vehicle
        .chars()
        .map(|letter| if bad(letter) { '_' } else { letter })
        .collect();
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ')
        .to_uppercase();
    let numbered = |start: &str| {
        stem.strip_prefix(start)
            .is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']))
    };
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT");
    format!("{}{name}.dat", if device { "_" } else { "" })
}

/// Writes the logs of several drivers in the background. A log of an earlier session with the same name is replaced, as the
/// original does; its folder has to be one of RuSzyna's own.
#[derive(Debug)]
pub struct Tapes {
    folder: PathBuf,
    open: HashMap<String, Option<(BackgroundFile, Vec<u8>)>>,
}

impl Tapes {
    /// The logs go into this folder, which is made if it isn't there.
    pub fn new(folder: &Path) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        Ok(Self {
            folder: folder.to_owned(),
            open: HashMap::new(),
        })
    }

    /// Adds a line, without its end, to the log of a driver, which has the name of the vehicle the driver began in. An error
    /// comes once for each log, when it can't be begun; the lines of such a log are dropped.
    pub fn add(&mut self, vehicle: &str, line: &str) -> io::Result<()> {
        if !self.open.contains_key(vehicle) {
            if self.open.len() >= MOST_TAPES {
                return Ok(());
            }
            let begun = self.begin(vehicle);
            let (tape, result) = match begun {
                Ok(tape) => (Some(tape), Ok(())),
                Err(error) => (None, Err(error)),
            };
            self.open.insert(vehicle.to_owned(), tape);
            result?;
        }
        if let Some(Some((file, bytes))) = self.open.get_mut(vehicle) {
            bytes.extend(line.bytes().filter(|byte| !matches!(byte, b'\r' | b'\n')));
            bytes.extend_from_slice(b"\r\n");
            if bytes.len() >= PART {
                file.hand_over(bytes);
            }
        }
        Ok(())
    }

    fn begin(&self, vehicle: &str) -> io::Result<(BackgroundFile, Vec<u8>)> {
        let path = self.folder.join(tape_file_name(vehicle));
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        Ok((
            BackgroundFile::create(&path)?,
            format!("{HEADER}\r\n").into_bytes(),
        ))
    }

    /// Lets the threads write what has come. Once in a second or two: a crash loses what came since.
    pub fn hand_over(&mut self) {
        for (file, bytes) in self.open.values_mut().flatten() {
            file.hand_over(bytes);
        }
    }

    /// Writes the rest, closes the files and gives those which couldn't be written, with the reason.
    pub fn close(mut self) -> Vec<(String, String)> {
        self.hand_over();
        let closed = self
            .open
            .drain()
            .filter_map(|(vehicle, tape)| match tape?.0.close() {
                State::Failed(reason) => Some((vehicle, reason)),
                State::Writing | State::Closed => None,
            });
        closed.collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a line as the original writes it
    const LINE: &str = "0.0600 12.5000 -0.8271 -0.0000 4.2868 1500.0000 0.0000 79030.2529 1.3396 3.2731 -12.0000 4 1 -2.0000 0.5000 1 \
SetVelocity 40.0000 -1.0000 1 0 50.0000 45.0000 50.0000 40.0000 -12.4000";

    #[test]
    fn a_line_goes_there_and_back() {
        let row = TapeRow::parse(LINE).unwrap();
        assert_eq!(
            (row.main_controller, row.train_brake, row.local_brake),
            (4, -2.0, 0.5)
        );
        assert_eq!(
            (row.command.as_str(), row.command_values, row.security),
            ("SetVelocity", [40.0, -1.0], true)
        );
        assert_eq!(row.vehicle_speed_kmh, Some(-12.4));
        assert_eq!(row.line(), LINE);
        assert_eq!(HEADER.split(' ').count(), LINE.split_whitespace().count());
        assert_eq!(TapeRow::parse(HEADER), None);
        assert_eq!(TapeRow::parse("0.06 1 2 3"), None);
        assert!(TapeRow::default().line().contains(" none "));
    }

    #[test]
    fn names_no_file_may_have() {
        assert_eq!(tape_file_name("spawn:12"), "spawn_12.dat");
        assert_eq!(tape_file_name("con"), "_con.dat");
        assert_eq!(tape_file_name("Lpt3.x"), "_Lpt3.x.dat");
        assert_eq!(tape_file_name("com0"), "com0.dat");
        assert_eq!(tape_file_name("../../a\u{1}"), ".._.._a_.dat");
    }

    #[test]
    fn logs_of_several_drivers() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.dat"), "of yesterday").unwrap();
        let mut tapes = Tapes::new(folder.path()).unwrap();
        for _ in 0..500 {
            tapes.add("a", LINE).unwrap();
            tapes.add("b:1", LINE).unwrap();
        }
        tapes.add("a", "cut\r\nshort").unwrap();
        assert_eq!(tapes.close(), []);
        for name in ["a.dat", "b_1.dat"] {
            let text = std::fs::read_to_string(folder.path().join(name)).unwrap();
            assert!(text.starts_with("Time[s] Velocity[m/s] "));
            assert_eq!(parse_tape(&text).len(), 500);
        }
    }
}
