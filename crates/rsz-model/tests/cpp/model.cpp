// SPDX-License-Identifier: MPL-2.0
// Reads and writes .ng3d files with the code of MaSzyna itself, for tests/eu07m/reference.rs. Built by build.sh.
//
//   model rewrite <file> <prefix> [store]   writes the model again as <prefix>.0 to .3, packed in four ways
//   model share <file> <model> <store>      puts the geometry which can be shared in a store
//   model judge <list of files>             a line for each file of the list: "ok", or why it is refused
//   model move <file> <clip> <time> <out>   the vertices with skins at a time of a clip: position, normal and tangent as floats
#include "stdafx.h"

#include "model/clip.h"
#include "model/eu07m/eu07m_build.h"
#include "model/eu07m/eu07m_io.h"
#include "model/eu07m/eu07m_store.h"
#include "model/skinning.h"
#include "utilities/Logs.h"

void WriteLog(const char *, logtype const, bool) {}
void WriteLog(const std::string &, logtype const) {}
void ErrorLog(const std::string &, logtype const) {}

namespace {

std::vector<std::byte> bytes_of(std::string const &Path) {
	std::ifstream file{Path, std::ios::binary};
	std::string const text{std::istreambuf_iterator<char>{file}, {}};
	auto const bytes{std::as_bytes(std::span{text})};
	return {bytes.begin(), bytes.end()};
}

void put(std::string const &Path, std::span<std::byte const> const Data) {
	std::ofstream{Path, std::ios::binary}.write(reinterpret_cast<char const *>(Data.data()), static_cast<std::streamsize>(Data.size()));
}

eu07m::model model_of(std::string const &Path, std::string const &Store = {}) {
	eu07m::read_options options;
	options.verify_hash = true;
	if (false == Store.empty()) {
		auto store{std::make_shared<eu07m::geometry_store>()};
		if (std::string error; false == store->open(bytes_of(Store), error))
			throw std::runtime_error(Store + ": " + error);
		options.blocks = eu07m::store_source(store);
	}
	eu07m::model model;
	if (auto const result{eu07m::read(bytes_of(Path), model, options)}; false == result.ok)
		throw std::runtime_error(Path + ": " + result.error);
	return model;
}

void rewrite(std::string const &Path, std::string const &Prefix, std::string const &Store) {
	auto const model{model_of(Path, Store)};
	std::array<eu07m::write_options, 4> const ways{{{false, 9, false, false}, {}, {true, 9, true, true}, {true, 9, false, false}}};
	for (std::size_t way = 0; way < ways.size(); ++way)
		put(Prefix + "." + std::to_string(way), eu07m::write(model, ways[way]));
}

void share(std::string const &Path, std::string const &Output, std::string const &Store) {
	auto model{model_of(Path)};
	std::vector<std::vector<std::byte>> blocks;
	for (std::uint32_t idx = 0; idx < model.primitives.size(); ++idx) {
		if (false == eu07m::shareable(model, idx))
			continue;
		auto const &primitive{model.primitives[idx]};
		auto const &block{blocks.emplace_back(eu07m::make_block(model, primitive))};
		eu07m::block_header header;
		std::memcpy(&header, block.data(), sizeof(header));
		model.geometry_references.push_back({idx, 0, eu07m::block_hash(block), header.vertex_count, header.index_count});
	}
	put(Store, eu07m::write_store(blocks));
	put(Output, eu07m::write(model));
}

void judge(std::string const &List) {
	std::ifstream list{List};
	for (std::string path; std::getline(list, path);) {
		eu07m::model model;
		eu07m::read_options options;
		auto const result{eu07m::read(bytes_of(path), model, options)};
		std::cout << (result.ok ? "ok" : result.error.substr(0, result.error.find('\n'))) << "\n";
	}
}

// the clip as model/eu07m/eu07m_load.cpp makes it, whose file needs the rest of the game
animation::clip clip_of(eu07m::model const &Model, eu07m::clip_record const &Record) {
	animation::clip clip;
	clip.duration = Record.duration;
	clip.loop = (Record.flags & eu07m::clip_flags::loop) != 0;
	for (auto const &record : std::span{Model.clip_tracks}.subspan(Record.track_first, Record.track_count)) {
		animation::track track;
		track.target = static_cast<animation::part>(record.path);
		track.interpolation = static_cast<animation::curve>(record.interpolation);
		for (std::uint32_t key = 0; key < record.key_count; ++key)
			track.times.push_back(Model.key_times[record.time_first + key]);
		auto const cubic{record.interpolation == eu07m::track_interpolation::cubic};
		for (std::uint32_t key = 0; key < record.key_count * (cubic ? 3u : 1u); ++key) {
			if (record.path == eu07m::track_path::rotation) {
				auto const value{eu07m::decode_rotation(Model.key_rotations[record.value_first + key])};
				track.rotations.emplace_back(value[3], value[0], value[1], value[2]);
			}
			else {
				auto const &value{Model.key_vectors[record.value_first + key]};
				track.vectors.emplace_back(value[0], value[1], value[2]);
			}
		}
		auto const index{static_cast<int>(clip.tracks.size())};
		clip.tracks.push_back(track);
		auto found{std::ranges::find(clip.nodes, static_cast<int>(record.node), &animation::node_tracks::node)};
		if (found == clip.nodes.end()) {
			auto const &node{Model.nodes[record.node]};
			animation::node_tracks entry;
			entry.node = static_cast<int>(record.node);
			entry.rest_translation = {node.translation[0], node.translation[1], node.translation[2]};
			entry.rest_rotation = glm::quat{node.rotation[3], node.rotation[0], node.rotation[1], node.rotation[2]};
			entry.rest_scale = {node.scale[0], node.scale[1], node.scale[2]};
			found = clip.nodes.insert(clip.nodes.end(), entry);
		}
		(track.target == animation::part::translation ? found->translation : track.target == animation::part::rotation ? found->rotation : found->scale) = index;
	}
	return clip;
}

void move(std::string const &Path, std::size_t const Clip, double const Time, std::string const &Output) {
	auto const model{model_of(Path)};
	auto const clip{clip_of(model, model.clips.at(Clip))};
	auto const time{animation::clip_time(clip, Time)};
	std::vector<glm::mat4> transforms;
	for (std::uint32_t idx = 0; idx < model.nodes.size(); ++idx) {
		auto local{eu07m::local_transform(model, idx)};
		if (auto const found{std::ranges::find(clip.nodes, static_cast<int>(idx), &animation::node_tracks::node)}; found != clip.nodes.end())
			local = animation::local_transform(clip, *found, time);
		auto const parent{model.nodes[idx].parent};
		transforms.push_back(parent >= 0 ? transforms[parent] * local : local);
	}
	std::vector<float> output;
	for (auto const &primitive : model.primitives) {
		if (primitive.skin < 0)
			continue;
		auto const &skin{model.skins[primitive.skin]};
		std::vector<glm::mat4> joints;
		std::vector<glm::mat4> binds;
		for (std::uint32_t idx = 0; idx < skin.joint_count; ++idx) {
			auto const &joint{model.skin_joints[skin.joint_first + idx]};
			joints.push_back(transforms[joint.node]);
			glm::mat4 bind{1.f};
			for (int row = 0; row < 3; ++row)
				for (int column = 0; column < 4; ++column)
					bind[column][row] = joint.inverse_bind[row * 4 + column];
			binds.push_back(bind);
		}
		auto const palette{skinning::palette(transforms[primitive.node], joints, binds)};
		std::vector<gfx::basic_vertex> rest;
		std::vector<skinning::vertex_weights> weights;
		for (std::uint32_t idx = primitive.base_vertex; idx < primitive.base_vertex + primitive.vertex_count; ++idx) {
			auto const frame{eu07m::decode_qtangent(model.vertex_attributes[idx].qtangent)};
			gfx::basic_vertex vertex;
			vertex.position = {model.positions[idx][0], model.positions[idx][1], model.positions[idx][2]};
			vertex.normal = {frame.normal[0], frame.normal[1], frame.normal[2]};
			vertex.tangent = {frame.tangent[0], frame.tangent[1], frame.tangent[2], frame.tangent[3]};
			rest.push_back(vertex);
			auto const &weight{model.weights[idx]};
			weights.push_back(skinning::unpack(std::array<std::uint16_t, 4>{weight.joints[0], weight.joints[1], weight.joints[2], weight.joints[3]}, weight.weights));
		}
		auto moved{rest};
		skinning::skin_vertices(rest, weights, palette, moved);
		for (auto const &vertex : moved)
			for (auto const value : {vertex.position.x, vertex.position.y, vertex.position.z, vertex.normal.x, vertex.normal.y, vertex.normal.z, vertex.tangent.x, vertex.tangent.y, vertex.tangent.z, vertex.tangent.w})
				output.push_back(value);
	}
	put(Output, std::as_bytes(std::span{output}));
}

} // namespace

int main(int Count, char **Arguments) {
	std::vector<std::string> const words{Arguments, Arguments + Count};
	try {
		if (Count >= 4 && words[1] == "rewrite")
			rewrite(words[2], words[3], Count > 4 ? words[4] : std::string{});
		else if (Count == 5 && words[1] == "share")
			share(words[2], words[3], words[4]);
		else if (Count == 3 && words[1] == "judge")
			judge(words[2]);
		else if (Count == 6 && words[1] == "move")
			move(words[2], std::stoul(words[3]), std::stod(words[4]), words[5]);
		else
			throw std::runtime_error("unknown command");
	}
	catch (std::exception const &error) {
		std::cerr << error.what() << "\n";
		return 1;
	}
	return 0;
}
