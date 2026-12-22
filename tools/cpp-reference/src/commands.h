// SPDX-License-Identifier: MPL-2.0
// The operations of a scenario: those of physics::Vehicle, by their names in the C++.
#pragma once
#include <string>
#include <string_view>
#include <vector>

#include "world.h"

namespace reference
{
// the words after the name of the operation
struct arguments
{
	std::vector<std::string> words;

	bool has(std::size_t const Index) const { return Index < words.size(); }
	std::string const &word(std::size_t Index) const;
	double number(std::size_t Index) const;
	int integer(std::size_t Index) const { return static_cast<int>(number(Index)); }
	bool state(std::size_t Index) const; // on, off, 1, 0
	VehicleEnd end(std::size_t Index) const; // front, rear
	range_t range(std::size_t Index) const; // consist when there is none
};

// a number, on/off, or a name the physics gives a number: bh_RP (a position of the driver's valve, by the type of the valve),
// bdelay_G, the bits of a coupling
double numberOf(std::string_view Word, physics::Vehicle const *Physics = nullptr);

// carries the operation out; returns what it returned, "" for one which returns nothing. throws std::runtime_error for one
// there isn't
std::string operate(world &World, world::item &Item, std::string const &Operation, arguments const &Arguments);
// the names of all the operations with their arguments
std::vector<std::string> operations();
} // namespace reference
