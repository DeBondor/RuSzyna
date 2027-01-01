// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/dieselengine.h, physics/components/dieselgenerator.h, physics/components/dieselgovernor.h, physics/components/devices.h, physics/vehicle.h
//! The diesel engine with its cooling, its pumps, the torque converter, the retarder and the generator, and a steam
//! engine: what they keep from step to step.

use rsz_dynamics::diesel_cooling::DieselCooling;

use super::steam::SteamState;
use crate::types::Device;
use crate::types::state_macro::state;

state! {
    /// The engine itself (`DieselEngine`).
    pub struct DieselEngine {
        /// The fuel given, 0 to 1 (`dizel_fill`).
        pub fill: f64,
        /// The clutch: 0 out, 1 in (`dizel_engage`).
        pub clutch: f64,
        /// How hard the clutch is pressed now, 0 to 1 (`dizel_engagestate`).
        pub clutch_pressure: f64,
        /// The automatic gearbox goes down (-1), stays (0) or goes up (1) (`dizel_automaticgearstatus`).
        pub gear_shift: f64,
        /// The start is asked for (`dizel_startup`).
        pub startup_requested: bool,
        /// The ignition is asked for (`dizel_ignition`).
        pub ignition_requested: bool,
        /// It spins up to its idle revolutions (`dizel_spinup`).
        pub spinning_up: bool,
        /// How long until it fires \[s\], 0 once it runs by itself.
        pub firing_countdown: f64,
        /// The difference of the speeds of the plates of the clutch \[rad/s\] (`dizel_engagedeltaomega`).
        pub clutch_slip: f64,
        /// The revolutions of the step before \[1/s\] (`dizel_n_old`).
        pub previous_revolutions: f64,
        /// The torque \[N m\] (`dizel_Torque`).
        pub torque: f64,
        /// The power \[kW\] (`dizel_Power`).
        pub power: f64,
        /// The least revolutions the governor holds \[1/s\] (`dizel_nreg_min`).
        pub governor_min: f64,
        /// The most revolutions the governor lets \[1/s\].
        pub governor_max: f64,
        /// The fuel it burns \[l/h\] (`dizel_FuelConsumptionActual`).
        pub fuel_flow: f64,
        /// The fuel it burnt so far \[l\] (`dizel_FuelConsumptedTotal`).
        pub fuel_used: f64,
    }

    /// The flags of one of the circuits of the cooling (`EngineHeat::fluid_circuit_t`).
    pub struct FluidCircuit {
        /// Too cold.
        pub cold: bool,
        /// Hot enough to be cooled.
        pub warm: bool,
        /// Too hot.
        pub hot: bool,
        /// Flows.
        pub flowing: bool,
    }

    /// The temperatures of the engine in the model of the original (`EngineHeat`).
    pub struct EngineHeat {
        /// The cooling is on.
        pub cooling: bool,
        /// The main water circuit.
        pub water: FluidCircuit,
        /// The auxiliary water circuit.
        pub auxiliary_water: FluidCircuit,
        /// The oil.
        pub oil: FluidCircuit,
        /// The fault flag (`PA`).
        pub fault: bool,
        /// The revolutions of the fan of the main circuit \[1/min\] (`rpmw`).
        pub fan: f32,
        /// The revolutions it is to have \[1/min\] (`rpmwz`).
        pub fan_target: f32,
        /// The shutters of the main circuit are open (`zaluzje1`).
        pub shutters: bool,
        /// The revolutions of the fan of the auxiliary circuit \[1/min\] (`rpmw2`).
        pub auxiliary_fan: f32,
        /// The revolutions it is to have \[1/min\] (`rpmwz2`).
        pub auxiliary_fan_target: f32,
        /// The shutters of the auxiliary circuit are open (`zaluzje2`).
        pub auxiliary_shutters: bool,
        /// The temperature of the air \[degrees C\] (`Te`).
        pub ambient: f32 = 15.0,
        /// Of the engine (`Ts`).
        pub engine_temperature: f32 = 50.0,
        /// Of the oil (`To`).
        pub oil_temperature: f32 = 45.0,
        /// Of the radiator of the main circuit (`Tsr`).
        pub radiator_temperature: f32 = 50.0,
        /// Of the water of the main circuit (`Twy`).
        pub water_temperature: f32 = 50.0,
        /// Of the radiator of the auxiliary circuit (`Tsr2`).
        pub auxiliary_radiator_temperature: f32 = 40.0,
        /// Of the water of the auxiliary circuit (`Twy2`).
        pub auxiliary_water_temperature: f32 = 40.0,
        /// What the gauge of the main circuit shows (`temperatura1`).
        pub gauge: f32 = 50.0,
        /// What the gauge of the auxiliary circuit shows (`temperatura2`).
        pub auxiliary_gauge: f32 = 40.0,
        /// The engine is too hot, the lamp is lit (`engine_is_hot`).
        pub engine_is_hot: bool,
    }

    /// The torque converter (`TorqueConverter`, `hydro_TC_*`).
    pub struct TorqueConverterState {
        /// How full it is, 0 to 1.
        pub fill: f64,
        /// The lock-up clutch is closed.
        pub locked_up: bool,
        /// The torque taken from the engine \[N m\].
        pub torque_in: f64,
        /// The torque given on \[N m\].
        pub torque_out: f64,
        /// The ratio of the two.
        pub torque_ratio: f64 = 1.0,
        /// How far the lock-up clutch is in, 0 to 1 (`hydro_TC_LockupRate`).
        pub lockup_rate: f64,
        /// The revolutions of the shaft from the engine \[1/s\].
        pub revolutions_in: f64,
        /// The revolutions of the shaft to the gearbox \[1/s\].
        pub revolutions_out: f64,
    }

    /// The hydraulic retarder (`Retarder`, `hydro_R_*`).
    pub struct RetarderState {
        /// How full it is, 0 to 1.
        pub fill: f64,
        /// Its torque \[N m\].
        pub torque: f64,
        /// Its revolutions \[1/min\].
        pub revolutions: f64,
        /// Its clutch is in.
        pub clutch: bool,
    }

    /// The main generator by its characteristic (`DieselGenerator::State`).
    pub struct GeneratorState {
        /// The current of the exciter against the full one.
        pub excitation: f64,
        /// The field against the full one.
        pub field: f64,
        /// The regulator of the load, 0 to 1.
        pub load_regulator: f64 = 1.0,
        /// The load the pilot of the regulator sees \[kW\].
        pub filtered_power: f64,
        /// The position of the table of the last step.
        pub position: i32 = -1,
        /// The current of the last step \[A\].
        pub current: f64,
        /// The table of the last step was one of `DEGenUIEmergency`.
        pub emergency: bool,
        /// And whether the field of the motors was shunted in it.
        pub shunted: bool,
    }

    /// The governor of the engine by the balance of its moments (`DieselGovernor`).
    pub struct GovernorState {
        /// It holds the revolutions.
        pub engaged: bool,
        /// Of the governor with an integral part, a fill; of the one with a droop, the revolutions it feels \[1/s\].
        pub integral: f64,
        /// The rack, 0 to 1.
        pub rack: f64,
        /// The revolutions it is to hold \[1/s\].
        pub set_revolutions: f64,
        /// The boost of the turbocharger, 0 to 1.
        pub boost: f64,
        /// The power the engine gives its shaft \[kW\].
        pub shaft_power: f64,
        /// The rack moved while the starter turns the engine.
        pub primed: bool,
        /// The rated revolutions of the definition \[1/min\].
        pub max_rpm: f64,
        /// The most power of the generator \[kW\].
        pub max_generator_power: f64,
    }

    /// The dynamic brake of a diesel-electric (`DEDynamicBrake`).
    pub struct DieselDynamicBrake {
        /// How hard it is asked to brake, following the demand, 0 to 1.
        pub level: f64,
        /// Its force, against the movement \[N\].
        pub force: f64,
    }

    /// The oil pump (`oil_pump`).
    pub struct OilPump {
        /// Allowed or asked to work.
        pub enabled: bool,
        /// Asked to stop.
        pub disabled: bool,
        /// Works.
        pub active: bool,
        /// How much oil there is, against the usual (`resource_amount`).
        pub amount: f32 = 1.0,
        /// The pressure it heads for \[MPa\].
        pub pressure_target: f32,
        /// The pressure \[MPa\].
        pub pressure: f32,
    }

    /// The water heater (`water_heater`).
    pub struct WaterHeater {
        /// Its breaker is on.
        pub breaker: bool,
        /// Asked to work.
        pub enabled: bool,
        /// Works.
        pub active: bool,
        /// Damaged by working without water flowing.
        pub damaged: bool,
    }

    /// The switches of the cooling on the desk, for `CoolingModel=HeatBalance` (`CoolingSwitches`).
    pub struct CoolingSwitches {
        /// The cooling works by itself.
        pub automatic: bool = true,
        /// The shutters of the water, by hand.
        pub water_shutters: bool,
        /// The shutters of the oil, by hand.
        pub oil_shutters: bool,
        /// The fan, by hand.
        pub fan: bool,
    }

    /// The protections of the engine and its starter (`EngineGuardConfig`).
    pub struct EngineGuardState {
        /// The temperatures took the load off (`LoadShed`).
        pub load_shed: bool,
        /// The safety governor tripped, until the engine has stopped (`EngineOverspeed`).
        pub overspeed: bool,
        /// The emergency excitation is switched on (`EmergencyExcitation`).
        pub emergency_excitation: bool,
        /// The current of the starter \[A\] (`StarterCurrent`).
        pub starter_current: f64,
        /// How long the starter has been turning the engine \[s\] (`crankingTime`).
        pub cranking_time: f64,
    }

    /// The engine with all its machinery.
    pub struct DieselState {
        /// The engine. Its revolutions are [`crate::traction::state::TractionState::revolutions`].
        pub engine: DieselEngine,
        /// Its temperatures.
        pub heat: EngineHeat,
        /// The cooling by the heat balance, of a definition which has it (`dieselCooling`).
        pub cooling: Option<DieselCooling>,
        /// The switches of that cooling.
        pub cooling_switches: CoolingSwitches,
        /// The torque converter.
        pub converter: TorqueConverterState,
        /// The retarder.
        pub retarder: RetarderState,
        /// The generator.
        pub generator: GeneratorState,
        /// The governor.
        pub governor: GovernorState,
        /// The dynamic brake.
        pub dynamic_brake: DieselDynamicBrake,
        /// The protections.
        pub guard: EngineGuardState,
        /// The fuel pump.
        pub fuel_pump: Device,
        /// The oil pump.
        pub oil_pump: OilPump,
        /// The water pump.
        pub water_pump: Device,
        /// The breaker of the water pump is on (`WaterPump.breaker`).
        pub water_pump_breaker: bool,
        /// The water heater.
        pub water_heater: WaterHeater,
        /// The two water circuits are joined (`WaterCircuitsLink`).
        pub water_circuits_link: bool,
        /// The boiler, the cylinders and the stores of a steam locomotive, for the model of `rsz_steam`, or the stores of its
        /// tender. The original keeps it apart from its vehicle.
        pub steam: Option<Box<SteamState>>,
        /// The levers of the steam locomotive.
        pub steam_controls: rsz_steam::Controls,
    }
}
