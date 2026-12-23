// SPDX-License-Identifier: MPL-2.0
// The world is flat.
#pragma once
#include "stdafx.h"
namespace world_geometry
{
struct SceneryGeoreference
{
};
inline double height_above_body(glm::dvec3 const &Point) { return Point.y; }
inline glm::dvec3 plan_world_point(glm::dvec3 const &Point) { return Point; }
} // namespace world_geometry
