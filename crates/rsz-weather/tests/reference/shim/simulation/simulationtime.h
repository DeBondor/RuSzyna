// SPDX-License-Identifier: MPL-2.0
// The clock of the simulation, set from outside.
#pragma once
#include "stdafx.h"
struct scenario_time
{
	SYSTEMTIME time;
	double bias{-1.0};
	int yearday{1};
	SYSTEMTIME &data() { return time; }
	SYSTEMTIME const &data() const { return time; }
	int year_day() const { return yearday; }
	double zone_bias() const { return bias; }
	// days since 1970, seconds since midnight, hours ahead of the universal time
	void set(long long Days, double Seconds, double Zone);
};
namespace simulation
{
extern scenario_time Time;
}
