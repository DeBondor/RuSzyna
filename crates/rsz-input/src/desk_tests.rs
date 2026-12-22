// SPDX-License-Identifier: MPL-2.0
//! Tests of the desk with a port made of memory.

use super::*;
use Command as C;
use Phase::{Press, Release};
use proptest::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Wire {
    from_desk: Vec<u8>,
    to_desk: Vec<Vec<u8>>,
    opened: usize,
    refuses: bool,
    broken: bool,
}

type Shared = Rc<RefCell<Wire>>;

struct FakePorts(Shared);
struct FakePort(Shared);

impl DeskPorts for FakePorts {
    fn open(&mut self, _: &str, _: u32) -> io::Result<Box<dyn DeskPort>> {
        self.0.borrow_mut().opened += 1;
        if self.0.borrow().refuses {
            return Err(io::ErrorKind::NotFound.into());
        }
        Ok(Box::new(FakePort(Rc::clone(&self.0))))
    }
}

impl DeskPort for FakePort {
    fn read(&mut self) -> io::Result<Vec<u8>> {
        if self.0.borrow().broken {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        Ok(std::mem::take(&mut self.0.borrow_mut().from_desk))
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.borrow_mut().to_desk.push(bytes.to_vec());
        Ok(())
    }

    fn is_idle(&self) -> bool {
        true
    }
}

struct Fixture {
    desk: Desk,
    wire: Shared,
    cab: CabState,
    state: DeskState,
}

impl Fixture {
    /// A desk without levers, unless the settings change that.
    fn new(change: impl FnOnce(&mut DeskSettings)) -> Self {
        let mut settings = DeskSettings {
            enabled: true,
            port: "fake".into(),
            master: MasterLever::Off,
            second_controller: false,
            train_brake: None,
            independent_brake: None,
            ..DeskSettings::default()
        };
        change(&mut settings);
        let wire = Shared::default();
        Self {
            desk: Desk::new(settings, Box::new(FakePorts(Rc::clone(&wire)))),
            wire,
            cab: CabState {
                master_positions: 41,
                ..CabState::default()
            },
            state: DeskState::default(),
        }
    }

    fn poll(&mut self, listening: bool) -> (Vec<InputEvent>, Option<DeskNotice>) {
        let mut out = Vec::new();
        let notice = self
            .desk
            .poll(0.1, listening, Some(&self.state), &self.cab, &mut out);
        (out, notice)
    }

    fn send(&mut self, payload: Payload) -> Vec<(Command, Phase, f64)> {
        self.wire.borrow_mut().from_desk.extend(frame(payload));
        let (events, _) = self.poll(true);
        events
            .iter()
            .map(|e| (e.command().unwrap(), e.phase, e.value[0]))
            .collect()
    }
}

fn frame(payload: Payload) -> Vec<u8> {
    [&PREAMBLE[..], &payload[..]].concat()
}

fn payload(bytes: &[(usize, u8)]) -> Payload {
    let mut payload = [0; PAYLOAD];
    for (index, byte) in bytes {
        payload[*index] = *byte;
    }
    payload
}

#[test]
fn switches_act_when_they_change() {
    let mut f = Fixture::new(|s| {
        s.pins = vec![
            (
                0,
                PinBinding::Toggle {
                    on: Some(C::BatteryEnable),
                    off: Some(C::BatteryDisable),
                },
            ),
            (13, PinBinding::Impulse(C::AlerterAcknowledge)),
            (127, PinBinding::Change(C::RadioToggle)),
        ];
    });
    assert_eq!(f.send(payload(&[])), []);
    let on = [
        (C::BatteryEnable, Press, 0.0),
        (C::AlerterAcknowledge, Press, 0.0),
        (C::RadioToggle, Press, 0.0),
    ];
    assert_eq!(f.send(payload(&[(0, 1), (1, 0x20), (15, 0x80)])), on);
    assert_eq!(f.send(payload(&[(0, 1), (1, 0x20), (15, 0x80)])), []);
    let off = [
        (C::BatteryDisable, Press, 0.0),
        (C::AlerterAcknowledge, Release, 0.0),
        (C::RadioToggle, Press, 0.0),
    ];
    assert_eq!(f.send(payload(&[])), off);
}

#[test]
fn levers_are_sent_with_every_frame() {
    let mut f = Fixture::new(|s| {
        s.master = MasterLever::Position;
        s.second_controller = true;
        s.train_brake = Some(Range {
            min: 1000.0,
            max: 3000.0,
        });
        s.independent_brake = Some(DeskSettings::WORD);
        s.dynamic_brake = Some(DeskSettings::BYTE);
        s.radio_channel = true;
        s.radio_volume = true;
    });
    let bytes = [
        (6, 12),
        (7, 0xFF),
        (8, (1500 & 0xFF) as u8),
        (9, (1500 >> 8) as u8),
        (10, 0xFF),
        (11, 0xFF),
        (12, 0xF7),
        (13, 51),
    ];
    let expected = [
        (C::MasterControllerSet, Press, 12.0),
        (C::SecondControllerSet, Press, -1.0),
        (C::TrainBrakeSet, Press, 0.25),
        (C::IndependentBrakeSet, Press, 1.0),
        (C::RadioChannelSet, Press, 7.0),
        (C::RadioVolumeSet, Press, 1.0),
        (C::DynamicBrakeControllerSet, Press, 0.2),
    ];
    assert_eq!(f.send(payload(&bytes)), expected);
    assert_eq!(f.send(payload(&bytes)), expected);
}

#[test]
fn the_master_lever_can_give_percent() {
    let mut f = Fixture::new(|s| s.master = MasterLever::Percent);
    assert_eq!(
        f.send(payload(&[(6, 50)])),
        [(C::MasterControllerSet, Press, 21.0)]
    );
    assert_eq!(f.desk.power(), Some(0.5));
    // up to 1 % is the number of the position, as in the C++
    assert_eq!(f.send(payload(&[(6, 1)])), [(C::MasterControllerSet, Press, 1.0)]);
    assert_eq!(f.send(payload(&[])), [(C::MasterControllerSet, Press, 0.0)]);
}

#[test]
fn one_frame_goes_out_for_each_that_comes_in() {
    let mut f = Fixture::new(|_| {});
    f.poll(true);
    f.poll(true);
    assert_eq!(f.wire.borrow().to_desk.len(), 1);
    f.send(payload(&[]));
    f.poll(true);
    assert_eq!(f.wire.borrow().to_desk.len(), 2);
    let wire = Rc::clone(&f.wire);
    drop(f);
    let last = wire.borrow().to_desk.last().cloned().unwrap();
    assert_eq!(last[..5], [0xEF, 0xEF, 0xEF, 0xEF, 0]);
    assert_eq!((last.len(), last.iter().skip(4).max()), (52, Some(&0)));
}

#[test]
fn a_desk_not_listened_to_catches_up() {
    let mut f = Fixture::new(|s| s.pins = vec![(3, PinBinding::Impulse(C::HornLowActivate))]);
    f.wire.borrow_mut().from_desk = frame(payload(&[(0, 8)]));
    assert_eq!(f.poll(false).0, []);
    assert_eq!(f.send(payload(&[(0, 8)])), [(C::HornLowActivate, Press, 0.0)]);
    let mut out = Vec::new();
    f.desk.let_go(&mut out);
    assert_eq!(out, [InputEvent::new(C::HornLowActivate, Release)]);
    assert_eq!(f.send(payload(&[])), []);
}

#[test]
fn connecting_is_tried_again_in_silence() {
    let mut f = Fixture::new(|_| {});
    f.wire.borrow_mut().refuses = true;
    assert!(matches!(f.poll(true).1, Some(DeskNotice::Failed { .. })));
    for _ in 0..25 {
        assert_eq!(f.poll(true).1, None);
    }
    assert_eq!(f.wire.borrow().opened, 3);
    f.wire.borrow_mut().refuses = false;
    f.wire.borrow_mut().from_desk = frame(payload(&[]));
    let notices: Vec<_> = (0..12).filter_map(|_| f.poll(true).1).collect();
    assert_eq!(notices, [DeskNotice::Connected { port: "fake".into() }]);
    assert!(f.desk.is_connected());
    f.wire.borrow_mut().broken = true;
    assert!(matches!(f.poll(true).1, Some(DeskNotice::Failed { .. })));
    assert!(!f.desk.is_connected());
}

#[test]
fn the_state_fills_the_frame() {
    let state = DeskState {
        velocity: 100.9,
        reservoir_pressure: 8.0,
        pipe_pressure: 5.0,
        brake_pressure: 200.0,
        pantograph_pressure: -1.0,
        hv_voltage: 3000.0,
        hv_current: [100.0, 0.0, 20_000.0],
        lv_voltage: 75.0,
        distance: 12.5,
        cab: 2,
        radio_channel: 7,
        time: DeskTime {
            year: 2024,
            month: 3,
            day: 2,
            hour: 1,
            minute: 5,
            second: 59,
            millisecond: 999,
        },
        lamps: Lamps {
            epbrake_enabled: true,
            direction_backward: true,
            battery: true,
            shp: true,
            line_breaker: true,
            alerter_sound: true,
            ..Lamps::default()
        },
        ..DeskState::default()
    };
    let frame = output_frame(&state, true, &DeskSettings::default());
    let word = |at: usize| u16::from_le_bytes([frame[at + 4], frame[at + 5]]);
    assert_eq!(frame[..4], PREAMBLE);
    assert_eq!(word(0), 100);
    assert_eq!(frame[6..11], [0x41, 0x40, 0x80, 0x20, 0x84]);
    // 20 MPa is beyond the scale of 10
    assert_eq!([word(7), word(9), word(11)], [65535, 3276, 5242]);
    assert_eq!([word(13), word(15), word(17), word(19)], [1966, 655, 0, 65535]);
    assert_eq!([word(21), word(23), word(25)], [2023 * 12 + 2, 1440 + 65, 59_999]);
    assert_eq!([word(27), word(29)], [(125_000 & 0xFFFF) as u16, 1]);
    assert_eq!((word(31), frame[4 + 33], word(34)), (32767, 7, 0));
    let paused = DeskState {
        paused: true,
        ..state
    };
    assert_eq!(
        output_frame(&paused, true, &DeskSettings::default())[4..6],
        [0, 0]
    );
}

#[test]
fn the_lamp_of_the_cab_stays_in_the_engine_room() {
    let mut f = Fixture::new(|_| {});
    let mut lamps = Vec::new();
    for cab in [1, 2, 0, 1] {
        f.state.cab = cab;
        f.send(payload(&[]));
        lamps.push(f.wire.borrow().to_desk.last().unwrap()[10]);
    }
    assert_eq!(lamps, [0, 4, 4, 0]);
}

#[test]
fn a_frame_after_garbage_is_left_out() {
    let mut receiver = Receiver {
        in_sync: true,
        ..Receiver::default()
    };
    let frames: Vec<_> = (0..4).map(|n| payload(&[(6, n)])).collect();
    let mut bytes = frame(frames[0]);
    bytes.extend([1, 2, 0xEF]);
    bytes.extend(frame(frames[1])[1..].iter());
    bytes.extend(frame(frames[2]));
    bytes.extend(&frame(frames[3])[..19]);
    assert_eq!(receiver.receive(&bytes), [frames[0], frames[2]]);
    assert_eq!(receiver.receive(&[0]), [frames[3]]);
}

proptest! {
    #[test]
    fn any_bytes_are_taken(chunks in proptest::collection::vec(proptest::collection::vec(prop_oneof![Just(0xEFu8), any::<u8>()], 0..60), 0..10)) {
        let mut receiver = Receiver::default();
        for chunk in &chunks {
            receiver.receive(chunk);
            prop_assert!(receiver.buffer.len() < 20);
        }
    }

    #[test]
    fn frames_arrive_however_they_are_cut(cut in 1usize..30, count in 1usize..8) {
        let bytes: Vec<u8> = (0..count).flat_map(|n| frame(payload(&[(3, n as u8)]))).collect();
        let mut receiver = Receiver { in_sync: true, ..Receiver::default() };
        let got: usize = bytes.chunks(cut).map(|chunk| receiver.receive(chunk).len()).sum();
        prop_assert_eq!(got, count);
    }
}
