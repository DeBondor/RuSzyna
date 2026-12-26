// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driverhints_def.h (the English texts of the hints)
//! The texts for the player by their keys, in English and in Polish.

/// A text with its key. `{0}` is the place of its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Text {
    /// The key: [`crate::Hint::text_key`], [`crate::Orders::text_key`].
    pub key: &'static str,
    /// In English.
    pub english: &'static str,
    /// In Polish.
    pub polish: &'static str,
}

const fn text(key: &'static str, english: &'static str, polish: &'static str) -> Text {
    Text { key, english, polish }
}

/// All texts of this crate.
#[rustfmt::skip]
pub const TEXTS: &[Text] = &[
    text("ai.hint.battery_on", "Switch on battery", "Włącz baterię"),
    text("ai.hint.battery_off", "Switch off battery", "Wyłącz baterię"),
    text("ai.hint.radio_on", "Switch on radio", "Włącz radiotelefon"),
    text("ai.hint.radio_off", "Switch off radio", "Wyłącz radiotelefon"),
    text("ai.hint.radio_fuse_on", "Close radio fuse", "Załącz bezpiecznik radiotelefonu"),
    text("ai.hint.radio_channel", "Tune into channel {0}", "Ustaw kanał radiowy {0}"),
    text("ai.hint.oil_pump_on", "Switch on oil pump", "Włącz pompę oleju"),
    text("ai.hint.oil_pump_off", "Switch off oil pump", "Wyłącz pompę oleju"),
    text("ai.hint.fuel_pump_on", "Switch on fuel pump", "Włącz pompę paliwa"),
    text("ai.hint.fuel_pump_off", "Switch off fuel pump", "Wyłącz pompę paliwa"),
    text("ai.hint.pantograph_air_from_main", "Switch the pantograph three-way valve to the main reservoir", "Przestaw kurek trójdrogowy pantografów na zbiornik główny"),
    text("ai.hint.pantograph_air_from_compressor", "Switch the pantograph three-way valve to the auxiliary compressor", "Przestaw kurek trójdrogowy pantografów na sprężarkę pomocniczą"),
    text("ai.hint.pantograph_compressor_on", "Switch on pantograph compressor", "Włącz sprężarkę pantografów"),
    text("ai.hint.pantograph_compressor_off", "Switch off pantograph compressor", "Wyłącz sprężarkę pantografów"),
    text("ai.hint.pantographs_valve_on", "Enable pantographs valve", "Włącz zawór pantografów"),
    text("ai.hint.pantographs_valve_off", "Disable pantographs valve", "Wyłącz zawór pantografów"),
    text("ai.hint.front_pantograph_up", "Raise pantograph A", "Podnieś pantograf A"),
    text("ai.hint.front_pantograph_down", "Lower pantograph A", "Opuść pantograf A"),
    text("ai.hint.rear_pantograph_up", "Raise pantograph B", "Podnieś pantograf B"),
    text("ai.hint.rear_pantograph_down", "Lower pantograph B", "Opuść pantograf B"),
    text("ai.hint.converter_on", "Switch on converter", "Włącz przetwornicę"),
    text("ai.hint.converter_off", "Switch off converter", "Wyłącz przetwornicę"),
    text("ai.hint.converter_relay_reset", "Reset converter overload relay", "Odblokuj przekaźnik nadmiarowy przetwornicy"),
    text("ai.hint.ground_relay_reset", "Reset main circuit ground relay", "Odblokuj przekaźnik ziemnozwarciowy obwodu głównego"),
    text("ai.hint.motor_relay_reset", "Reset traction motors overload relay", "Odblokuj przekaźniki nadmiarowe silników trakcyjnych"),
    text("ai.hint.line_breaker_close", "Close line breaker", "Załącz wyłącznik szybki"),
    text("ai.hint.line_breaker_open", "Open line breaker", "Wyłącz wyłącznik szybki"),
    text("ai.hint.compressor_on", "Switch on compressor", "Włącz sprężarkę"),
    text("ai.hint.compressor_off", "Switch off compressor", "Wyłącz sprężarkę"),
    text("ai.hint.front_blowers_on", "Switch on front motor blowers", "Włącz przednie wentylatory silników"),
    text("ai.hint.front_blowers_off", "Switch off front motor blowers", "Wyłącz przednie wentylatory silników"),
    text("ai.hint.rear_blowers_on", "Switch on rear motor blowers", "Włącz tylne wentylatory silników"),
    text("ai.hint.rear_blowers_off", "Switch off rear motor blowers", "Wyłącz tylne wentylatory silników"),
    text("ai.hint.spring_brake_on", "Apply spring brake", "Zaciągnij hamulec sprężynowy"),
    text("ai.hint.spring_brake_off", "Release spring brake", "Zwolnij hamulec sprężynowy"),
    text("ai.hint.hand_brake_on", "Apply manual brake", "Zaciągnij hamulec ręczny"),
    text("ai.hint.hand_brake_off", "Release manual brake", "Zwolnij hamulec ręczny"),
    text("ai.hint.controller_to_idle", "Set engine to idle", "Ustaw bieg jałowy silnika"),
    text("ai.hint.controller_to_series", "Set master controller to series mode", "Ustaw nastawnik na jazdę szeregową"),
    text("ai.hint.water_heater_on", "Switch on water heater", "Włącz podgrzewacz wody"),
    text("ai.hint.water_heater_off", "Switch off water heater", "Wyłącz podgrzewacz wody"),
    text("ai.hint.water_heater_breaker_on", "Switch on water heater breaker", "Załącz bezpiecznik podgrzewacza wody"),
    text("ai.hint.water_heater_breaker_off", "Switch off water heater breaker", "Wyłącz bezpiecznik podgrzewacza wody"),
    text("ai.hint.water_pump_on", "Switch on water pump", "Włącz pompę wody"),
    text("ai.hint.water_pump_off", "Switch off water pump", "Wyłącz pompę wody"),
    text("ai.hint.water_pump_breaker_on", "Switch on water pump breaker", "Załącz bezpiecznik pompy wody"),
    text("ai.hint.water_pump_breaker_off", "Switch off water pump breaker", "Wyłącz bezpiecznik pompy wody"),
    text("ai.hint.water_circuits_link_on", "Link water circuits", "Połącz obiegi wody"),
    text("ai.hint.water_circuits_link_off", "Unlink water circuits", "Rozłącz obiegi wody"),
    text("ai.hint.wait_temperature", "Wait for warm up to complete", "Zaczekaj, aż silnik się rozgrzeje"),
    text("ai.hint.controller_to_zero", "Set master controller to neutral", "Ustaw nastawnik na zero"),
    text("ai.hint.controller_unlock_reverser", "Set master controller to position {0}", "Ustaw nastawnik na pozycję {0}"),
    text("ai.hint.train_brake_unlock_pipe", "Set brake controller to pipe filling mode", "Ustaw hamulec zespolony na napełnianie przewodu"),
    text("ai.hint.train_brake_release", "Release train brake", "Zwolnij hamulec zespolony"),
    text("ai.hint.train_brake_apply", "Apply train brake", "Zahamuj hamulcem zespolonym"),
    text("ai.hint.direction_forward", "Set reverser to forward", "Ustaw nawrotnik do przodu"),
    text("ai.hint.direction_backward", "Set reverser to reverse", "Ustaw nawrotnik do tyłu"),
    text("ai.hint.direction_other", "Switch reverser to opposite direction", "Przestaw nawrotnik na przeciwny kierunek"),
    text("ai.hint.direction_none", "Set reverser to neutral", "Ustaw nawrotnik na zero"),
    text("ai.hint.wait_pressure", "Wait for main reservoir to fill", "Zaczekaj na napełnienie zbiornika głównego"),
    text("ai.hint.wait_pantograph_pressure", "Wait for sufficient air pressure in pantograph subsystem", "Zaczekaj na ciśnienie w układzie pantografów"),
    text("ai.hint.wait_brake_charge", "Wait for the train brakes to charge", "Zaczekaj na napełnienie hamulców składu"),
    text("ai.hint.sand_on", "Switch on sanding", "Włącz piasecznice"),
    text("ai.hint.sand_off", "Switch off sanding", "Wyłącz piasecznice"),
    text("ai.hint.door_locks_on", "Switch on door locks", "Włącz blokadę drzwi"),
    text("ai.hint.departure_signal_on", "Switch on departure signal", "Włącz sygnał odjazdu"),
    text("ai.hint.departure_signal_off", "Switch off departure signal", "Wyłącz sygnał odjazdu"),
    text("ai.hint.right_doors_open", "Open the doors on the right", "Otwórz drzwi po prawej"),
    text("ai.hint.right_doors_close", "Close the doors on the right", "Zamknij drzwi po prawej"),
    text("ai.hint.left_doors_open", "Open the doors on the left", "Otwórz drzwi po lewej"),
    text("ai.hint.left_doors_close", "Close the doors on the left", "Zamknij drzwi po lewej"),
    text("ai.hint.right_doors_permit", "Permit opening the doors on the right", "Zezwól na otwieranie drzwi po prawej"),
    text("ai.hint.right_doors_forbid", "Revoke the permit to open the doors on the right", "Cofnij zezwolenie na otwieranie drzwi po prawej"),
    text("ai.hint.left_doors_permit", "Permit opening the doors on the left", "Zezwól na otwieranie drzwi po lewej"),
    text("ai.hint.left_doors_forbid", "Revoke the permit to open the doors on the left", "Cofnij zezwolenie na otwieranie drzwi po lewej"),
    text("ai.hint.door_steps_on", "Switch on doorsteps", "Włącz stopnie wejściowe"),
    text("ai.hint.door_steps_off", "Switch off doorsteps", "Wyłącz stopnie wejściowe"),
    text("ai.hint.horn_on", "Sound the horn", "Podaj sygnał syreną"),
    text("ai.hint.horn_off", "Switch off horn", "Wyłącz syrenę"),
    text("ai.hint.train_lights_on", "Switch on consist lights", "Włącz oświetlenie składu"),
    text("ai.hint.train_lights_off", "Switch off consist lights", "Wyłącz oświetlenie składu"),
    text("ai.hint.train_heating_on", "Switch on consist heating", "Włącz ogrzewanie składu"),
    text("ai.hint.train_heating_off", "Switch off consist heating", "Wyłącz ogrzewanie składu"),
    text("ai.hint.acknowledge_alerter", "Acknowledge alerter", "Skasuj czuwak"),
    text("ai.hint.acknowledge_cab_signal", "Acknowledge SHP", "Skasuj SHP"),
    text("ai.hint.adapter_attach", "Attach coupling adapter", "Załóż półsprzęg"),
    text("ai.hint.adapter_remove", "Remove coupling adapter", "Zdejmij półsprzęg"),
    text("ai.hint.second_controller_to_zero", "Switch off field shunting", "Wyłącz bocznikowanie"),
    text("ai.hint.power_less", "Reduce tractive force", "Zmniejsz siłę pociągową"),
    text("ai.hint.power_more", "Increase tractive force", "Zwiększ siłę pociągową"),
    text("ai.hint.brake_less", "Reduce braking force", "Zmniejsz siłę hamowania"),
    text("ai.hint.brake_more", "Increase braking force", "Zwiększ siłę hamowania"),
    text("ai.hint.brakes_release", "Release train brakes", "Zwolnij hamulce pociągu"),
    text("ai.hint.brake_lap", "Lap train brake", "Ustaw hamulec na odcięcie"),
    text("ai.hint.independent_brake_apply", "Apply independent brake", "Zahamuj hamulcem dodatkowym"),
    text("ai.hint.independent_brake_release", "Release independent brake", "Zwolnij hamulec dodatkowy"),
    text("ai.hint.anti_slip", "Apply anti slip brake", "Użyj przyhamowania przeciwpoślizgowego"),
    text("ai.hint.wait_load_exchange", "Wait for passenger exchange to complete", "Zaczekaj na koniec wymiany pasażerów"),
    text("ai.hint.wait_departure_time", "Wait for departure time", "Zaczekaj na godzinę odjazdu"),
    text("ai.hint.wait_conductor", "Wait for the conductor's signal to go", "Zaczekaj na sygnał odjazdu od konduktora"),
    text("ai.hint.head_lamps_pc1", "Switch on Pc 1 head lamp code", "Włącz sygnał Pc 1 na czole"),
    text("ai.hint.head_lamps_pc2", "Switch on Pc 2 head lamp code", "Włącz sygnał Pc 2 na czole"),
    text("ai.hint.tail_lamps_pc5", "Switch on Pc 5 tail lamp code", "Włącz sygnał Pc 5 na końcu"),
    text("ai.hint.shunt_lamps_tb1", "Switch on Tb 1 head lamp code", "Włącz sygnał Tb 1"),
    text("ai.hint.lamps_off", "Switch off lights", "Wyłącz światła"),
    text("ai.hint.releaser_on", "Actuate the brake releaser", "Włącz odluźniacz"),
    text("ai.hint.releaser_off", "Let the brake releaser go", "Puść odluźniacz"),
    text("ai.hint.buffers_compress", "Apply tractive force to compress buffers", "Dociśnij zderzaki siłą pociągową"),
    text("ai.hint.cab_activate", "Activate cabin", "Aktywuj kabinę"),
    text("ai.hint.cab_deactivate", "Deactivate cabin", "Dezaktywuj kabinę"),
    text("ai.order.wait", "Wait for orders", "Czekaj na polecenia"),
    text("ai.order.prepare_engine", "Prepare the engine", "Uruchom pojazd"),
    text("ai.order.release_engine", "Shut the engine down", "Wyłącz pojazd"),
    text("ai.order.change_direction", "Change direction", "Zmień kierunek jazdy"),
    text("ai.order.connect", "Couple", "Podłącz wagony"),
    text("ai.order.disconnect", "Uncouple", "Odłącz wagony"),
    text("ai.order.shunt", "Shunt", "Jedź manewrowo"),
    text("ai.order.loose_shunt", "Push without coupling", "Pchaj bez sprzęgania"),
    text("ai.order.obey_train", "Drive as a train", "Jedź pociągowo"),
    text("ai.order.bank", "Bank a train", "Popychaj pociąg"),
];

/// The text of a key.
pub fn find(key: &str) -> Option<&'static Text> {
    TEXTS.iter().find(|text| text.key == key)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::{Hint, Orders};

    #[test]
    fn every_step_and_order_has_both_texts() {
        let orders = [
            Orders::WAIT,
            Orders::PREPARE_ENGINE,
            Orders::RELEASE_ENGINE,
            Orders::CHANGE_DIRECTION,
            Orders::CONNECT,
            Orders::DISCONNECT,
            Orders::SHUNT,
            Orders::LOOSE_SHUNT,
            Orders::OBEY_TRAIN,
            Orders::BANK,
        ];
        let keys: Vec<&str> = (Hint::ALL.iter().map(|hint| hint.text_key()))
            .chain(orders.map(|orders| orders.text_key(false)))
            .collect();
        for key in &keys {
            let text = find(key).unwrap_or_else(|| panic!("no text of {key}"));
            assert!(!text.english.is_empty() && !text.polish.is_empty());
            assert_eq!(text.english.contains("{0}"), text.polish.contains("{0}"), "{key}");
        }
        let known: BTreeSet<&str> = TEXTS.iter().map(|text| text.key).collect();
        assert_eq!(known.len(), TEXTS.len(), "a key twice");
        assert_eq!(known, keys.into_iter().collect(), "one nobody asks for");
    }
}
