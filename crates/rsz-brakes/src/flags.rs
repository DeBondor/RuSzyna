// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.h, physics/vehicletypes.h
//! The sets of bits of the brakes. The values are those of the C++, which definitions and commands use as numbers.

flags! {
    /// The delay settings of a distributor: the one it is set to, or the ones it can be set to.
    BrakeDelays(u8) {
        /// Goods, slow.
        G = 1;
        /// Passenger, fast.
        P = 2;
        /// Rapid, with a higher force.
        R = 4;
        /// The magnetic rail brake.
        M = 8;
    }
}

impl BrakeDelays {
    /// The settings `BrakeDelays=` of a .fiz makes available; none for a word the original doesn't know.
    pub fn available_from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "GPR" => Self::G | Self::P | Self::R,
            "PR" => Self::P | Self::R,
            "GP" => Self::G | Self::P,
            "R" => Self::R,
            "P" => Self::P,
            "G" => Self::G,
            "GPR+Mg" => Self::G | Self::P | Self::R | Self::M,
            "PR+Mg" => Self::P | Self::R | Self::M,
            _ => return None,
        })
    }

    /// The setting `BrakeDelays=` of a .fiz starts the vehicle with: the only one it has, or none yet.
    pub fn initial_from_fiz(name: &str) -> Self {
        match name {
            "R" => Self::R,
            "P" => Self::P,
            "G" => Self::G,
            _ => Self::NONE,
        }
    }
}

flags! {
    /// What a distributor is doing. No bit set (`b_off`) is released.
    BrakeStatus(u8) {
        /// Holding: the cylinders keep their pressure.
        HOLD = 1;
        /// Applying: the cylinders are filled.
        APPLY = 2;
        /// The auxiliary reservoir is refilled.
        REFILL = 4;
        /// The releaser is pulled.
        RELEASER = 8;
        /// The electropneumatic brake works.
        EP = 16;
        /// The anti-slip protection stops the filling.
        ANTI_SLIP_HOLD = 32;
        /// The anti-slip protection releases the brake.
        ANTI_SLIP_RELEASE = 64;
        /// The brake is cut out.
        CUT_OUT = 128;
    }
}

flags! {
    /// What of a distributor is broken. The original defines these and acts on none.
    DistributorDamage(u8) {
        /// Filling.
        FILLING = 1;
        /// Releasing.
        RELEASING = 2;
        /// The auxiliary reservoir leaks.
        AUXILIARY_LEAK = 4;
        /// The chamber of the valve leaks.
        CHAMBER_LEAK = 8;
        /// The cylinders leak.
        CYLINDER_LEAK = 16;
        /// The control reservoir leaks.
        CONTROL_LEAK = 32;
        /// Always at the low step.
        STUCK_LOW = 64;
        /// Always at the high step.
        STUCK_HIGH = 128;
    }
}

flags! {
    /// What of a distributor has just been heard, kept until it is asked for.
    DistributorSounds(u8) {
        /// The accelerator.
        ACCELERATOR = 1;
        /// The relay of the load or of the rapid brake.
        RELAY = 2;
        /// The cylinders filling.
        CYLINDER_FILLING = 4;
        /// The cylinders emptying.
        CYLINDER_EMPTYING = 8;
        /// The releaser.
        RELEASER = 16;
        /// The electropneumatic valves.
        EP_VALVES = 32;
    }
}

flags! {
    /// What the universal brake buttons of the desk, pressed now, ask for.
    UniversalButtons(u32) {
        /// The releaser of the distributor.
        RELEASE = 0x01;
        /// The unlocking of the brake pipe or the bridging of the emergency brake; the vehicle acts on it.
        UNLOCK_PIPE = 0x02;
        /// The high pressure impulse of the driver's valve.
        HIGH_PRESSURE = 0x04;
        /// The controlled overcharge (assimilation) of the driver's valve.
        OVERLOAD = 0x08;
        /// The light braking against slipping, of the distributor.
        ANTI_SLIP_BRAKE = 0x10;
        /// The driver's limit of the electrodynamic brake, switched over by each press; the vehicle acts on it.
        DYNAMIC_BRAKE_LIMIT = 0x40;
    }
}

flags! {
    /// The operating modes of the train brake: the one it is set to, or the ones it can be set to. The original also
    /// compares them as numbers (`operatingMode < bom_EP`), for which there is `bits()`.
    OperatingModes(u8) {
        /// PS: the driver's valve is cut out.
        PS = 1;
        /// PN: pneumatic only.
        PN = 2;
        /// EP: electropneumatic.
        EP = 4;
        /// MED: electropneumatic blended with electrodynamic.
        MED = 8;
    }
}

impl OperatingModes {
    /// The modes `BrakeOpModes=` of a .fiz makes available; none for a word the original doesn't know.
    pub fn available_from_fiz(name: &str) -> Option<Self> {
        Some(match name {
            "PN" => Self::PS | Self::PN,
            "PNEP" => Self::PS | Self::PN | Self::EP,
            "PNEPMED" => Self::PS | Self::PN | Self::EP | Self::MED,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bits_are_the_numbers_of_the_original() {
        assert_eq!(
            (BrakeDelays::G | BrakeDelays::P | BrakeDelays::R | BrakeDelays::M).bits(),
            15
        );
        assert_eq!(BrakeStatus::CUT_OUT.bits(), 128);
        assert_eq!(BrakeStatus::ANTI_SLIP_RELEASE.bits(), 64);
        assert_eq!(
            BrakeDelays::from_bits(7),
            Some(BrakeDelays::G | BrakeDelays::P | BrakeDelays::R)
        );
        assert_eq!(BrakeDelays::from_bits(16), None);
    }

    #[test]
    fn setting_and_clearing() {
        let mut status = BrakeStatus::HOLD | BrakeStatus::APPLY;
        assert!(
            status.contains(BrakeStatus::APPLY) && !status.contains(BrakeStatus::APPLY | BrakeStatus::EP)
        );
        assert!(status.intersects(BrakeStatus::APPLY | BrakeStatus::EP));
        status.remove(BrakeStatus::APPLY);
        assert_eq!(status, BrakeStatus::HOLD);
        status.set(BrakeStatus::RELEASER, true);
        status.set(BrakeStatus::HOLD, false);
        assert_eq!(
            status & (BrakeStatus::RELEASER | BrakeStatus::HOLD),
            BrakeStatus::RELEASER
        );
        assert!(!status.is_empty() && BrakeStatus::NONE.is_empty());
    }

    #[test]
    fn words_of_the_definitions() {
        assert_eq!(
            BrakeDelays::available_from_fiz("PR+Mg").map(BrakeDelays::bits),
            Some(14)
        );
        assert_eq!(BrakeDelays::available_from_fiz("gp"), None);
        assert_eq!(BrakeDelays::initial_from_fiz("GP"), BrakeDelays::NONE);
        assert_eq!(BrakeDelays::initial_from_fiz("G"), BrakeDelays::G);
        assert_eq!(
            OperatingModes::available_from_fiz("PNEP").map(OperatingModes::bits),
            Some(7)
        );
    }
}
