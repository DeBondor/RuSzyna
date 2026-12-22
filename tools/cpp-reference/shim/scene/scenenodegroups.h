// SPDX-License-Identifier: MPL-2.0
// Stands in for scene/scenenodegroups.h of MaSzyna: the groups of the nodes of a scenery, which the parser tells of the
// templates it opens. There is no scenery here.
#pragma once
#include "utilities/Classes.h"

namespace scene
{
struct node_groups
{
	group_handle create(bool = false) { return 0; }
	group_handle close() { return 0; }
};

inline node_groups Groups;
} // namespace scene
