// SPDX-License-Identifier: MPL-2.0
// The steam locomotive of physics/steam. No vehicle of the game uses it yet, and no .fiz of the installation has a steam engine:
// it is stepped here alone, with the speed of its wheels given by the scenario.
#include "stdafx.h"
#include "run.h"

#include <format>

#include "commands.h"

namespace reference
{
namespace
{
void set(steam::detailed::locomotive_controls &Controls, std::string const &Name, double const Value)
{
	using controls = steam::detailed::locomotive_controls;
	static std::map<std::string, double controls::*, std::less<>> const amounts{
	    {"regulator", &controls::regulator},
	    {"reverser", &controls::reverser},
	    {"blower", &controls::blower},
	    {"ashpan_dampers", &controls::ashpan_dampers},
	    {"firehole_door", &controls::firehole_door},
	    {"firing", &controls::firing},
	    {"live_steam_injector", &controls::live_steam_injector},
	    {"exhaust_steam_injector", &controls::exhaust_steam_injector},
	    {"blowdown", &controls::blowdown},
	    {"clinkering", &controls::clinkering},
	    {"air_pump", &controls::air_pump},
	    {"train_heating", &controls::train_heating},
	};
	static std::map<std::string, bool controls::*, std::less<>> const switches{
	    {"cylinder_cocks", &controls::cylinder_cocks},
	    {"generator", &controls::generator},
	    {"sanding", &controls::sanding},
	};
	if (auto const found{amounts.find(Name)}; found != amounts.end())
	{
		Controls.*(found->second) = Value;
	}
	else if (auto const flag{switches.find(Name)}; flag != switches.end())
	{
		Controls.*(flag->second) = Value != 0.0;
	}
	else
	{
		throw std::runtime_error("no such control of the steam locomotive: " + Name);
	}
}
} // namespace

void runSteam(scenario const &Scenario, patterns const &Wanted, run_options const &Options)
{
	steam::detailed::parameters const parameters;
	steam::detailed::locomotive locomotive{parameters};
	steam::detailed::locomotive_controls controls;
	steam::detailed::locomotive_environment environment;
	auto const step{Scenario.step};
	auto const every{Options.every > 0 ? Options.every : Scenario.every};
	trace trace{Options.output + ".csv", Wanted, {"frame", "time", "vehicle", "speed", "omega"}};
	std::ofstream operations{Options.output + ".ops.csv", std::ios::binary};
	operations << "frame,time,vehicle,operation,arguments,result\n";
	// the speed goes evenly from one to the other in the time given
	auto speed{0.0}, from{0.0}, to{0.0}, since{0.0}, over{0.0}; // [m/s, s]
	steam::detailed::locomotive_output output;
	trace.declare(locomotive);
	trace.declare(output);
	auto greatestForce{0.0};
	auto greatestPower{0.0};
	auto const steps{std::lround(Scenario.duration / step)};
	for (long now = 0;; ++now)
	{
		auto const time{static_cast<double>(now) * step};
		auto const omega{speed / (0.5 * parameters.wheel_diameter)};
		if (now % every == 0)
		{
			trace.row({std::to_string(now), detail::printed(time), "steam", detail::printed(speed), detail::printed(omega)}, locomotive, output);
		}
		if (now >= steps)
		{
			break;
		}
		for (auto const &event : Scenario.events)
		{
			auto const period{event.every > 0.0 ? std::max(1L, std::lround(event.every / step)) : 1L};
			if (auto const first{std::lround(event.from / step)}; now < first || now > std::lround(event.until / step) || (now - first) % period != 0)
			{
				continue;
			}
			if (event.words.empty())
			{
				throw std::runtime_error(std::format("line {}: no value of {}", event.line, event.operation));
			}
			auto const value{numberOf(event.words[0])};
			if (event.operation == "speed") // [km/h], [s]
			{
				from = speed;
				to = value / 3.6;
				since = time;
				over = event.words.size() > 1 ? numberOf(event.words[1]) : 0.0;
			}
			else
			{
				set(controls, event.operation, value);
			}
			operations << now << ',' << detail::printed(time) << ",steam," << event.operation << ',' << event.words[0] << (event.words.size() > 1 ? " " + event.words[1] : "") << ",\n";
		}
		speed = over > 0.0 ? from + (to - from) * std::min(1.0, (time + step - since) / over) : to;
		environment.relative_speed = speed;
		output = locomotive.step(step, speed / (0.5 * parameters.wheel_diameter), controls, environment);
		greatestForce = std::max(greatestForce, std::abs(output.rim_force));
		greatestPower = std::max(greatestPower, output.rim_power);
	}
	std::cout << std::format("{} rows of {} columns\nsteam: greatest force {:.1f} kN, power {:.0f} kW, boiler {:.2f} bar at the end, water {:.0f} kg, fuel on the grate {:.0f} kg\n", trace.rows(), trace.columns(),
	                         greatestForce / 1000.0, greatestPower, output.boiler_pressure, output.water_mass, output.fuel_on_grate);
	for (auto const &column : trace.strange())
	{
		std::cout << "strange: " << column << "\n";
	}
}
} // namespace reference
