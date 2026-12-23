// SPDX-License-Identifier: MPL-2.0
// Stands in for stdafx.h of MaSzyna: the standard library, GLM, and the one structure of Windows the clock is kept in.
#pragma once
#define _USE_MATH_DEFINES
#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdlib>
#include <filesystem>
#include <format>
#include <fstream>
#include <functional>
#include <future>
#include <iomanip>
#include <iostream>
#include <limits>
#include <locale>
#include <map>
#include <memory>
#include <numbers>
#include <numeric>
#include <optional>
#include <random>
#include <ranges>
#include <set>
#include <span>
#include <sstream>
#include <string>
#include <thread>
#include <utility>
#include <vector>

#include "utilities/glmconfig.h"
#include <glm/glm.hpp>
#include <glm/gtc/constants.hpp>
#include <glm/gtc/matrix_transform.hpp>
#include <glm/gtc/type_ptr.hpp>

struct SYSTEMTIME
{
	std::uint16_t wYear{}, wMonth{}, wDayOfWeek{}, wDay{}, wHour{}, wMinute{}, wSecond{}, wMilliseconds{};
};
