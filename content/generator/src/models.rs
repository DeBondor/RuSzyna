// SPDX-License-Identifier: MPL-2.0
//! The models of the scenery and the names they are placed by.

use crate::around;
use crate::buildings::{self as b, House};
use crate::mesh::Model;
use crate::palette::cell;
use crate::trackside as t;
use std::collections::BTreeMap;

/// The km posts, a sign every half of a kilometre.
pub const KILOMETRES: [&str; 8] = [
    "KM0,0", "KM0,5", "KM1,0", "KM1,5", "KM2,0", "KM2,5", "KM3,0", "KM3,5",
];

/// The name of the model of a km post.
pub fn kilometre(i: usize) -> String {
    format!("km_{:02}", i * 5)
}

/// All models of the scenery by their names in `models/testowo`.
pub fn all() -> BTreeMap<String, Model> {
    let mut out: BTreeMap<String, Model> = BTreeMap::new();
    let mut add = |name: &str, model: Model| {
        out.insert(name.into(), model);
    };
    add("semafor", t::main_signal());
    add("tarcza", t::distant_signal());
    add("manewrowa", t::shunting_signal());
    for n in 1..=3 {
        add(&format!("wskaznik_{n}"), t::approach_board(n));
    }
    for key in ["A", "B1", "B2", "C1", "C2", "D"] {
        add(&format!("tabliczka_{}", key.to_lowercase()), t::plate(key));
    }
    for (i, key) in KILOMETRES.iter().enumerate() {
        add(&kilometre(i), t::board(key, 0.45, 1.1, true));
    }
    for (name, key) in [
        ("predkosc_6", "V6"),
        ("predkosc_7", "V7"),
        ("predkosc_8", "V8"),
        ("w4", "W4"),
    ] {
        add(name, t::board(key, 0.6, 2.6, false));
    }
    for (name, key) in [
        ("tablica_kladka", "KLADKA"),
        ("tablica_zakaz", "ZAKAZ"),
        ("tablica_uwaga", "UWAGA"),
        ("tablica_wyjscie", "WYJSCIE"),
        ("tablica_peron", "PERON1"),
        ("tablica_sklep", "SKLEP"),
        ("tablica_rozklad", "PLAN"),
    ] {
        add(name, t::board(key, 0.6, 2.3, true));
    }
    add("nazwa_testowo", t::board("TESTOWO", 0.75, 2.6, true));
    add("nazwa_probowice", t::board("PROBOWICE", 0.75, 2.6, true));
    add("slup_l", t::mast(-0.25));
    add("slup_p", t::mast(0.25));
    add("bramka_10", t::gantry(-7.5, 3.0));
    add("bramka_15", t::gantry(-12.6, 3.0));
    add("bramka_20", t::gantry(-12.6, 7.6));
    add("wieszak", t::hanger());
    add("wspornik_l", t::tunnel_bracket(-0.25));
    add("wspornik_p", t::tunnel_bracket(0.25));
    add("koziol", t::buffer_stop());
    add("rogatka", t::barrier());
    add("szafa", t::relay_box());
    add("naped", t::point_machine());

    add("peron", b::platform());
    add("peron_koniec", b::platform_end(false));
    add("peron_koniec_2", b::platform_end(true));
    add("kladka", b::footbridge());
    add("dworzec_testowo", b::station("TESTOWO"));
    add("dworzec_probowice", b::station("PROBOWICE"));
    for (i, (wide, deep, floors, walls)) in [
        (10.0, 8.0, 1, cell::PLASTER),
        (12.0, 9.0, 2, cell::PLASTER_GREEN),
        (9.0, 8.5, 2, cell::PLASTER_WARM),
        (14.0, 9.0, 1, cell::CREAM),
        (24.0, 10.0, 3, cell::PLASTER),
    ]
    .into_iter()
    .enumerate()
    {
        let house = House {
            wide,
            deep,
            floors,
            walls,
            door: wide * 0.5,
        };
        add(&format!("dom_{}", i + 1), b::house(&house));
    }
    add("magazyn", b::goods_shed());
    add("podstacja", b::substation());
    add("latarnia", b::lamp(5.0));
    add("latarnia_ulica", b::lamp(7.5));
    add("lawka", b::bench());
    add("kosz", b::bin());
    add("wiata", b::shelter());
    add("lipa_1", around::tree("testowo/lipa", 9.0, 8.0));
    add("lipa_2", around::tree("testowo/lipa", 12.5, 11.0));
    add("brzoza_1", around::tree("testowo/brzoza", 8.0, 6.0));
    add("brzoza_2", around::tree("testowo/brzoza", 11.0, 7.5));
    add("swierk_1", around::tree("testowo/swierk", 10.0, 4.5));
    add("swierk_2", around::tree("testowo/swierk", 15.0, 6.5));
    add("krzak", around::tree("testowo/krzak", 1.7, 2.2));
    add("siatka", around::fence());
    add("auto_1", around::car(cell::RED));
    add("auto_2", around::car(cell::BLUE));
    add("auto_3", around::car(cell::LIGHT_GREY));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Paint;

    #[test]
    fn models_are_light() {
        for (name, m) in all() {
            assert!(m.size() > 0 && m.size() < 4000, "{name}: {}", m.size());
        }
    }

    #[test]
    fn every_sign_exists() {
        // an unknown sign would show the first pixel of the picture
        let nothing = crate::signs::paint("no such sign");
        let Paint::Piece([.., r, _]) = nothing else {
            panic!("signs are pieces of a picture");
        };
        for (name, m) in all() {
            for p in m.parts.iter().filter(|p| p.texture == t::SIGNS) {
                let right = p
                    .triangles
                    .iter()
                    .flat_map(|t| t.corners)
                    .fold(0.0, |a: f64, c| a.max(c.uv[0]));
                assert!(right > r + 0.001, "{name} has a sign which isn't in the picture");
            }
        }
    }
}
