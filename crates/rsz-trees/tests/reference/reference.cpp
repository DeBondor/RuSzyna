// SPDX-License-Identifier: MPL-2.0
// Writes what the tree generator of MaSzyna makes, folded into numbers, for tests/reference.rs to compare with bit for bit.
// Built outside the repository against the C++ sources, see README.md of this crate.
//
//   reference <species|"rest">     the lines of one species, or those which belong to no species

#include <bit>
#include <cstdio>
#include <format>
#include <sstream>
#include <string>

#include "world/trees/treeclassic.h"
#include "world/trees/treeexport.h"
#include "world/trees/treehabitat.h"
#include "world/trees/treemath.h"
#include "world/trees/treepool.h"
#include "world/trees/treetexture.h"
#include "world/windgust.h"

namespace
{

// FNV-1a over 32 bit words: every bit of every number counts
struct folder
{
	std::uint64_t hash{0xcbf29ce484222325ULL};
	void word(std::uint32_t const Value)
	{
		hash ^= Value;
		hash *= 0x100000001b3ULL;
	}
	void number(int const Value)
	{
		word(static_cast<std::uint32_t>(Value));
	}
	void number(float const Value)
	{
		word(std::bit_cast<std::uint32_t>(Value));
	}
	void number(glm::vec3 const &Value)
	{
		number(Value.x);
		number(Value.y);
		number(Value.z);
	}
};

std::uint64_t hash_of(trees::skeleton const &Skeleton)
{
	folder all;
	for (auto const &point : Skeleton.nodes)
	{
		all.number(point.position);
		all.number(point.parent);
		all.number(point.radius);
		all.number(point.order);
		all.number(point.chain);
		all.number(point.bone);
		all.number(point.dead ? 1 : 0);
	}
	for (auto const &branch : Skeleton.chains)
	{
		all.number(static_cast<int>(branch.nodes.size()));
		all.number(branch.attached);
		all.number(branch.order);
		all.number(branch.bone);
	}
	for (auto const &bone : Skeleton.bones)
	{
		all.number(bone.parent);
		all.number(bone.pivot);
		all.number(bone.tip);
		all.number(bone.radius);
		all.number(bone.stiffness);
		all.number(bone.branch ? 1 : 0);
	}
	all.number(Skeleton.minimum);
	all.number(Skeleton.maximum);
	return all.hash;
}

std::uint64_t hash_of(trees::mesh_part const &Part)
{
	folder all;
	all.number(Part.two_sided ? 1 : 0);
	all.number(Part.lit_as_crown ? 1 : 0);
	for (auto const &point : Part.vertices)
	{
		all.number(point.position);
		all.number(point.normal);
		all.number(point.uv.x);
		all.number(point.uv.y);
		all.number(glm::vec3{point.tangent});
		all.number(point.tangent.w);
		all.number(static_cast<int>(point.bone));
		all.number(point.phase);
		all.number(point.flex);
		all.number(point.rank);
		all.number(point.shade);
		all.number(point.swing);
	}
	for (auto const index : Part.indices)
		all.word(index);
	return all.hash;
}

std::uint64_t hash_of(trees::image const &Image)
{
	return trees::hash_text(std::string_view{reinterpret_cast<char const *>(Image.rgb.data()), Image.rgb.size()});
}

void species_lines(std::string const &Id)
{
	auto const species{*trees::builtin_species(Id)};
	// three trees: a small one in the open, a middling one at the edge in a poor state, a tall one of the forest under a line
	struct made
	{
		std::uint32_t seed;
		float share;
		trees::form grown;
		float vitality;
		bool pollarded;
		float trim;
	};
	for (auto const &[seed, share, grown, vitality, pollarded, trim] :
	     {made{1U, 0.2f, trees::form::open, 1.f, false, 0.f}, made{2026U, 0.55f, trees::form::edge, 0.6f, false, 0.f}, made{4294967291U, 0.95f, trees::form::forest, 1.f, true, 0.8f}})
	{
		trees::instance tree;
		tree.seed = seed;
		tree.height = species.height_min + (species.height_max - species.height_min) * share;
		tree.grown = grown;
		tree.vitality = vitality;
		tree.pollarded = pollarded;
		tree.trim_height = trim * tree.height;
		auto const skeleton{trees::grow(species, tree)};
		std::printf("skeleton %s %u %zu %zu %zu %016llx\n", Id.c_str(), seed, skeleton.nodes.size(), skeleton.chains.size(), skeleton.bones.size(),
		            static_cast<unsigned long long>(hash_of(skeleton)));
		for (int level = 0; level < trees::levels; ++level)
		{
			// the whole tree, one of the pool in more detail, a bare one
			for (auto const &[name, leaves, bare, detailed] : {std::tuple{"full", 1.f, false, false}, std::tuple{"pool", 0.4f, false, true}, std::tuple{"bare", 1.f, true, false}})
			{
				auto const mesh{trees::build_mesh(skeleton, species, tree, level, leaves, bare, detailed)};
				for (auto const &part : mesh.parts)
					std::printf("mesh %s %u %d %s %d %zu %zu %016llx\n", Id.c_str(), seed, level, name, static_cast<int>(part.kind), part.vertices.size(), part.indices.size(),
					            static_cast<unsigned long long>(hash_of(part)));
			}
		}
	}
	for (auto const season : {trees::season::spring, trees::season::summer, trees::season::autumn, trees::season::winter})
	{
		for (auto const detailed : {false, true})
		{
			auto const look{trees::look_of(species, season, detailed)};
			auto const bare{look.leaves <= 0.f};
			std::printf("look %s %d %d %08x %d %d %d %d %d %d %d %d\n", Id.c_str(), static_cast<int>(season), detailed ? 1 : 0, std::bit_cast<std::uint32_t>(look.leaves), look.first.r, look.first.g,
			            look.first.b, look.last.r, look.last.g, look.last.b, look.flowers ? 1 : 0, look.fruits ? 1 : 0);
			// the text model as write_variant() writes it
			auto const variant{*trees::parse_variant(Id + "_h9_e_v2")};
			auto const tree{trees::instance_of(variant)};
			auto const skeleton{trees::grow(species, tree)};
			std::vector<trees::tree_mesh> meshes;
			for (int level = 0; level < trees::levels; ++level)
				meshes.push_back(trees::build_mesh(skeleton, species, tree, level, bare ? 1.f : 0.4f, bare, detailed));
			trees::export_settings settings;
			settings.time = season;
			settings.textured = true;
			settings.detailed = detailed;
			auto const distances{trees::variant_distances(variant.height)};
			settings.distances.assign(distances.begin(), distances.end());
			std::ostringstream text;
			trees::write_t3d(text, meshes, species, settings);
			std::printf("t3d %s %d %d %zu %016llx\n", Id.c_str(), static_cast<int>(season), detailed ? 1 : 0, text.str().size(), static_cast<unsigned long long>(trees::hash_text(text.str())));
		}
	}
	// 256 as the models have them, 60 a size which is no power of two
	for (auto const size : {256, 60})
	{
		std::printf("bark %s %d %016llx\n", Id.c_str(), size, static_cast<unsigned long long>(hash_of(trees::bark_image(species, species.bark, false, size))));
		std::printf("twig %s %d %016llx\n", Id.c_str(), size, static_cast<unsigned long long>(hash_of(trees::bark_image(species, species.leaf_autumn, true, size))));
		std::printf("normals %s %d %016llx\n", Id.c_str(), size, static_cast<unsigned long long>(hash_of(trees::BarkNormals(species, size))));
		std::printf("leaves %s %d %016llx\n", Id.c_str(), size / 2, static_cast<unsigned long long>(hash_of(trees::leaf_atlas(species, species.leaf_spring, species.leaf_autumn, size / 2))));
	}
}

void rest()
{
	for (auto const texture : {"l61_plants/drzewo1024a", "l61_plants/drzewo1024b", "l61_plants/drzewo1024c", "l61_plants/drzewo1024d", "l61_plants/drzewo1024e", "l61_plants/drzewo1024f",
	                           "l61_plants/drzewo1024g", "l61_plants/drzewo1024h", "l61_plants/drzewo1024i", "l61_plants/drzewo1024j", "l61_plants/drzewo1024k", "l61_plants/drzewo1024l",
	                           "l61_plants/drzewo1024m", "l61_plants/drzewo1024n", "l61_plants/drzewo1024o", "l61_plants/drzewo1024p", "l61_plants/drzewo1024q", "l61_plants/drzewo1024r",
	                           "l61_plants/drzewo1024s", "l61_plants/drzewo1024t", "l61_plants/drzewo1024u", "l61_plants/drzewo1024v", "l61_plants/drzewo1024w", "l61_plants/drzewo1024x",
	                           "l61_plants/drzewo1024y", "l61_plants/drzewo5", "l61_plants/drzewo512a", "l61_plants/drzewo512b", "l61_plants/drzewo512c", "l61_plants/drzewo512d",
	                           "l61_plants/drzewo512e", "l61_plants/drzewo512f", "l61_plants/drzewo512g", "l61_plants/drzewo512h", "l61_plants/drzewo512i", "l61_plants/drzewo512j",
	                           "l61_plants/drzewo512k", "l61_plants/drzewo512l", "l61_plants/drzewo512m", "l61_plants/drzewo512n", "l61_plants/drzewo512o", "l61_plants/drzewo512p",
	                           "l61_plants/drzewo512q", "l61_plants/drzewo512r", "l61_plants/krzak3", "l61_plants/krzak4", "l61_plants/krzak512a", "l61_plants/krzak512b", "l61_plants/sosna4",
	                           "l61_plants/sosna5", "l61_plants/sosna7", "l61_plants/sosna8", "plants/krzak1", "plants/krzak_1", "plants/rozi_krzew_1", "plants/rozi_krzew_11", "plants/rozi_krzew_3",
	                           "plants/rozi_krzew_4", "plants/rozi_krzew_5", "plants/rozi_krzew_6", "plants/rozi_krzew_7", "plants/rozi_krzew_9", "plants/tree2", "plants/tree4", "zima/plants/buk1",
	                           "zima/plants/dab1", "zima/plants/drzewo1", "zima/plants/drzewo5", "zima/plants/drzewo_2", "zima/plants/drzewo_9", "zima/plants/jesion1", "zima/plants/krzaczekleszcz1",
	                           "trees/pine_m_01", "trees/rose_s_01", "trees/spruce_s_01", "l61_plants/drzewo512dead1", "l61_plants/drzewo512dead2", "drzewa-las2_v2", "plants/trava3", "plants/nawloc",
	                           "rzepak", "moje/jodla.dds", "moje/Brzoza7", "moje\\dab.x", "a/buk", "a/jesion", "a/klon", "a/lipa", "a/topola", "a/wierzba", "a/olsza", "a/grab", "a/birch9",
	                           "moje/krzaczek7", "moje/bush1", "moje/krzew.v2/x", "moje/drzewko1", "moje/drzewko2", "moje/drzewko3", "trees/tree_m_01", "trees/sign_01", "tree.v1/trawa"})
	{
		std::vector<std::string> const parameters{texture, "120.5", "3.0", "-40.25", "330.5", "14.5", "4"};
		auto const node{trees::classic_tree_node("Scenery/TreeSmall.inc", parameters, trees::pool_settings{})};
		std::printf("classic %s %s\n", texture, node.value_or("none").c_str());
	}
	std::printf("mixes %016llx\n", static_cast<unsigned long long>(trees::hash_text(trees::mixes::defaults().write())));
	auto const mixes{trees::mixes::defaults()};
	for (std::size_t kind = 0; kind < trees::settings_count; ++kind)
	{
		std::string all;
		for (std::uint32_t seed = 0; seed < 500; ++seed)
			all += trees::choose_from(static_cast<trees::setting>(kind), mixes, 1.f + static_cast<float>(seed % 23), seed * 7919U) + "\n";
		std::printf("choose %zu %016llx\n", kind, static_cast<unsigned long long>(trees::hash_text(all)));
	}
	{
		std::string all;
		trees::context place;
		place.forest.kind = trees::cover::forest;
		place.forest.species = "buk_zwyczajny";
		place.forest.habitat = "BMśw";
		for (std::uint32_t seed = 0; seed < 500; ++seed)
			all += trees::choose(place, mixes, seed) + "\n";
		std::printf("dominant %016llx\n", static_cast<unsigned long long>(trees::hash_text(all)));
	}
	{
		folder all;
		for (int step = 0; step < 600; ++step)
			all.number(trees::class_height(0.1f * static_cast<float>(step), trees::pool_settings{}));
		std::printf("classes %016llx\n", static_cast<unsigned long long>(all.hash));
	}
	{
		folder all;
		for (std::uint32_t seed = 0; seed < 2000; ++seed)
		{
			auto const placed{trees::place("dab_szypulkowy", 1.f + 0.02f * static_cast<float>(seed), trees::form::edge, seed * 2654435761U, trees::pool_settings{})};
			all.number(placed.model.height);
			all.number(placed.model.index);
			all.number(placed.scale);
			all.number(placed.yaw);
		}
		std::printf("places %016llx\n", static_cast<unsigned long long>(all.hash));
	}
	// the sums of the wind, which go through the sine of the library: as numbers, compared within a tolerance
	for (int step = 0; step < 40; ++step)
	{
		auto const t{static_cast<float>(step)};
		glm::vec4 const userdata{0.02f * t, 0.05f, 0.025f * t, 2.f + trees::BranchSway(0.013f * t, step)};
		auto const shift{trees::sway_shift(userdata, glm::vec3{0.6f * t, 0.f, 7.f - 0.4f * t}, 15.7f * t, glm::vec2{13.7f * t - 60.f, 9.1f * t}, step % 3 == 0 ? -1.f : 0.02f * t)};
		std::printf("sway %d %.6f %.6f %.6f %.6f %.6f %.6f\n", step, userdata.w, shift.x, shift.y, shift.z, trees::sway_reach(userdata), wind::Gust(glm::vec2{4.03f * t, -7.9f * t}));
	}
}

} // namespace

int main(int const Count, char const *const *const Arguments)
{
	if (Count == 2 && std::string_view{Arguments[1]} != "rest")
		species_lines(Arguments[1]);
	else if (Count == 2)
		rest();
	else
		for (auto const &id : trees::builtin_species())
			std::printf("%s\n", id.c_str());
	return 0;
}
