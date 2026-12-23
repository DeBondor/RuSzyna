// SPDX-License-Identifier: MPL-2.0
#pragma once
#include <string>
enum class logtype { generic, file };
inline void WriteLog(std::string const &, logtype = logtype::generic) {}
inline void ErrorLog(std::string const &, logtype = logtype::generic) {}
