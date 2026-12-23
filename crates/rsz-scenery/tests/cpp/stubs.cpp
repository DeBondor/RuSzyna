// SPDX-License-Identifier: MPL-2.0
// The parts of MaSzyna the packages touch and which do little for them.
#include "stdafx.h"

#include "utilities/Globals.h"
#include "utilities/Logs.h"

std::atomic<global_settings *> global_settings_detail::instance{nullptr};

global_settings &global_settings_detail::make() {
	static global_settings settings;
	instance.store(&settings, std::memory_order_release);
	return settings;
}

void WriteLog(const char *str, logtype const, bool const) { std::fprintf(stderr, "%s\n", str); }
void WriteLog(std::string const &str, logtype const) { std::fprintf(stderr, "%s\n", str.c_str()); }
void ErrorLog(std::string const &str, logtype const) { std::fprintf(stderr, "error: %s\n", str.c_str()); }
