// SPDX-License-Identifier: MPL-2.0
// What the sources of MaSzyna link against and the physics has no use of, or a use so small that it is written here.

#include "stdafx.h"
#include "utilities/Globals.h"
#include "utilities/Logs.h"
#include "utilities/Timer.h"
#include "log.h"

// the settings, with the defaults of the game: as before it reads eu07.ini
std::atomic<global_settings *> global_settings_detail::instance{nullptr};

global_settings &global_settings_detail::make()
{
	static global_settings settings;
	instance.store(&settings, std::memory_order_release);
	return settings;
}

namespace Timer
{
subsystem_stopwatches subsystem;
}

namespace reference
{
log_level Verbosity{log_level::errors};
std::vector<std::string> *Captured{nullptr};
} // namespace reference

namespace
{
void write_line(std::string_view const Text, bool const Error)
{
	using enum reference::log_level;
	if (reference::Captured != nullptr)
		reference::Captured->emplace_back((Error ? "error: " : "") + std::string{Text});
	if (reference::Verbosity == all || (Error && reference::Verbosity == errors))
		std::cerr << (Error ? "error: " : "") << Text << "\n";
}
} // namespace

void WriteLog(const char *str, logtype const, bool const isError)
{
	if (str != nullptr)
		write_line(str, isError);
}

void WriteLog(const std::string &str, logtype const)
{
	write_line(str, false);
}

void ErrorLog(const std::string &str, logtype const)
{
	write_line(str, true);
}
