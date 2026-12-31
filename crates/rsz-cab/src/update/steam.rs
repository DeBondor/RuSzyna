// SPDX-License-Identifier: MPL-2.0
//! What the levers and the needles of a steam locomotive stand at.

use rsz_physics::diesel::steam::SteamLever;
use rsz_vehicle_def::cab::Control;

use crate::commands::steam_lever;
use crate::work::{Work, on};

impl Work<'_> {
    /// Where a lever or a needle of a steam locomotive stands: a lever as a share of its way, a needle in the unit of its scale. None
    /// for the controls of other vehicles.
    pub(super) fn read_steam(&self, control: Control) -> Option<f32> {
        use Control as C;
        let diesel = &self.controlled().diesel;
        if let Some(lever) = steam_lever(control) {
            // the rake springs back, and is there while it is held
            let (_, most) = lever.range();
            let share = lever.of(&diesel.steam_controls) / most;
            return Some(match lever {
                SteamLever::Clinkering => on(share > 0.0),
                _ => share as f32,
            });
        }
        let readings = diesel
            .steam
            .as_ref()
            .map(|steam| steam.readings)
            .unwrap_or_default();
        let value = match control {
            C::SteamFiremanSwitch => {
                return Some(on(diesel.steam.as_ref().is_some_and(|steam| steam.fireman)));
            }
            C::BoilerPressure => readings.boiler_pressure,
            C::SteamChestPressure => readings.chest_pressure,
            C::WaterGlass => readings.water_glass,
            C::Superheat => readings.superheat,
            C::SteamTemperature => readings.steam_temperature,
            C::TenderWater => readings.tender_water,
            C::TenderCoal => readings.tender_coal,
            _ => return None,
        };
        Some(value as f32)
    }
}
