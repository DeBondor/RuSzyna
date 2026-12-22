// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "scenario.h"

#include <format>

#include "commands.h"
#include "utilities/Globals.h"

namespace reference
{
namespace
{
std::vector<std::string> wordsOf(std::string const &Line)
{
	std::istringstream text{Line};
	std::vector<std::string> words;
	for (std::string word; text >> word && false == word.starts_with('#');)
	{
		words.push_back(word);
	}
	return words;
}

std::pair<std::string, std::string> keyOf(std::string const &Word)
{
	auto const sign{Word.find('=')};
	return sign == std::string::npos ? std::pair{Word, std::string{"1"}} : std::pair{Word.substr(0, sign), Word.substr(sign + 1)};
}

vehicle_order orderOf(std::vector<std::string> const &Words, std::size_t const Path, std::string const &Name)
{
	vehicle_order order;
	if (Path >= Words.size())
	{
		throw std::runtime_error("a vehicle without a definition");
	}
	order.path = Words[Path];
	order.name = Name;
	for (auto i{Path + 1}; i < Words.size(); ++i)
	{
		auto const [key, value]{keyOf(Words[i])};
		if (key == "name")
		{
			order.name = value;
		}
		else if (key == "cab")
		{
			order.cab = static_cast<int>(numberOf(value));
		}
		else if (key == "reversed")
		{
			order.reversed = numberOf(value) != 0.0;
		}
		else if (key == "ready")
		{
			order.ready = numberOf(value) != 0.0;
		}
		else if (key == "speed")
		{
			order.speed = numberOf(value);
		}
		else if (key == "load")
		{
			auto const colon{value.find(':')};
			order.load = value.substr(0, colon);
			order.loadAmount = colon == std::string::npos ? 1.f : static_cast<float>(numberOf(std::string_view{value}.substr(colon + 1)));
		}
		else if (key == "brake")
		{
			order.brakeDelay = value;
		}
		else if (key == "coupling")
		{
			order.coupling = static_cast<int>(numberOf(value));
		}
		else if (key == "gap")
		{
			order.gap = numberOf(value);
		}
		else if (key == "pipe" || key == "mainpipe" || key == "reservoir")
		{
			numberOf(value); // throws now rather than later
			order.pressures.emplace_back(key == "pipe" ? "FillPipe" : key == "mainpipe" ? "FillMainPipe" : "FillMainReservoir", value);
		}
		else if (key == "permissive")
		{
			order.permissive = numberOf(value) != 0.0;
		}
		else
		{
			throw std::runtime_error("no such key of a vehicle: " + key);
		}
	}
	return order;
}

// 10 or 10..40/2 (from 10 s to 40 s every 2 s)
scenario::event eventOf(std::vector<std::string> const &Words, int const Line)
{
	scenario::event event;
	event.line = Line;
	std::string_view const time{Words[0]};
	auto const dots{time.find("..")};
	event.from = event.until = numberOf(time.substr(0, dots));
	if (dots != std::string_view::npos)
	{
		auto const slash{time.find('/', dots)};
		if (slash == std::string_view::npos)
		{
			throw std::runtime_error("a span of time without its step: 10..40/2");
		}
		event.until = numberOf(time.substr(dots + 2, slash - dots - 2));
		event.every = numberOf(time.substr(slash + 1));
		if (event.every <= 0.0)
		{
			throw std::runtime_error("the step of a span of time has to be above 0");
		}
	}
	if (Words.size() < 3)
	{
		throw std::runtime_error("expected: time vehicle operation arguments");
	}
	event.target = Words[1];
	if (event.target == "track" || event.target == "voltage" || event.target == "weather")
	{
		event.words.assign(Words.begin() + 2, Words.end());
	}
	else
	{
		event.operation = Words[2];
		event.words.assign(Words.begin() + 3, Words.end());
	}
	return event;
}

void readLine(scenario &Into, std::vector<std::string> const &Words, std::string const &Line, int const Number)
{
	auto const &first{Words[0]};
	auto const value = [&Words] {
		if (Words.size() < 2)
		{
			throw std::runtime_error("no value of " + Words[0]);
		}
		return numberOf(Words[1]);
	};
	std::vector<std::string> const rest{Words.begin() + 1, Words.end()};
	if (std::isdigit(static_cast<unsigned char>(first[0])) != 0)
	{
		Into.events.push_back(eventOf(Words, Number));
	}
	else if (first == "title")
	{
		Into.title = Line.substr(Line.find("title") + 6);
	}
	else if (first == "seed")
	{
		Into.seed = static_cast<unsigned>(value());
	}
	else if (first == "step")
	{
		Into.step = value();
	}
	else if (first == "iterations")
	{
		Into.iterations = static_cast<int>(value());
	}
	else if (first == "duration")
	{
		Into.duration = value();
	}
	else if (first == "every")
	{
		Into.every = std::max(1, static_cast<int>(value()));
	}
	else if (first == "attended")
	{
		Into.attended = value() != 0.0;
	}
	else if (first == "setting")
	{
		for (auto const &word : rest)
		{
			Into.settings.insert(keyOf(word));
		}
	}
	else if (first == "track" || first == "voltage" || first == "weather")
	{
		change(Into.around, first, rest);
	}
	else if (first == "vehicle")
	{
		Into.vehicles.push_back(orderOf(Words, 1, std::format("v{}", Into.vehicles.size() + 1)));
	}
	else if (first == "vehicles")
	{
		auto const count{static_cast<int>(value())};
		auto const order{orderOf(Words, 2, "wagon")};
		for (int i = 0; i < count; ++i)
		{
			Into.vehicles.push_back(order);
			Into.vehicles.back().name += std::to_string(i + 1);
		}
	}
	else if (first == "steam")
	{
		Into.about = scenario::subject::steam;
	}
	else
	{
		throw std::runtime_error("unknown word " + first);
	}
}
} // namespace

void change(surroundings &Around, std::string const &What, std::vector<std::string> const &Words)
{
	if (Words.empty())
	{
		throw std::runtime_error("no value of " + What);
	}
	if (What == "voltage")
	{
		Around.voltage = numberOf(Words[0]);
		return;
	}
	auto &track{Around.track};
	auto &weather{Around.weather};
	std::map<std::string, std::function<void(double)>, std::less<>> const keys{
	    {"track.friction", [&](double const v) { Around.trackFriction = static_cast<float>(v); }},
	    {"track.dHtrack", [&](double const v) { Around.shape.dHtrack = v; }},
	    {"track.R", [&](double const v) { Around.shape.R = v; }},
	    {"track.dHrail", [&](double const v) { Around.shape.dHrail = v; }},
	    {"track.Width", [&](double const v) { track.Width = v; }},
	    {"track.Velmax", [&](double const v) { track.Velmax = v; }},
	    {"track.QualityFlag", [&](double const v) { track.QualityFlag = static_cast<int>(v); }},
	    {"track.DamageFlag", [&](double const v) { track.DamageFlag = static_cast<int>(v); }},
	    {"track.CategoryFlag", [&](double const v) { track.CategoryFlag = static_cast<int>(v); Around.ownCategory = v == 0.0; }},
	    {"track.snow", [&](double const v) { track.snow = v; }},
	    {"track.snow_density", [&](double const v) { track.snow_density = v; }},
	    {"weather.temperature", [&](double const v) { Global.AirTemperature = static_cast<float>(v); }},
	    {"weather.factor", [&](double const v) { Global.FrictionWeatherFactor = static_cast<float>(v); }},
	    {"weather.rain", [&](double const v) { weather.rain = v; }},
	    {"weather.snow", [&](double const v) { weather.snow = v; }},
	    {"weather.wind_along", [&](double const v) { weather.wind_along = v; }},
	    {"weather.wind_across", [&](double const v) { weather.wind_across = v; }},
	    {"weather.water", [&](double const v) { Around.rails.water = static_cast<float>(v); }},
	    {"weather.dirt", [&](double const v) { Around.rails.dirt = static_cast<float>(v); }},
	    {"weather.ice", [&](double const v) { Around.rails.ice = static_cast<float>(v); }},
	    {"weather.leaves", [&](double const v) { Around.rails.leaves = static_cast<float>(v); }},
	    {"weather.since_wheels", [&](double const v) { Around.sinceWheels = v; }},
	};
	for (auto const &word : Words)
	{
		auto const [key, value]{keyOf(word)};
		auto const found{keys.find(What + "." + key)};
		if (found == keys.end())
		{
			throw std::runtime_error("no such key of " + What + ": " + key);
		}
		found->second(numberOf(value));
	}
}

void applySettings(std::map<std::string, std::string, std::less<>> const &Settings)
{
	for (auto const &[key, value] : Settings)
	{
		auto const on{value == "yes" || value == "1" || value == "on"};
		if (key == "physics.collisions")
		{
			Global.collisions = value == "old" ? global_settings::collision_model::old : value == "monitor" ? global_settings::collision_model::monitor : global_settings::collision_model::physical;
		}
		else if (key == "physics.derailment")
		{
			Global.derailment = derailment_model_of(value);
		}
		else if (key == "couplerphysics")
		{
			Global.coupler_physics = Global.coupler_physics_all = on;
		}
		else if (key == "physics.weather")
		{
			Global.physics_weather.enabled = on;
		}
		else if (key == "physics.snow")
		{
			Global.physics_snow = on;
		}
		else if (key == "physics.sleepheld")
		{
			Global.physics_sleepheld = on;
		}
		else if (key == "physics.pipewake")
		{
			Global.physics_pipewake = static_cast<float>(numberOf(value));
		}
		else if (key == "friction")
		{
			Global.fFriction = static_cast<float>(numberOf(value));
		}
		else if (key == "crashdamage")
		{
			Global.crash_damage = on;
		}
		else
		{
			throw std::runtime_error("no such setting: " + key);
		}
	}
}

scenario readScenario(std::string const &Path)
{
	std::ifstream file{Path};
	if (false == file.is_open())
	{
		throw std::runtime_error("can't read " + Path);
	}
	scenario result;
	result.around.shape.Len = 1.0;
	result.around.track.Width = 1.435;
	result.around.track.Velmax = -1.0;
	int number{0};
	for (std::string line; std::getline(file, line);)
	{
		++number;
		auto const words{wordsOf(line)};
		if (words.empty())
		{
			continue;
		}
		try
		{
			readLine(result, words, line, number);
		}
		catch (std::exception const &error)
		{
			throw std::runtime_error(std::format("{}:{}: {}", Path, number, error.what()));
		}
	}
	return result;
}
} // namespace reference
