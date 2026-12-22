// SPDX-License-Identifier: MPL-2.0
//! The valves the tests go through: every model, with the settings which change how it works.

use super::super::{AnyDistributor, DistributorConfig, DistributorSetup, InitialState, est};
use crate::flags::BrakeDelays;
use crate::friction::FrictionPair;
use crate::kinds::DistributorKind;

/// What a valve of the list is made as.
#[derive(Clone, Copy, Debug)]
pub enum Made {
    /// As the game does.
    Model(DistributorKind),
    /// One the game doesn't make.
    Older(OldKind),
}

/// The valves without a model of a .fiz.
#[derive(Clone, Copy, Debug)]
pub enum OldKind {
    Est,
    Est3,
    Est3Al2,
    Est4R,
}

use Made::{Model, Older};

/// A valve, and what the C++ gave for it.
pub struct Reference {
    pub name: &'static str,
    pub made: Made,
    /// The highest pressure, bar, the radius and the stroke, m, and how many of them.
    pub cylinders: (f64, f64, f64, u32),
    /// The capacity of the auxiliary reservoir, l.
    pub volume: f64,
    pub friction: FrictionPair,
    pub size: i32,
    pub parameters: &'static str,
    /// The tare mass, the loaded mass and the pressure at the first one.
    pub load: (f64, f64, f64),
    /// The ratio, the speed, and the two speeds of the LSt.
    pub rapid: (f64, f64, f64, f64),
    pub anti_slip: f64,
    /// The pipe, its highest and lowest working pressure, the cylinders and the setting.
    pub start: (f64, f64, f64, f64, BrakeDelays),
    /// The step of the courses, s.
    pub dt: f64,
    /// The hashes of the two courses of `reference.rs`.
    pub courses: [u64; 2],
}

impl Reference {
    /// The valve as a vehicle has it at the start.
    pub fn make(&self) -> AnyDistributor {
        let mut valve = self.make_new();
        let (pipe, pipe_high, pipe_low, cylinder, delay) = self.start;
        valve.init(&InitialState {
            pipe,
            pipe_high,
            pipe_low,
            cylinder,
            delay,
        });
        valve.weigh(35.0);
        valve
    }

    /// The valve charged and released, at a delay setting.
    pub fn make_charged(&self, delay: BrakeDelays) -> AnyDistributor {
        let mut valve = self.make_new();
        valve.init(&InitialState {
            pipe: 5.0,
            pipe_high: 5.0,
            pipe_low: 3.5,
            cylinder: 0.0,
            delay,
        });
        // the ESt4R sets itself to R, the EP ones to P
        valve.base_mut().set_delay(delay);
        valve.weigh(80.0);
        valve
    }

    fn make_new(&self) -> AnyDistributor {
        let (max_pressure, cylinder_radius, cylinder_stroke, cylinder_count) = self.cylinders;
        let config = DistributorConfig {
            max_pressure,
            cylinder_radius,
            cylinder_stroke,
            auxiliary_volume: self.volume,
            cylinder_count,
            delays: BrakeDelays::G | BrakeDelays::P | BrakeDelays::R | BrakeDelays::M,
            friction: self.friction,
        };
        let (tare_mass, load_mass, tare_pressure) = self.load;
        let (rapid_ratio, rapid_speed, rapid_on_speed, rapid_off_speed) = self.rapid;
        match self.made {
            Model(kind) => AnyDistributor::new(
                kind,
                &DistributorSetup {
                    config,
                    size: self.size,
                    parameters: self.parameters.to_owned(),
                    tare_mass,
                    load_mass,
                    tare_pressure,
                    anti_slip_pressure: self.anti_slip,
                    rapid_ratio,
                    rapid_speed,
                    rapid_on_speed,
                    rapid_off_speed,
                },
            ),
            Older(kind) => {
                let mut valve = match kind {
                    OldKind::Est => AnyDistributor::from(est::Est::new(&config)),
                    OldKind::Est3 => est::Est3::new(&config).into(),
                    OldKind::Est3Al2 => est::Est3Al2::new(&config).into(),
                    OldKind::Est4R => est::Est4R::new(&config).into(),
                };
                valve.set_load_weighing(tare_mass, load_mass, tare_pressure);
                valve.base_mut().anti_slip_pressure = self.anti_slip;
                valve.base_mut().rapid_speed = rapid_speed;
                valve
            }
        }
    }
}

/// The valve of the list with this name.
pub fn named(name: &str) -> &'static Reference {
    REFERENCES
        .iter()
        .find(|reference| reference.name == name)
        .expect("a valve of the list")
}

pub const REFERENCES: &[Reference] = &[
    Reference {
        name: "West",
        made: Model(DistributorKind::W),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "W",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0x71b8_233b_fb0c_a7de, 0x5495_4536_c93a_7c43],
    },
    Reference {
        name: "West without weighing, braked",
        made: Model(DistributorKind::W),
        cylinders: (4.2, 0.1778, 0.1, 2),
        volume: 57.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "W",
        load: (20.0, 1.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (3.9, 5.0, 3.5, 2.0, BrakeDelays::G),
        dt: 0.02,
        courses: [0xe393_294c_1121_6523, 0xc2dc_2a2e_c2e5_0a54],
    },
    Reference {
        name: "KE, blocks",
        made: Model(DistributorKind::KE),
        cylinders: (3.8, 0.127, 0.04, 12),
        volume: 125.0,
        friction: FrictionPair::P10Bg,
        size: 0,
        parameters: "KE",
        load: (20.0, 60.0, 2.3),
        rapid: (1.4, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0xbcab_93e6_1885_1e06, 0xf6bd_ecbe_0a01_feed],
    },
    Reference {
        name: "KE, discs",
        made: Model(DistributorKind::KE),
        cylinders: (3.8, 0.127, 0.04, 12),
        volume: 125.0,
        friction: FrictionPair::Disc1,
        size: 0,
        parameters: "KE",
        load: (20.0, 60.0, 2.3),
        rapid: (0.7, 55.0, 0.0, 0.0),
        anti_slip: 2.0,
        start: (4.2, 5.0, 3.5, 1.8, BrakeDelays::R),
        dt: 0.01,
        courses: [0x61e5_5b81_2884_6fcb, 0x7e7c_51a2_5d12_c58b],
    },
    Reference {
        name: "KE without a rapid step",
        made: Model(DistributorKind::KE),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::Fr513,
        size: 0,
        parameters: "KE",
        load: (20.0, 1.0, 0.0),
        rapid: (1.0, -1.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.4, 0.0, BrakeDelays::G),
        dt: 0.02,
        courses: [0xbb4d_f691_7ab8_1c2d, 0x9ce8_7345_1d59_103e],
    },
    Reference {
        name: "ESt3, 16 inches",
        made: Model(DistributorKind::ESt3),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bg,
        size: 16,
        parameters: "ESt3",
        load: (20.0, 1.0, 0.0),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0xc698_1d73_cec0_ccfc, 0x76c6_c2f5_c3ef_bd1b],
    },
    Reference {
        name: "ESt3 with AL2, braked",
        made: Model(DistributorKind::ESt3AL2),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bg,
        size: 100,
        parameters: "ESt3AL2HBG300",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (3.9, 5.0, 3.5, 2.5, BrakeDelays::P),
        dt: 0.01,
        courses: [0x3688_996a_388f_1495, 0x8d19_91cb_c63b_29ab],
    },
    Reference {
        name: "ESt3d with PZZ",
        made: Model(DistributorKind::ESt3),
        cylinders: (3.8, 0.1524, 0.1, 2),
        volume: 75.0,
        friction: FrictionPair::P10Bgu,
        size: 12,
        parameters: "ESt3d_PZZ",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0x783f_aa0c_1c0a_3a84, 0x4c4b_d1b6_fea3_162c],
    },
    Reference {
        name: "ESt3, 10 inches",
        made: Model(DistributorKind::NESt3),
        cylinders: (3.8, 0.127, 0.1, 2),
        volume: 40.0,
        friction: FrictionPair::P10Bgu,
        size: 10,
        parameters: "NESt3",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (0.0, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.02,
        courses: [0x6fa1_501e_1868_64e9, 0x21d5_baf5_692a_36a9],
    },
    Reference {
        name: "ESt4, 14 inches",
        made: Model(DistributorKind::ESt4),
        cylinders: (3.8, 0.1778, 0.1, 2),
        volume: 150.0,
        friction: FrictionPair::P10Bgu,
        size: 14,
        parameters: "ESt4",
        load: (20.0, 1.0, 0.0),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0xecff_11d6_ed6d_3000, 0xfd12_55ef_1b3c_16fa],
    },
    Reference {
        name: "ESt4 with REL2 of 16 inches",
        made: Model(DistributorKind::ESt4),
        cylinders: (3.8, 0.1778, 0.1, 2),
        volume: 150.0,
        friction: FrictionPair::Disc1,
        size: 200,
        parameters: "ESt4HBG300-s216",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0x394c_cefb_e3bf_377c, 0x3c02_b609_342b_2adc],
    },
    Reference {
        name: "ESt4d with ED",
        made: Model(DistributorKind::ESt4),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 375.0,
        friction: FrictionPair::P10Bgu,
        size: 375,
        parameters: "ESt4d-ED",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (4.5, 5.0, 3.5, 1.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0x668e_cb1d_54c3_b383, 0x1051_ff53_b3e3_1dea],
    },
    Reference {
        name: "ESt4 with AL2",
        made: Model(DistributorKind::ESt4),
        cylinders: (3.8, 0.1778, 0.1, 2),
        volume: 150.0,
        friction: FrictionPair::Disc2,
        size: 150,
        parameters: "ESt4AL2",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0xf3e0_c75b_f640_dfb7, 0x373b_4484_fc3d_cd06],
    },
    Reference {
        name: "LSt",
        made: Model(DistributorKind::LSt),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 200.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "LSt",
        load: (20.0, 60.0, 1.5),
        rapid: (0.6, 55.0, 0.0, 0.0),
        anti_slip: 1.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0x94f8_0def_6600_f9a4, 0x9409_604d_1b48_4f54],
    },
    Reference {
        name: "LSt with two speeds, braked",
        made: Model(DistributorKind::LSt),
        cylinders: (4.5, 0.1778, 0.1, 4),
        volume: 200.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "LSt",
        load: (20.0, 60.0, 1.5),
        rapid: (0.5, 55.0, 70.0, 50.0),
        anti_slip: 0.0,
        start: (3.8, 5.0, 3.5, 2.0, BrakeDelays::R),
        dt: 0.02,
        courses: [0x3f82_c695_4245_1a2a, 0x971b_d416_e7b1_f8db],
    },
    Reference {
        name: "EStED",
        made: Model(DistributorKind::EStED),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 200.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "EStED",
        load: (20.0, 60.0, 1.5),
        rapid: (0.6, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0x6d3e_cb57_6b85_f9be, 0xe8f5_4b4b_9e86_a821],
    },
    Reference {
        name: "EStED against slipping, braked",
        made: Model(DistributorKind::EStED),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 200.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "EStED",
        load: (20.0, 1.0, 1.5),
        rapid: (0.7, 50.0, 70.0, 50.0),
        anti_slip: 1.5,
        start: (4.0, 5.0, 3.5, 2.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0xc5c9_1c1e_297a_711a, 0x7048_1788_9aa0_6903],
    },
    Reference {
        name: "EP2",
        made: Model(DistributorKind::EP2),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 150.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "EP2",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0x9a84_c815_4897_a370, 0xb1d8_f9dd_a0fd_d192],
    },
    Reference {
        name: "EP1",
        made: Model(DistributorKind::EP1),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 150.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "EP1",
        load: (20.0, 60.0, 1.5),
        rapid: (0.8, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 1.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0x615f_23c9_3a45_37fb, 0x08aa_fe0f_3032_76cc],
    },
    Reference {
        name: "CV1",
        made: Model(DistributorKind::CV1),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "CV1",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0xa234_9c7b_39b4_2c6e, 0x1058_ec4c_3046_8d6f],
    },
    Reference {
        name: "CV1-L-TR",
        made: Model(DistributorKind::CV1_L_TR),
        cylinders: (3.8, 0.1778, 0.1, 4),
        volume: 200.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "CV1_L_TR",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (4.5, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0x3aaa_8927_346b_04b4, 0xaa66_f8f9_47ef_a95f],
    },
    Reference {
        name: "ESt",
        made: Older(OldKind::Est),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::P),
        dt: 0.01,
        courses: [0x34bf_9d95_ef95_5fbb, 0x3b8f_6cc2_d91e_7bde],
    },
    Reference {
        name: "old ESt3",
        made: Older(OldKind::Est3),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0x70e8_39f6_4d95_007d, 0x5639_3e5e_4392_e718],
    },
    Reference {
        name: "old ESt3 with AL2",
        made: Older(OldKind::Est3Al2),
        cylinders: (3.8, 0.2032, 0.14, 1),
        volume: 100.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::G),
        dt: 0.01,
        courses: [0x968c_8332_34d1_3d16, 0x6e33_3e0e_b0ff_c858],
    },
    Reference {
        name: "old ESt4 with the rapid step",
        made: Older(OldKind::Est4R),
        cylinders: (3.8, 0.1778, 0.1, 2),
        volume: 150.0,
        friction: FrictionPair::P10Bgu,
        size: 0,
        parameters: "",
        load: (20.0, 60.0, 1.5),
        rapid: (1.0, 55.0, 0.0, 0.0),
        anti_slip: 0.0,
        start: (5.0, 5.0, 3.5, 0.0, BrakeDelays::R),
        dt: 0.01,
        courses: [0x2002_50cd_9b9d_3253, 0xcc1e_97a6_ae05_69a0],
    },
];
