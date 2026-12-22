// SPDX-License-Identifier: MPL-2.0
// Stands in for vehicle/DynObj.h of MaSzyna: of the vehicle in the scenery the physics reads one member, the physics of the
// vehicle next to it (neighbour_data::vehicle).
#pragma once
#include "utilities/Classes.h"

class TDynamicObject
{
  public:
	physics::Vehicle *physics{nullptr};
};
