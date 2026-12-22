// SPDX-License-Identifier: MPL-2.0
#pragma once
#include <string>

#include "scenario.h"
#include "trace.h"

namespace reference
{
struct run_options
{
	std::string installation;
	std::string output; // without the extension: .csv and .ops.csv are added
	int every{0}; // 0: as the scenario says
	int iterations{0};
};
// runs the scenario, writes its CSV and tells on the standard output what came of it
void run(scenario const &Scenario, patterns const &Wanted, run_options const &Options);
void runSteam(scenario const &Scenario, patterns const &Wanted, run_options const &Options);
} // namespace reference
