// SPDX-License-Identifier: MPL-2.0
//! What a steam locomotive and its tender keep from step to step, and what is shown and heard of them.

use rsz_steam::{Locomotive, LocomotiveOutput, LocomotiveState, STANDARD_ATMOSPHERE};
use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;

/// The water and the coal of a tender which is a vehicle of its own \[kg\].
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TenderStores {
    /// The water.
    pub water: f64,
    /// The coal.
    pub coal: f64,
}

/// What the gauges of the cab, the sounds, the smoke and the records take from a steam locomotive: plain numbers of the last step.
/// On a machine which only shows the vehicle they are what it was told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SteamReadings {
    /// Of the boiler, over the air \[bar\].
    pub boiler_pressure: f64,
    /// Of the steam chests, over the air \[bar\].
    pub chest_pressure: f64,
    /// Of the exhaust passages, over the air \[bar\].
    pub exhaust_pressure: f64,
    /// The water over its normal level \[m\].
    pub water_level: f64,
    /// Where it stands in the glass: 0 at the lowest level allowed, 1 at the top; it can't show more or less.
    pub water_glass: f64,
    /// Of the steam in the chests \[degrees C\].
    pub steam_temperature: f64,
    /// How much hotter that steam is than the one of the boiler \[K\].
    pub superheat: f64,
    /// Of the gases in the firebox \[degrees C\].
    pub fire_temperature: f64,
    /// The water left for the injectors \[kg\].
    pub tender_water: f64,
    /// The coal left \[kg\].
    pub tender_coal: f64,
    /// How often steam was let out of a cylinder since the vehicle was put down: four beats a turn of the wheels.
    pub beats: u32,
    /// How sharp the last beat was, over the pressure of the exhaust \[bar\].
    pub beat_pressure: f64,
    /// The steam out of the blast pipe \[m/s\].
    pub blast: f64,
    /// The steam out of the chimney, of the engine and of the blower \[kg/s\].
    pub chimney_steam: f64,
    /// The gases of the fire out of the chimney \[kg/s\].
    pub chimney_gas: f64,
    /// How black the smoke is, 0 to 1.
    pub smoke: f64,
    /// Out of the safety valves \[kg/s\].
    pub safety_valves: f64,
    /// Out of the blower \[kg/s\].
    pub blower: f64,
    /// Out of the cylinder cocks and the relief valves \[kg/s\].
    pub cocks: f64,
    /// The water through the injectors \[kg/s\].
    pub injectors: f64,
    /// The steam used in all, but what the safety valves waste \[kg/s\].
    pub steam_used: f64,
    /// The coal burnt \[kg/s\].
    pub coal_burnt: f64,
}

impl SteamReadings {
    /// Of a locomotive which hasn't made a step yet.
    pub(super) fn standing(locomotive: &Locomotive) -> Self {
        let boiler = &locomotive.boiler.state;
        let stores = &locomotive.stores;
        Self {
            boiler_pressure: (boiler.pressure - STANDARD_ATMOSPHERE) / rsz_steam::BAR,
            water_glass: water_glass(locomotive),
            tender_water: stores.water,
            tender_coal: stores.coal,
            ..Self::default()
        }
    }

    /// Of a step.
    pub(super) fn take(&mut self, output: &LocomotiveOutput, locomotive: &Locomotive) {
        let effects = &output.effects;
        if effects.beats.count > 0 {
            self.beats = self.beats.wrapping_add(effects.beats.count);
            self.beat_pressure = effects.beat_pressure_bar();
        }
        self.boiler_pressure = output.boiler_pressure;
        self.chest_pressure = output.chest_pressure;
        self.exhaust_pressure = output.exhaust_pressure;
        self.water_level = output.water_level;
        self.water_glass = water_glass(locomotive);
        self.steam_temperature = output.steam_temperature;
        self.superheat = (output.steam_temperature - output.saturation_temperature).max(0.0);
        self.fire_temperature = output.firebox_temperature;
        self.tender_water = output.stores.water;
        self.tender_coal = output.stores.coal;
        self.blast = output.nozzle_velocity;
        self.chimney_steam = effects.chimney_steam;
        self.chimney_gas = effects.chimney_gas;
        self.smoke = effects.smoke_darkness;
        self.safety_valves = output.safety_valve_flow;
        self.blower = effects.blower_flow;
        self.cocks = output.cocks_flow;
        self.injectors = output.feed_flow;
        self.steam_used = output.regulator_flow + output.auxiliary_flow;
        self.coal_burnt = output.burn_rate;
    }
}

/// See [`SteamReadings::water_glass`].
fn water_glass(locomotive: &Locomotive) -> f64 {
    let boiler = &locomotive.parameters().boiler;
    let height = boiler.water_volume_max - boiler.water_volume_min;
    ((locomotive.boiler.state.water_volume - boiler.water_volume_min) / height).clamp(0.0, 1.0)
}

state! {
    /// A steam locomotive, or its tender.
    pub struct SteamState {
        /// The boiler, the cylinders and what a tender on the vehicle itself holds. None for a tender.
        pub locomotive: Option<LocomotiveState>,
        /// What a tender holds which is a vehicle of its own.
        pub tender: Option<TenderStores>,
        /// What is shown and heard.
        pub readings: SteamReadings,
        /// The fireman tends the fire and the water. Without one the driver does it all alone.
        pub fireman: bool = true,
    }
}
