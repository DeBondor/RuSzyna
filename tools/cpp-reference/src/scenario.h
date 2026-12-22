// SPDX-License-Identifier: MPL-2.0
// A scenario read from its text (the format is in README.md).
#pragma once
#include <map>
#include <string>
#include <vector>

#include "world.h"

namespace reference
{
struct scenario
{
	struct event
	{
		double from{0.0}; // [s]
		double until{0.0};
		double every{0.0}; // 0: once
		std::string target; // the name of a vehicle, *, or `track`, `voltage`, `weather`
		std::string operation;
		std::vector<std::string> words;
		int line{0};
	};
	enum class subject
	{
		vehicles,
		steam // the locomotive of physics/steam, which no vehicle of the game uses yet
	};

	std::string title;
	subject about{subject::vehicles};
	unsigned seed{1};
	double step{0.01}; // [s]
	int iterations{2}; // steps in a frame
	double duration{60.0}; // [s]
	int every{5}; // frames between the rows
	bool attended{true}; // the vigilance device is acknowledged
	std::map<std::string, std::string, std::less<>> settings;
	std::map<std::string, std::string, std::less<>> parameters; // of the steam locomotive: train mass and the like
	std::vector<vehicle_order> vehicles;
	surroundings around;
	std::vector<event> events;
};

// throws std::runtime_error with the number of the line
scenario readScenario(std::string const &Path);
// `track`, `voltage` and `weather` with their key=value words
void change(surroundings &Around, std::string const &What, std::vector<std::string> const &Words);
// the settings of eu07.ini which the physics reads
void applySettings(std::map<std::string, std::string, std::less<>> const &Settings);
} // namespace reference
