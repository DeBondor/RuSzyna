// SPDX-License-Identifier: MPL-2.0
// Stands in for scene/scenelayers.h of MaSzyna: the files of a scenery as the layers of the editor. There is no scenery here,
// and the parsers of the definitions of vehicles never have cParser::sceneryLayers set.
#pragma once
#include <string>
#include "utilities/Classes.h"
#include "utilities/Globals.h"

namespace scene
{
struct source_span
{
	std::ptrdiff_t begin{-1};
	std::ptrdiff_t end{-1};
};

struct include_site
{
	source_span span;
	bool parameters{false};
	bool fixed{false};
};

struct basic_layer
{
	bool binary{false};
};

struct layer_table
{
	layer_handle open(std::string const &, include_site const &) { return 0; }
	void close() {}
	basic_layer &layer(layer_handle) { return m_layer; }
	void template_used(std::string const &) {}
	instance_handle instance() const { return 0; }
	void instance_begin(std::string const &, source_span const &) {}
	void instance_end() {}

  private:
	basic_layer m_layer;
};

inline layer_table Layers;
} // namespace scene
