// SPDX-License-Identifier: MPL-2.0
//! A stand-in for the card: no real one was there to try.

use super::*;
use crate::desk::Lamps;
use std::collections::VecDeque;

/// A card which answers as the protocol says.
#[derive(Default)]
struct Stand {
    sent: Vec<CardPacket>,
    answers: VecDeque<CardPacket>,
    analog: [u16; 7],
    is_deaf: bool,
}

impl CardPort for Stand {
    fn write(&mut self, packet: &CardPacket) -> io::Result<()> {
        self.sent.push(*packet);
        if !self.is_deaf {
            let mut answer = [0; 65];
            answer[1] = 0xAA;
            answer[2] = packet[2];
            answer[7] = packet[7];
            if packet[2] == READ_ANALOG {
                for (at, value) in self.analog.iter().enumerate() {
                    let [high, low] = value.to_be_bytes();
                    (answer[21 - 2 * at], answer[22 - 2 * at]) = (high, low);
                }
            }
            if packet[2] == READ_PINS {
                answer[3..7].copy_from_slice(&0x8000_0001_u32.to_le_bytes());
            }
            self.answers.push_back(answer);
        }
        Ok(())
    }

    fn read(&mut self) -> io::Result<Option<CardPacket>> {
        Ok(self.answers.pop_front())
    }
}

fn state() -> DeskState {
    DeskState {
        velocity: 50.0,
        pipe_pressure: 5.0,
        hv_current: [100.0, 200.0, 300.0],
        lamps: Lamps {
            shp: true,
            alerter_sound: true,
            ..Lamps::default()
        },
        ..DeskState::default()
    }
}

fn settings() -> CardSettings {
    CardSettings {
        enabled: true,
        ends: [10.0, 10.0, 10.0, 5000.0, 400.0, 400.0, 200.0],
        ..CardSettings::default()
    }
}

#[test]
fn every_packet_has_its_number_and_its_sum() {
    let (mut card, mut port) = (Card::default(), Stand::default());
    let output = CardOutput::of(&state(), &settings());
    for _ in 0..12 {
        card.update(&mut port, &output).unwrap();
    }
    for (number, packet) in port.sent.iter().enumerate() {
        assert_eq!((packet[0], packet[1], packet[6]), (0, 0xBB, 0));
        assert_eq!(usize::from(packet[7]), number + 1);
        let sum = packet[..8].iter().fold(0_u8, |sum, byte| sum.wrapping_add(*byte));
        assert_eq!(packet[8], sum);
    }
}

#[test]
fn lamps_go_out_when_they_change() {
    let (mut card, mut port) = (Card::default(), Stand::default());
    let mut now = state();
    card.update(&mut port, &CardOutput::of(&now, &settings()))
        .unwrap();
    let pins = |port: &Stand| -> Vec<(u8, u8)> {
        let sent = port.sent.iter().filter(|packet| packet[2] == SET_PIN);
        sent.map(|packet| (packet[3] + 1, packet[4])).collect()
    };
    // all of them at first
    let first = pins(&port);
    assert_eq!(first.len(), LAMP_PINS.len());
    let lit: Vec<u8> = first
        .iter()
        .filter(|(_, lit)| *lit == 1)
        .map(|(pin, _)| *pin)
        .collect();
    assert_eq!(lit, [23, 16]);
    port.sent.clear();
    now.lamps.line_breaker = true;
    now.lamps.shp = false;
    card.update(&mut port, &CardOutput::of(&now, &settings()))
        .unwrap();
    assert_eq!(pins(&port), [(23, 0), (25, 1)]);
}

#[test]
fn a_multiple_unit_shows_its_converter_the_other_way() {
    let mut now = state();
    now.converter_off = true;
    assert_eq!(lamp_bits(&now) & 1 << 7, 0);
    now.is_multiple_unit = true;
    assert_eq!(lamp_bits(&now) & 1 << 7, 1 << 7);
}

#[test]
fn needles_go_by_their_ends() {
    let output = CardOutput::of(&state(), &settings());
    // the pipe at half, the second ammeter before the first one, the speed at a quarter
    assert_eq!(output.outputs, [0, 2048, 0, 0, 2048, 1024, 1024]);
    let (mut card, mut port) = (Card::default(), Stand::default());
    card.update(&mut port, &output).unwrap();
    let pulses = port.sent.last().unwrap();
    assert_eq!((pulses[2], pulses[3], pulses[9]), (SET_PULSES, 1, 0x3F));
    assert_eq!(pulses[14..18], 2048_u32.to_le_bytes());
    assert_eq!(pulses[34..38], 4096_u32.to_le_bytes());
    for _ in 0..5 {
        card.update(&mut port, &output).unwrap();
    }
    let speed = port.sent.iter().find(|packet| packet[2] == SET_ANALOG).unwrap();
    assert_eq!(speed[3..6], [42, 64, 0]);
    // beyond the end it stays there, and in a pause the speed is 0
    let mut fast = state();
    fast.velocity = 900.0;
    assert_eq!(CardOutput::of(&fast, &settings()).outputs[6], 4095);
    fast.paused = true;
    assert_eq!(CardOutput::of(&fast, &settings()).outputs[6], 0);
}

#[test]
fn outputs_can_be_swapped() {
    let settings = CardSettings {
        outputs: [1, 0, 2, 3, 4, 5, 6],
        ends: [10.0; 7],
        ..CardSettings::default()
    };
    assert_eq!(CardOutput::of(&state(), &settings).outputs[..2], [2048, 0]);
}

#[test]
fn levers_are_read_and_calibrated() {
    let (mut card, mut port) = (Card::default(), Stand::default());
    port.analog = [4095, 2048, 1024, 0, 0, 0, 1];
    assert_eq!(card.measured(), None);
    for _ in 0..6 {
        card.update(&mut port, &CardOutput::default()).unwrap();
    }
    let measured = card.measured().unwrap();
    assert_eq!((measured[0], measured[6]), (1.0, 1.0 / 4095.0));
    assert_eq!(card.pins(), 0x8000_0001);

    let mut settings = CardSettings::default();
    assert_eq!(settings.lever(0, 0.5), None, "it isn't there");
    settings.levers[0] = [-2.0, 8.0, 0.0, 0.0, 0.0, 0.0];
    settings.levers[1] = [0.0, 10.0, 0.0, 0.0, 0.0, 0.0];
    settings.levers[2] = [0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    for lever in 0..3 {
        assert_eq!(settings.lever(lever, 0.25), Some(0.25));
    }
    settings.levers[2] = [0.0, 0.0001, 1.0, 0.0, 0.0, 0.0];
    assert!((settings.lever(2, 0.5).unwrap() - 0.250_05).abs() < 1e-9);
    assert_eq!(settings.lever(2, f64::NAN), None);
}

#[test]
fn a_card_which_says_nothing_is_lost() {
    let (mut card, mut port) = (Card::default(), Stand::default());
    port.is_deaf = true;
    let tries = (0..100).take_while(|_| card.update(&mut port, &CardOutput::default()).is_ok());
    assert_eq!(tries.count(), 11);
}
