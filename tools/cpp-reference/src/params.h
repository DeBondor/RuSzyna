// SPDX-License-Identifier: MPL-2.0
// Every value of a vehicle as key=value, for comparing the parser of .fiz files.
#pragma once
#include <string>
#include <vector>

#include "trace.h"

namespace reference
{
struct params_options
{
	std::string installation;
	std::string output; // a folder: a file for each definition and index.csv; empty: the standard output
	bool setUp{false}; // after CheckLocomotiveParameters() and the rest of the setting up, not right after LoadFIZ()
	bool changed{false}; // only the values which differ from those of a vehicle nothing was read for
	int part{0}; // of parts: every parts-th definition from part, to work on several processors
	int parts{1};
};
// Definitions: paths below dynamic/, without .fiz; none: all there are
void params(std::vector<std::string> Definitions, patterns const &Wanted, params_options const &Options);
} // namespace reference
