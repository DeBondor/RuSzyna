// SPDX-License-Identifier: MPL-2.0
#pragma once
#include <string>
struct editor_settings
{
	bool orthophoto_origin(std::string const &, double &, double &) const { return false; }
};
inline editor_settings EditorSettings;
