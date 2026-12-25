// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): Console/PoKeys55.cpp (Connect)
//! A real PoKeys55 card on USB. Written by the protocol of the original; no card was there to try it with.

use crate::pokeys::{CardPacket, CardPort, CardPorts};
use hidapi::{HidApi, HidDevice};
use std::io;

const VENDOR: u16 = 0x1DC3;
const PRODUCT: u16 = 0x1001;
/// The card is a joystick (0) and a keyboard (2) as well; one talks with it by this one.
const TALK: i32 = 1;
/// How long an answer is waited for, in milliseconds.
const WAIT: i32 = 10;

/// The PoKeys55 cards of this computer.
#[derive(Clone, Copy, Debug, Default)]
pub struct UsbCards;

struct UsbCard(HidDevice);

impl CardPorts for UsbCards {
    fn open(&mut self) -> io::Result<Box<dyn CardPort>> {
        let api = HidApi::new().map_err(io::Error::other)?;
        let is_card = |device: &&hidapi::DeviceInfo| {
            (device.vendor_id(), device.product_id(), device.interface_number()) == (VENDOR, PRODUCT, TALK)
        };
        let found = api.device_list().find(is_card);
        let found =
            found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there is no PoKeys55 card"))?;
        let device = found.open_device(&api).map_err(io::Error::other)?;
        Ok(Box::new(UsbCard(device)))
    }
}

impl CardPort for UsbCard {
    fn write(&mut self, packet: &CardPacket) -> io::Result<()> {
        // the number of the report goes with it, and the system takes it off
        match self.0.write(packet) {
            Ok(count) if count >= packet.len() - 1 => Ok(()),
            Ok(_) => Err(io::ErrorKind::WriteZero.into()),
            Err(error) => Err(io::Error::other(error)),
        }
    }

    fn read(&mut self) -> io::Result<Option<CardPacket>> {
        let mut packet = [0; 65];
        // the number of the report isn't given back when it is 0
        let bytes = packet.get_mut(1..).unwrap_or_default();
        let count = self.0.read_timeout(bytes, WAIT).map_err(io::Error::other)?;
        Ok((count == 64).then_some(packet))
    }
}
