// SPDX-License-Identifier: MPL-2.0
// Prints the figures of the C++ model which tests/against_cpp.rs compares the port with (tests/data/cpp_figures.txt).
// Built against the C++ sources, with an empty stdafx.h in the folder STUB:
//   g++ -std=c++20 -O2 -I STUB -I $RSZ_CPP_DIR figures.cpp $RSZ_CPP_DIR/physics/steam/*.cpp -o figures
#include <cmath>
#include <cstdio>
#include <numbers>

#include "physics/steam/locomotive.h"

using namespace steam::detailed;

namespace
{

void put(char const *Group, std::initializer_list<double> Values)
{
	std::printf("%s", Group);
	for (auto const value : Values)
	{
		std::printf(" %.17g", value);
	}
	std::printf("\n");
}

void properties()
{
	for (auto const pressure : {0.1e5, 0.2e5, 0.65e5, 1.01325e5, 3.3e5, 10.0e5, 15.72325e5, 24.9e5, 30.0e5})
	{
		auto const s{saturation(pressure)};
		put("saturation", {pressure, s.temperature, s.liquid_volume, s.vapour_volume, s.liquid_energy, s.vapour_energy, s.liquid_enthalpy, s.vapour_enthalpy, s.liquid_entropy, s.vapour_entropy});
	}
	for (auto const temperature : {300.0, 340.0, 372.756, 453.03, 490.0, 600.0})
	{
		put("saturation_pressure", {temperature, saturation_pressure(temperature)});
	}
	for (auto const pressure : {0.5e5, 1.3e5, 9.0e5, 14.0e5})
	{
		for (auto const temperature : {350.0, 480.0, 611.0, 900.0})
		{
			auto const s{superheated_steam(pressure, temperature)};
			put("superheated", {pressure, temperature, s.volume, s.enthalpy, s.entropy, s.heat_capacity, s.energy});
		}
	}
	for (auto const energy : {0.4e6, 1.5e6, 2.5e6, 2.6e6, 2.9e6, 3.4e6})
	{
		for (auto const volume : {0.0011, 0.05, 0.14, 0.4, 1.7, 9.0})
		{
			for (auto const guess : {0.0, 5.0e5})
			{
				auto const f{state_from_energy_and_volume(energy, volume, guess)};
				put("state", {energy, volume, guess, f.pressure, f.temperature, f.dryness, f.enthalpy});
			}
		}
	}
	for (auto const dryness : {0.7, 0.95, 1.0})
	{
		for (auto const downstream : {1.0e5, 6.0e5, 9.5e5, 11.0e5})
		{
			put("orifice", {dryness, downstream, orifice_flow({0.01, 0.8}, {10.0e5, 0.2, dryness}, downstream)});
		}
	}
}

void gear()
{
	parameters const data;
	valve_gear gear{data.valve_gear, data.cylinders};
	auto const middle{mid_gear(gear)};
	put("mid_gear", {middle, weighshaft_angle(data.valve_gear, middle, 0.4), weighshaft_angle(data.valve_gear, middle, -0.7), reverser_position(data.valve_gear, middle, -0.2)});
	for (auto const weighshaft : {-0.45, -0.2, -0.09, 0.1, 0.38})
	{
		auto const e{valve_timing(gear, weighshaft)};
		put("timing", {weighshaft, e.forward ? 1.0 : 0.0, e.die_block_mean, e.die_block_max, e.die_block_slip, e.valve_travel_forward, e.valve_travel_back, e.cutoff[0], e.cutoff[1], e.release[0],
		               e.release[1], e.compression[0], e.compression[1], e.admission[0], e.admission[1], e.admission_opening[0], e.admission_opening[1], e.exhaust_opening[0], e.exhaust_opening[1]});
	}
	put("cutoff", {30.0, weighshaft_for_cutoff(gear, 30.0, true), weighshaft_for_cutoff(gear, 30.0, false)});
	for (auto const crank : {0.0, 1.0, 2.5, 4.0, 6.0, -1.0, 9.0})
	{
		gear.reset();
		auto const p{gear.follow(crank, -0.2)};
		auto const o{gear.openings(p.valve)};
		put("position", {crank, p.valve, p.die_block, p.link, p.lever, p.crosshead, gear.piston(crank), gear.piston_rate(crank), o.front_admission, o.front_exhaust, o.back_admission, o.back_exhaust});
	}
}

void put_engine(char const *Name, engine const &Engine, engine_output const &o)
{
	put(Name, {o.torque, o.friction_torque, o.rim_force, o.indicated_power, o.regulator_flow, o.cylinder_flow, o.nozzle_flow, o.nozzle_velocity, o.nozzle_enthalpy_flow, o.cocks_flow, o.superheater_heat,
	           o.wall_heat, o.chest_pressure, o.chest_temperature, o.exhaust_pressure, o.exhaust_temperature, o.exhaust_dryness, o.exhaust_volume, o.chamber_pressures[0], o.chamber_pressures[1],
	           o.chamber_pressures[2], o.chamber_pressures[3], o.crank, o.weighshaft, o.die_block, Engine.chest.mass, Engine.chest.energy, Engine.exhaust.mass, Engine.exhaust.energy,
	           Engine.wall_temperature[0], Engine.wall_temperature[1], Engine.wall_temperature[2], Engine.wall_temperature[3], Engine.block_temperature[0], Engine.block_temperature[1]});
}

void run_engine(double const Omega, double const Regulator, double const Reverser, bool const Cocks, double const Smokebox)
{
	parameters const data;
	engine drive{data};
	drive.warm_up(480.0, 9.0e5, 600.0);
	auto const steam{saturation(13.0e5)};
	engine_input input;
	input.regulator = Regulator;
	input.reverser = Reverser;
	input.cylinder_cocks = Cocks;
	input.boiler_pressure = 13.0e5;
	input.steam_volume = steam.vapour_volume;
	input.steam_enthalpy = steam.vapour_enthalpy;
	input.superheater_temperature = 620.0;
	input.smokebox_pressure = Smokebox;
	for (auto step{1}; step <= 100; ++step)
	{
		auto const output{drive.step(0.01, Omega, input)};
		if (step % 25 == 0)
		{
			put_engine("engine", drive, output);
		}
	}
}

void put_locomotive(locomotive_output const &o)
{
	put("locomotive", {o.rim_force, o.torque, o.friction_torque, o.indicated_power, o.rim_power, o.crank_angle, o.weighshaft_angle, o.die_block, o.boiler_pressure, o.saturation_temperature, o.water_mass,
	                   o.water_volume, o.water_level, o.steam_dryness, o.regulator_flow, o.auxiliary_flow, o.safety_valve_flow, o.feed_flow, o.safety_valves_open ? 1.0 : 0.0, o.fusible_plug_melted ? 1.0 : 0.0,
	                   o.evaporation_power, o.lagging_loss, o.fuel_on_grate, o.fuel_layer, o.clinker, o.burn_rate, o.firing_rate, o.excess_air, o.unburnt_loss, o.fire_power, o.adiabatic_temperature,
	                   o.firebox_temperature, o.smokebox_temperature, o.air_flow, o.gas_flow, o.smokebox_vacuum, o.superheater_metal_temperature, o.chest_pressure, o.steam_temperature, o.exhaust_pressure,
	                   o.exhaust_temperature, o.exhaust_dryness, o.nozzle_flow, o.nozzle_velocity, o.cocks_flow, o.cylinder_wall_loss, o.chamber_pressures[0], o.chamber_pressures[1], o.chamber_pressures[2],
	                   o.chamber_pressures[3], o.wall_temperatures[0], o.wall_temperatures[1], o.wall_temperatures[2], o.wall_temperatures[3], o.tender_water, o.tender_coal, o.sand, o.locomotive_mass,
	                   o.tender_mass});
}

// a drive with everything in it: standing under the blower, starting with the cocks open, notching up, drifting, reversing
void drive()
{
	locomotive engine;
	engine.steam_boiler.set_state(13.0e5, 9.6);
	ambient_parameters air;
	air.pressure = 0.98e5;
	air.temperature = 268.15;
	engine.set_ambient(air);
	for (auto step{0}; step < 1500; ++step)
	{
		auto const time{0.02 * step};
		locomotive_controls c;
		locomotive_environment e;
		auto omega{0.0};
		c.generator = true;
		if (time < 5.0)
		{
			c.blower = 0.6;
			c.firehole_door = 0.5;
			c.firing = 1.0;
			c.air_pump = 1.0;
			c.ashpan_dampers = 0.8;
		}
		else if (time < 12.0)
		{
			c.regulator = 0.3;
			c.reverser = 1.0;
			c.cylinder_cocks = time < 8.0;
			c.sanding = true;
			omega = 0.4 * (time - 5.0);
		}
		else if (time < 20.0)
		{
			c.regulator = 0.9;
			c.reverser = 0.35;
			c.exhaust_steam_injector = 0.7;
			c.live_steam_injector = 0.2;
			c.firing = 0.6;
			c.train_heating = 0.1;
			c.clinkering = 0.001;
			omega = 2.8 + 2.0 * (time - 12.0);
			e.relative_speed = omega * 0.925;
		}
		else if (time < 26.0)
		{
			c.reverser = 0.6;
			c.live_steam_injector = 1.0;
			c.blowdown = 2.0;
			omega = 18.0 - (time - 20.0);
			e.relative_speed = omega * 0.925;
		}
		else
		{
			c.regulator = 0.2;
			c.reverser = -0.6;
			c.blower = 0.2;
			omega = -2.0;
		}
		auto const output{engine.step(0.02, omega, c, e)};
		if (step % 50 == 49)
		{
			put_locomotive(output);
		}
	}
}

} // namespace

int main()
{
	properties();
	gear();
	run_engine(0.0, 0.1, 1.0, true, 1.01e5);
	run_engine(6.0, 0.5, 0.8, false, 1.0e5);
	run_engine(-9.0, 1.0, -0.4, false, 1.0e5);
	run_engine(25.0, 1.0, 0.2, false, 0.98e5);
	run_engine(20.0, 0.0, 0.0, false, 1.01e5);
	drive();
}
