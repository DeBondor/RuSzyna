// SPDX-License-Identifier: MPL-2.0
//! A cab in the middle of a journey: values a script may meet on any day.

use rsz_protection::ScreenValue;
use rsz_pyhost::Values;
use rsz_pyhost::state::*;
use rsz_scenery::timetable::{Clock, StationName, Stop, Timetable, station_ascii};

fn station(name: &str) -> StationName {
    StationName {
        ascii: station_ascii(name),
        written: name.to_owned(),
    }
}

pub fn journey() -> Journey {
    let stops = [
        "Zaleszany",
        "Wólka",
        "Łęg",
        "Nowa Wieś",
        "Dęby",
        "Stara Huta",
        "Brzegi",
        "Olszyny",
    ];
    let stop = |(index, name): (usize, &&str)| Stop {
        station: station(name),
        km: 12.5 + 7.3 * index as f32,
        speed: Some(120.0),
        arrival: (index > 0).then_some(Clock {
            hour: 12,
            minute: 5.0 * index as f32,
        }),
        departure: Some(Clock {
            hour: 12,
            minute: 5.0 * index as f32 + 1.0,
        }),
        ride: 4.0,
        tracks: 2,
        ware: if index % 2 == 1 { "po" } else { "R3" }.to_owned(),
        ..Stop::default()
    };
    Journey {
        timetable: Timetable {
            train: "4321".to_owned(),
            category: "Os".to_owned(),
            label: "Jaskier".to_owned(),
            from: station(stops[0]),
            to: station(stops[stops.len() - 1]),
            brake_percent: 75.0,
            engine: "EN57".to_owned(),
            load: 180.0,
            stops: stops.iter().enumerate().map(stop).collect(),
            ..Timetable::default()
        },
        stop: 3,
        first_shown: 1,
    }
}

/// The vehicles coupled. Many screens are written for one kind of train and fail in every other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Train {
    /// Two units of two, one of the two with motors.
    Pairs,
    /// Two units of three, motors in the middle, as an EN57.
    Threes,
    /// Two units of four with motors everywhere.
    AllMotors,
}

impl Train {
    fn shape(self) -> (usize, usize) {
        match self {
            Self::Pairs => (4, 2),
            Self::Threes => (6, 3),
            Self::AllMotors => (8, 4),
        }
    }
}

fn car(train: Train, index: usize) -> Car {
    let (_, unit) = train.shape();
    let place = index % unit;
    let has_motors = match train {
        Train::Pairs => place == 0,
        Train::Threes => place == 1,
        Train::AllMotors => true,
    };
    Car {
        // some screens read the number from this place of the name
        name: format!("31we-00{}{}", index / unit + 1, ["a", "b", "c", "d"][place]),
        type_name: format!("4e{}", ["a", "b", "c", "d"][place]),
        is_joined_to_next: place + 1 < unit,
        brake_cylinder: 1.2,
        brake_pipe: 4.9,
        main_pipe: 7.8,
        control_reservoir: 5.0,
        auxiliary_reservoir: 4.9,
        mass: 45.0,
        doors: [index == 1, false],
        steps: [index == 1, false],
        door_count: 2,
        pantographs: has_motors.then_some([true, false]),
        compressor: Compressor {
            is_allowed: true,
            is_running: has_motors,
        },
        has_compressor: has_motors,
        drive: if has_motors {
            Drive {
                line_breaker: true,
                battery_voltage: 110.0,
                battery: true,
                converter: true,
                heating: true,
                current: 240.0,
                voltage: 3300.0,
                ..Drive::default()
            }
        } else {
            Drive::default()
        },
        induction: has_motors.then(|| InductionState {
            force: 62.0,
            full_force: 150.0,
            field_current: 90.0,
            motor_voltage: 1400.0,
            inverters: vec![
                Inverter {
                    is_active: true,
                    has_failed: false,
                    is_allowed: true
                };
                4
            ],
        }),
        diesel: (index == 0).then_some(DieselState {
            engine_revolutions: 1200.0,
            axle_revolutions: 6.0,
            wanted_fill: 0.6,
            fill: 0.55,
            wanted_clutch: 1.0,
            clutch: 1.0,
            water_temperature: 78.0,
            oil_pressure: 4.0,
            engine_temperature: 81.0,
            retarder_fill: 0.0,
        }),
        ..Car::default()
    }
}

/// The values so many seconds after the first picture. The driver begins with the battery off, as some scripts expect.
pub fn values(train: Train, seconds: u32) -> Values {
    let is_on = seconds > 0;
    let speed = 70.0 + f64::from(seconds % 40);
    let mut universal = [false; UNIVERSAL_BUTTONS];
    universal[1] = true;
    let state = CabState {
        name: "31we-001a".to_owned(),
        cab: 1,
        active_cab: 1,
        is_master: true,
        power: Power {
            has_24v: is_on,
            has_110v: is_on,
            line_breaker: LineBreaker {
                is_closed: is_on,
                is_initialised: true,
                time_left: 0.0,
                time: 3.0,
            },
            high_voltage: 3310.0,
            compressor: true,
            pantograph_pressure: 5.1,
            traction_voltage: 3310.0,
            motor_voltage: 1500.0,
            motor_current: 220.0,
            ep_fuse: true,
            energy_drawn: 812.5,
            energy_returned: 41.0,
            ..Power::default()
        },
        controllers: Controllers {
            direction: 1,
            main: 4,
            main_positions: 8,
            main_actual: 4,
            train_brake: 0.0,
            new_speed: 80.0,
            demand: 0.4,
            full_force: 300.0,
            ..Controllers::default()
        },
        speed_control: SpeedControl {
            speed: 80.0,
            power: 0.8,
            is_active: true,
            is_standby: false,
        },
        brakes: Brakes {
            delay: 4,
            mode: 2,
            ..Brakes::default()
        },
        devices: Devices {
            lights: [21, 32],
            train_lights: [21, 32],
            compartment_lights: true,
            distance_counter: 120.0 + f64::from(seconds) * 20.0,
            instrument_light: true,
            universal,
            radio: true,
            radio_fuse: true,
            radio_channel: 3,
            radio_volume: 0.7,
            door_permits: [true, false],
            ..Devices::default()
        },
        motion: Motion {
            speed,
            traction_force: 124_000.0,
            distance: 18.2 + f64::from(seconds) * 0.02,
            odometer: 123_456.7,
            ..Motion::default()
        },
        genset: Genset {
            is_fitted: true,
            is_running: true,
            revolutions: 1400.0,
            voltage: 1500.0,
            power: 600.0,
            fuel: 700.0,
            fuel_capacity: 1200.0,
            ..Genset::default()
        },
        supply: Supply {
            current_limit: 600.0,
            nominal_voltage: 3000.0,
        },
        cars: (0..train.shape().0).map(|index| car(train, index)).collect(),
        driver: Driver {
            wanted_speed: 90.0,
            road_speed: 120.0,
            last_limit: 100.0,
            last_signal: 100.0,
            next_signal: 40.0,
            next_speed: 40.0,
            distance: 950.0,
            is_at_stop: false,
            train_length: 88.0,
        },
        journey: journey(),
        world: World {
            scenery: "test.scn".to_owned(),
            hour: 12,
            minute: (17 + (30 + seconds) / 60) as u8 % 60,
            second: ((30 + seconds) % 60) as u8,
            air_temperature: 14.0,
            luminance: 0.8,
            overcast: 0.4,
        },
        etcs: vec![("etcs", ScreenValue::Flag(false))],
    };
    state.values()
}
