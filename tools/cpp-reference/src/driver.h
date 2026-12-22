// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/drive.cpp
//
// The two things of a driver which hang on what the vehicle does, once a second: getting it ready, and minding the vigilance
// device. All they do goes through operate(), so that the list of the operations carried out has them.
#pragma once
#include <functional>
#include <string>

#include "commands.h"

namespace reference
{
class driver
{
  public:
	// carries out an operation on the vehicle and writes it down
	using act = std::function<void(world::item &Item, std::string const &Operation, std::vector<std::string> const &Arguments)>;

	// acknowledges the vigilance device and the cab signalling when they ask for it
	static void attend(world::item &Item, act const &Act);
	// a round of getting ready: the battery, the cab, the pumps of a diesel, the pantographs, the line breaker, the converter, the
	// compressor, the blowers. Item is the vehicle with the driver. returns whether the train is ready
	static bool prepare(world &World, world::item &Item, act const &Act);
	// releases every brake of the train
	static void release(world &World, world::item &Item, act const &Act);
};
} // namespace reference
