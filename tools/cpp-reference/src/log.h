// SPDX-License-Identifier: MPL-2.0
// Where the lines logged by the sources of MaSzyna go.
#pragma once
#include <string>
#include <vector>

namespace reference
{
enum class log_level
{
	none,
	errors,
	all
};
extern log_level Verbosity; // what goes to the standard error output
extern std::vector<std::string> *Captured; // when set, takes every line too
} // namespace reference
