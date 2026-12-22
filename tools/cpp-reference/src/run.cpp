// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "run.h"

#include <format>
#include <set>

#include "commands.h"
#include "driver.h"
#include "utilities/Globals.h"

namespace reference
{
namespace
{
// what came of a vehicle, for the summary
struct outcome
{
	double fastest{0.0}; // [km/h]
	double furthest{0.0}; // [m]
	double start{0.0};
	double greatestForce{0.0}; // [N]
	double greatestCurrent{0.0}; // [A]
	double greatestCylinder{0.0}; // [bar]
	double leastPipe{1e9}; // [bar]
};

class runner
{
  public:
	runner(scenario const &Scenario, patterns const &Wanted, run_options const &Options)
	    : m_scenario{Scenario}, m_frame{Scenario.step * (Options.iterations > 0 ? Options.iterations : Scenario.iterations)}, m_iterations{Options.iterations > 0 ? Options.iterations : Scenario.iterations},
	      m_every{Options.every > 0 ? Options.every : Scenario.every}, m_trace{Options.output + ".csv", Wanted, {"frame", "time", "vehicle", "position"}}, m_operations{Options.output + ".ops.csv", std::ios::binary}
	{
		applySettings(Scenario.settings);
		seedRandom(Scenario.seed);
		loadWeights(Options.installation);
		m_world.around = Scenario.around;
		std::set<std::string, std::less<>> names{"track", "voltage", "weather", "*"};
		for (auto const &order : Scenario.vehicles)
		{
			if (false == names.insert(order.name).second)
			{
				throw std::runtime_error("two vehicles of the name " + order.name);
			}
			auto &added{m_world.add(order, Options.installation)};
			added.physics->SetCouplerPhysics(Global.coupler_physics);
			m_outcomes.push_back({.start = added.position});
		}
		if (m_world.items.empty())
		{
			throw std::runtime_error("no vehicles");
		}
		m_operations << "frame,time,vehicle,operation,arguments,result\n";
	}

	void go()
	{
		for (auto const &item : m_world.items)
		{
			for (auto const &[operation, value] : item->order.pressures)
			{
				act(*item, operation, {value});
			}
		}
		for (auto const &item : m_world.items)
		{
			m_trace.declare(*item->physics);
		}
		sample();
		auto const frames{std::lround(m_scenario.duration / m_frame)};
		auto const second{std::max(1L, std::lround(1.0 / m_frame))};
		for (m_now = 0; m_now < frames;)
		{
			carryOut();
			if (m_now % second == 0)
			{
				mind();
			}
			m_world.step(m_scenario.step, m_iterations);
			++m_now;
			watch();
			if (m_now % m_every == 0)
			{
				sample();
			}
		}
	}

	void tell() const
	{
		std::cout << std::format("{} rows of {} columns, {:.1f} s\n", m_trace.rows(), m_trace.columns(), static_cast<double>(m_now) * m_frame);
		for (std::size_t i = 0; i < m_outcomes.size(); ++i)
		{
			auto const &item{*m_world.items[i]};
			auto const &physics{*item.physics};
			auto const &came{m_outcomes[i]};
			std::cout << std::format("{:12} {:18} moved {:8.2f} m, fastest {:6.2f} km/h, at the end {:6.2f}, force {:7.1f} kN, current {:7.1f} A, cylinder {:.2f} bar, pipe down to {:.2f}, damage {}, couplings {}/{}\n",
			                         item.order.name, physics.TypeName, item.position - came.start, came.fastest, physics.Vel, came.greatestForce / 1000.0, came.greatestCurrent, came.greatestCylinder,
			                         came.leastPipe, physics.DamageFlag.Bits(), physics.Couplers[VehicleEnd::front].CouplingFlag.Bits(), physics.Couplers[VehicleEnd::rear].CouplingFlag.Bits());
		}
		for (auto const &column : m_trace.strange())
		{
			std::cout << "strange: " << column << "\n";
		}
	}

  private:
	double time() const { return static_cast<double>(m_now) * m_frame; }

	void sample()
	{
		for (auto const &item : m_world.items)
		{
			m_trace.row({std::to_string(m_now), detail::printed(time()), item->order.name, detail::printed(item->position)}, *item->physics);
		}
	}

	void act(world::item &Item, std::string const &Operation, std::vector<std::string> const &Arguments)
	{
		auto const result{operate(Item, Operation, {Arguments})};
		std::string joined;
		for (auto const &word : Arguments)
		{
			joined += (joined.empty() ? "" : " ") + word;
		}
		m_operations << m_now << ',' << detail::printed(time()) << ',' << Item.order.name << ',' << Operation << ',' << joined << ',' << result << '\n';
	}

	// the operations of the scenario at this time
	void carryOut()
	{
		for (auto const &event : m_scenario.events)
		{
			auto const first{std::lround(event.from / m_frame)};
			auto const last{std::lround(event.until / m_frame)};
			auto const period{event.every > 0.0 ? std::max(1L, std::lround(event.every / m_frame)) : 1L};
			if (m_now < first || m_now > last || (m_now - first) % period != 0)
			{
				continue;
			}
			try
			{
				carryOut(event);
			}
			catch (std::exception const &error)
			{
				throw std::runtime_error(std::format("line {}: {}", event.line, error.what()));
			}
		}
	}

	void carryOut(scenario::event const &Event)
	{
		if (Event.operation.empty())
		{
			change(m_world.around, Event.target, Event.words);
			std::string joined;
			for (auto const &word : Event.words)
			{
				joined += (joined.empty() ? "" : " ") + word;
			}
			m_operations << m_now << ',' << detail::printed(time()) << ',' << Event.target << ",set," << joined << ",\n";
			return;
		}
		auto any{false};
		for (auto const &item : m_world.items)
		{
			if (Event.target != "*" && Event.target != item->order.name)
			{
				continue;
			}
			any = true;
			if (Event.operation == "Prepare")
			{
				m_preparing.insert(item.get());
			}
			else if (Event.operation == "ReleaseBrakes")
			{
				driver::release(m_world, *item, actor());
			}
			else
			{
				act(*item, Event.operation, Event.words);
			}
		}
		if (false == any)
		{
			throw std::runtime_error("no vehicle " + Event.target);
		}
	}

	// what the drivers do once a second
	void mind()
	{
		for (auto const &item : m_world.items)
		{
			if (item->order.cab == 0)
			{
				continue;
			}
			if (m_scenario.attended)
			{
				driver::attend(*item, actor());
			}
			if (m_preparing.contains(item.get()) && driver::prepare(m_world, *item, actor()))
			{
				m_preparing.erase(item.get());
				std::cout << std::format("{} ready at {:.0f} s\n", item->order.name, time());
			}
		}
	}

	driver::act actor()
	{
		return [this](world::item &Item, std::string const &Operation, std::vector<std::string> const &Arguments) { act(Item, Operation, Arguments); };
	}

	void watch()
	{
		for (std::size_t i = 0; i < m_outcomes.size(); ++i)
		{
			auto const &physics{*m_world.items[i]->physics};
			auto &came{m_outcomes[i]};
			came.fastest = std::max(came.fastest, physics.Vel);
			came.greatestForce = std::max(came.greatestForce, std::abs(physics.Ft()));
			came.greatestCurrent = std::max(came.greatestCurrent, std::abs(physics.Im));
			came.greatestCylinder = std::max(came.greatestCylinder, physics.brakes.cylinderPressure);
			came.leastPipe = std::min(came.leastPipe, physics.brakePipe.Pressure());
		}
	}

	scenario const &m_scenario;
	double m_frame; // [s]
	int m_iterations;
	int m_every;
	world m_world;
	trace m_trace;
	std::ofstream m_operations;
	std::vector<outcome> m_outcomes;
	std::set<world::item *> m_preparing;
	long m_now{0}; // frames done
};
} // namespace

void run(scenario const &Scenario, patterns const &Wanted, run_options const &Options)
{
	runner runner{Scenario, Wanted, Options};
	runner.go();
	runner.tell();
}
} // namespace reference
