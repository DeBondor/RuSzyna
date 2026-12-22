// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_station_names.cpp

use super::*;

const BIALA: &str = "Biała_Podlaska";
const LODZ: &str = "Łódź_Żabieniec";
const CZESTOCHOWA: &str = "Częstochowa_Osobowa";
const LETTERS: &str = "ĄĆĘŁŃÓŚŹŻąćęłńóśźż";
const OSTRAVA: &str = "Ostrava_hl.nádraží";

#[test]
fn ascii_takes_off_the_marks_and_nothing_else() {
    assert_eq!(station_ascii(BIALA), "Biala_Podlaska");
    assert_eq!(station_ascii(LODZ), "Lodz_Zabieniec");
    assert_eq!(station_ascii(CZESTOCHOWA), "Czestochowa_Osobowa");
    assert_eq!(station_ascii(LETTERS), "ACELNOSZZacelnoszz");
    for same in ["Warszawa_Zachodnia", "Nowy Targ", OSTRAVA] {
        assert_eq!(station_ascii(same), same);
    }
}

fn lettered() -> String {
    plain()
        .replace("Gorna", BIALA)
        .replace("Srodkowa", CZESTOCHOWA)
        .replace("Dolna", LODZ)
}

#[test]
fn a_timetable_keeps_the_letters_for_showing() {
    let diagnostics = Diagnostics::default();
    let mut files = MemoryFiles::default();
    files.insert("scenery/a.txt", rsz_text::encode_1250(&lettered()));
    files.insert("scenery/b.txt", lettered());
    for name in ["a", "b"] {
        let data = Timetable::load(&files, name, &diagnostics).unwrap();
        assert_eq!(
            (data.from.written.as_str(), data.to.written.as_str()),
            (BIALA, LODZ)
        );
        let written: Vec<&str> = data
            .stops
            .iter()
            .map(|stop| stop.station.written.as_str())
            .collect();
        assert_eq!(written, [BIALA, CZESTOCHOWA, LODZ]);
        let ascii: Vec<&str> = data
            .stops
            .iter()
            .map(|stop| stop.station.ascii.as_str())
            .collect();
        assert_eq!(ascii, ["Biala_Podlaska", "Czestochowa_Osobowa", "Lodz_Zabieniec"]);
        assert_eq!(
            (data.from.ascii.as_str(), data.to.ascii.as_str()),
            (ascii[0], ascii[2])
        );
        assert_eq!((data.stops[1].ware.as_str(), data.stops[2].tracks), ("po", 2));
    }
    let same = read(&station_ascii(&lettered())).unwrap();
    assert!(
        same.stops
            .iter()
            .all(|stop| stop.station.ascii == stop.station.written)
    );
}

#[test]
fn two_spellings_have_one_key() {
    for (left, right) in [
        (BIALA, "Biala_Podlaska"),
        ("Biala_Podlaska", BIALA),
        (LODZ, "Lodz_Zabieniec"),
        ("Rzepędź", "Rzepedź"),
        ("BAŁTYK_GŁÓWNY", "Bałtyk_Główny"),
        ("BAŁTYK_GŁÓWNY", "baltyk_glowny"),
        ("ZAGÓRZ", "Zagórz"),
        ("Biała Podlaska", BIALA),
        ("Biala Podlaska", "biala_podlaska"),
        (OSTRAVA, "ostrava_hl.nádraží"),
    ] {
        assert!(same_station(left, right), "{left} {right}");
    }
    assert_eq!(station_key(BIALA), "biala_podlaska");
    assert_eq!(station_key("Biała Podlaska"), "biala_podlaska");
    assert_eq!(station_key(LETTERS), "acelnoszzacelnoszz");
    for (left, right) in [
        (BIALA, "Biala"),
        ("Biala_Podlaska", "Biala_Podlaska_po"),
        ("Gorna", ""),
        ("Biala-Podlaska", "Biala_Podlaska"),
        ("BialaPodlaska", "Biala_Podlaska"),
        (OSTRAVA, "Ostrava_hl.nadrazi"),
    ] {
        assert!(!same_station(left, right), "{left} {right}");
    }
}

#[test]
fn a_board_finds_its_station() {
    let stop = "Biala_Podlaska";
    for name in [
        BIALA,
        "Biala_Podlaska",
        "BIAŁA_PODLASKA",
        "biala_podlaska",
        "Biała Podlaska",
        "Biala Podlaska",
    ] {
        assert!(
            stop_point_is_for(&format!("PassengerStopPoint:{name}"), stop),
            "{name}"
        );
    }
    assert!(stop_point_is_for("PassengerStopPoint:Lodz_Zabieniec", LODZ));
    for text in [
        "PassengerStopPoint:Biala",
        "PassengerStopPoint:Biala_Podlaska_po",
        "Biala_Podlaska",
        "passengerstoppoint:Biala_Podlaska",
        "SetVelocity",
        "",
        // a memory cell keeps what an event cuts off
        "PassengerStopPoint:Biala_Podlaska#W4-1",
        "PassengerStopPoint:",
    ] {
        assert!(!stop_point_is_for(text, stop), "{text}");
    }
    assert!(stop_point_is_for("PassengerStopPoint:Gorna#1", "Gorna#1"));
    assert!(stop_point_is_for("PassengerStopPoint:", ""));
}

#[test]
fn captions_and_the_station_of_a_board() {
    assert_eq!(station_caption(BIALA), "Biała Podlaska");
    assert_eq!(station_caption("[End of route]"), "[End of route]");
    assert_eq!(station_caption("a\tb"), "a b");
    for (text, station) in [
        ("PassengerStopPoint:Biala_Podlaska", "Biala_Podlaska"),
        ("PassengerStopPoint:Biała Podlaska#W4-P1-T2-1", "Biała Podlaska"),
        ("PassengerStopPoint:Lodz_Zabieniec  #1", "Lodz_Zabieniec"),
        ("PassengerStopPoint:#1", ""),
        ("SetVelocity 40", ""),
        ("", ""),
    ] {
        assert_eq!(stop_point_station(text), station);
    }
}
