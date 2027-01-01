// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_catenary_cantilever_characterisation.cpp,
// tests/unit/test_catenary_cantilever_solve_characterisation.cpp, tests/unit/test_catenary_catalog_characterisation.cpp,
// tests/unit/test_catenary_chain_characterisation.cpp, tests/unit/test_catenary_conversion.cpp,
// tests/unit/test_catenary_disconnector_cable.cpp, tests/unit/test_catenary_disconnector_entry.cpp, tests/unit/test_catenary_file_name.cpp,
// tests/unit/test_catenary_findings.cpp, tests/unit/test_catenary_insulator_name.cpp,
// tests/unit/test_catenary_isolated_hidden.cpp, tests/unit/test_catenary_network_characterisation.cpp,
// tests/unit/test_catenary_plan_grid.cpp, tests/unit/test_catenary_power_build_characterisation.cpp,
// tests/unit/test_catenary_power_factor_characterisation.cpp, tests/unit/test_catenary_power_insulator_bridge.cpp,
// tests/unit/test_catenary_power_island_feed.cpp, tests/unit/test_catenary_power_overlap.cpp,
// tests/unit/test_catenary_power_solve_characterisation.cpp, tests/unit/test_catenary_scene_characterisation.cpp,
// tests/unit/test_catenary_scene_freed_memory.cpp, tests/unit/test_catenary_scene_names.cpp,
// tests/unit/test_catenary_solver_characterisation.cpp, tests/unit/test_catenary_suspension_characterisation.cpp,
// tests/unit/test_catenary_tables_characterisation.cpp, tests/unit/test_catenary_tensioner_parse_characterisation.cpp,
// tests/unit/test_catenary_tensioner_solve_characterisation.cpp, tests/unit/test_catenary_y_low_height.cpp
mod bypass;
mod cantilever;
mod circuit;
mod demo;
mod devices;
mod dust;
mod entries;
mod fitted;
mod installation;
mod joints;
mod measure;
mod newer;
mod powerline;
mod scene;
mod spans;
mod towers;
mod wiring;

/// `std::mt19937`.
pub struct Mersenne([u32; 624], usize);

impl Mersenne {
    pub fn new(seed: u32) -> Self {
        let mut state = [seed; 624];
        for index in 1..624 {
            let last = state[index - 1];
            state[index] = 1_812_433_253_u32
                .wrapping_mul(last ^ last >> 30)
                .wrapping_add(index as u32);
        }
        Self(state, 624)
    }

    pub fn below(&mut self, bound: usize) -> usize {
        if self.1 == 624 {
            for index in 0..624 {
                let next = self.0[index] & 0x8000_0000 | self.0[(index + 1) % 624] & 0x7fff_ffff;
                let twist = if next & 1 == 1 { 0x9908_b0df } else { 0 };
                self.0[index] = self.0[(index + 397) % 624] ^ next >> 1 ^ twist;
            }
            self.1 = 0;
        }
        let mut value = self.0[self.1];
        self.1 += 1;
        value ^= value >> 11;
        value ^= value << 7 & 0x9d2c_5680;
        value ^= value << 15 & 0xefc6_0000;
        (value ^ value >> 18) as usize % bound
    }

    pub fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

/// FNV-1a going on from a hash.
pub fn fnv(text: &str, hash: u64) -> u64 {
    text.bytes().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
    })
}

/// Compares two texts line by line, so that the first difference is told.
pub fn compare(now: &str, expected: &str) {
    for (index, (now, expected)) in now.lines().zip(expected.lines()).enumerate() {
        assert_eq!(now, expected, "line {}", index + 1);
    }
    assert_eq!(now.lines().count(), expected.lines().count());
}
