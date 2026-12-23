// SPDX-License-Identifier: MPL-2.0
// The few functions of utilities/utilities.h the weather uses, with the generator of rsz_core::Rng behind Random().
#pragma once
#include "stdafx.h"

struct SplitMix
{
	std::uint64_t state{0};
	std::uint64_t next()
	{
		state += 0x9e3779b97f4a7c15ull;
		auto z{state};
		z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ull;
		z = (z ^ (z >> 27)) * 0x94d049bb133111ebull;
		return z ^ (z >> 31);
	}
	double unit() { return static_cast<double>(next() >> 11) / 9007199254740992.0; }
};
// the generator Random() draws from now
extern SplitMix *Draws;

inline double Random(double Min, double Max)
{
	if (Max < Min)
		std::swap(Min, Max);
	return Min + (Max - Min) * Draws->unit();
}
inline double Random() { return Draws->unit(); }
inline double Random(double const Max) { return Random(0.0, Max); }

template <typename T> T clamp_circular(T Value, T const Range = T(360))
{
	if constexpr (std::is_floating_point_v<T>)
		Value = std::fmod(Value, Range);
	else
		Value %= Range;
	if (Value < T(0))
		Value += Range;
	return Value;
}
template <typename T> T sq(T Value) { return Value * Value; }
inline std::string FileOnDisk(std::string const &Name) { return Name; }
