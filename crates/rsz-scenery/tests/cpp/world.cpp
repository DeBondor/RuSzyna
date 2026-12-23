// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_source.cpp, simulation/simulationstateserializer.cpp
// The packages of MaSzyna by its own code, for tests/world/reference.rs. Run in a folder which has a folder scenery/:
//   world pack <scenario> <text|binary>   reads the scenario from its files and writes what a load with world.source=write does
//   world read <scenario>                 reads it as with world.source.read and says what came of it
//   world texts <list>                    the texts of the packages of the list, each after its name and its size
//   world judge <list>                    reads each file of the list and says whether it can be, and a hash of what is in it
#include "stdafx.h"

#include <bit>
#include <format>
#include <fcntl.h>
#include <io.h>
#include <set>
#include <stack>

#include "utilities/Globals.h"
#include "utilities/parser.h"
#include "utilities/parsertape.h"
#include "utilities/utilities.h"
#include "world/scenarioindex.h"
#include "world/worldsource.h"
#include "world/worldsourcebinary.h"
#include "world/worldsourceprefab.h"

namespace {

std::string const root{"scenery/"};

[[noreturn]] void fail(std::string const &what) {
	std::fprintf(stderr, "%s\n", what.c_str());
	std::exit(1);
}

bool read_file(std::string const &name, std::string &bytes) {
	std::ifstream file{name, std::ios_base::binary};
	if (false == file.is_open())
		return false;
	bytes.assign(std::istreambuf_iterator<char>{file}, std::istreambuf_iterator<char>{});
	return true;
}

std::vector<std::string> list(std::string const &name) {
	std::ifstream file{name};
	std::vector<std::string> lines;
	for (std::string line; std::getline(file, line);)
		lines.push_back(line);
	return lines;
}

struct transformations {
	std::stack<glm::dvec3> offset;
	std::stack<glm::vec3> scale;
	glm::vec3 rotation{0.0f};
	std::set<std::string> terrain; // the terrain files so far, each is read once

	world_logic_cache::context context() const {
		world_logic_cache::context result;
		if ((result.has_offset = false == offset.empty())) {
			result.offset_x = offset.top().x;
			result.offset_y = offset.top().y;
			result.offset_z = offset.top().z;
		}
		if ((result.has_scale = false == scale.empty())) {
			result.scale_x = scale.top().x;
			result.scale_y = scale.top().y;
			result.scale_z = scale.top().z;
		}
		result.rotation_x = rotation.x;
		result.rotation_y = rotation.y;
		result.rotation_z = rotation.z;
		return result;
	}
};

// what the loader does with the statements, as much as matters to packages: the transformations hold, a few are a word or the head of
// a trainset, triangles are read vertex by vertex, and the others end at a word which begins with "end"
struct reading {
	std::vector<std::string> transcript;
	world_logic_cache::statement_table table;
	std::vector<world_source::statement_surroundings> surroundings;
};

world_source::statement_surroundings read_statement(cParser &input, std::string const &keyword, transformations &location, std::vector<std::string> &transcript) {
	if (keyword == "origin") {
		glm::dvec3 offset;
		input.getTokens(3);
		input >> offset.x >> offset.y >> offset.z;
		location.offset.emplace(offset + (location.offset.empty() ? glm::dvec3{} : location.offset.top()));
		return {};
	}
	if (keyword == "scale") {
		glm::vec3 factor;
		input.getTokens(3);
		input >> factor.x >> factor.y >> factor.z;
		location.scale.emplace(factor * (location.scale.empty() ? glm::vec3{1.0f} : location.scale.top()));
		return {};
	}
	if (keyword == "rotate") {
		input.getTokens(3);
		input >> location.rotation.x >> location.rotation.y >> location.rotation.z;
		return {};
	}
	if (keyword == "endorigin" || keyword == "endscale") {
		// some sceneries close what they never opened
		if (keyword == "endorigin" && false == location.offset.empty())
			location.offset.pop();
		if (keyword == "endscale" && false == location.scale.empty())
			location.scale.pop();
		return {};
	}
	std::string line{keyword};
	std::vector<std::string> tokens;
	auto const whole{keyword == "firstinit" || keyword == "endtrainset"};
	auto const head{keyword == "trainset"};
	auto const take{[&]() -> std::string {
		auto const token{input.getToken<std::string>()};
		if (false == token.empty()) {
			line += " " + token;
			tokens.push_back(token);
		}
		return token;
	}};
	while (false == whole && (false == head || tokens.size() < 4)) {
		auto token{take()};
		if (token.empty() || token.starts_with("end"))
			break;
		if (keyword != "node" || tokens.size() != 4 || false == token.starts_with("triangle"))
			continue;
		// as shape_node::import_from() does: eight words for a vertex, whatever they are, and one after it. some sceneries have nodes
		// with too few words or without their end, which take the nodes after them along
		if (token = take(); token == "material") {
			while (false == token.empty() && token != "endmaterial")
				token = take();
			take();
		}
		do {
			for (int word{0}; word < 8; ++word)
				take();
			token = take();
		} while (false == token.empty() && token != "endtri");
		break;
	}
	auto const context{location.context()};
	transcript.push_back(std::format("{} | {} {} {} | {} {} {} | {} {} {}", line, context.offset_x, context.offset_y, context.offset_z, context.scale_x, context.scale_y,
	                                 context.scale_z, context.rotation_x, context.rotation_y, context.rotation_z));
	if (keyword == "terrain") {
		// as include_terrain_file() of the loader does for a text
		std::string includes;
		for (auto file : tokens) {
			if (false == file.ends_with(".txtf") && false == file.ends_with(".btf"))
				continue;
			std::ranges::replace(file, '\\', '/');
			file.erase(file.rfind('.'));
			if (location.terrain.insert(file).second)
				includes += "include \"" + std::string{root} + file + ".txtf\" end ";
		}
		if (false == includes.empty())
			input.injectString(includes);
	}
	// a model without a name goes to the surroundings
	world_source::statement_surroundings result;
	if (keyword == "node" && tokens.size() >= 7 && tokens[2] == "none" && tokens[3] == "model") {
		result.part = world_source::surroundings_part::instance;
		result.tile = world_source::surroundings_tile(std::strtod(tokens[4].c_str(), nullptr) + context.offset_x, std::strtod(tokens[6].c_str(), nullptr) + context.offset_z);
	}
	return result;
}

reading read_scenery(cParser &input, parser_tape::writer const *tape, transformations &location) {
	reading result;
	auto start{tape != nullptr ? tape->position() : 0};
	auto state{tape != nullptr ? tape->last_state() : parser_tape::state{}};
	std::size_t nodes{0};
	for (auto keyword{input.getToken<std::string>()}; false == keyword.empty(); keyword = input.getToken<std::string>()) {
		auto const context{location.context()};
		auto const before{result.transcript.size()};
		auto const made{read_statement(input, keyword, location, result.transcript)};
		if (tape == nullptr)
			continue;
		result.surroundings.push_back(made);
		// packing needs only to know that there was a statement, and a terrain has gigabytes of them
		if (result.transcript.size() > before)
			std::string{}.swap(result.transcript.back());
		world_logic_cache::statement item;
		item.offset = start;
		item.start = state;
		// regions one after the other, so that the order of the runs matters
		if (result.transcript.size() > before)
			item.region = 7 + 2 * (nodes++ % 3);
		item.context = result.table.context_index(context);
		result.table.statements.push_back(item);
		start = tape->position();
		state = tape->last_state();
	}
	return result;
}

std::optional<std::uint64_t> make_definition(std::string const &file) {
	std::string bytes;
	auto name{file};
	std::ranges::replace(name, '\\', '/');
	world_source_prefab::Definition definition;
	if (false == read_file(root + name, bytes) || false == world_source_prefab::MakeDefinition(std::move(bytes), &world_source_prefab::Made, definition).empty())
		return std::nullopt;
	auto const hash{world_source_prefab::Name(definition)};
	world_source::write_counts counts;
	if (auto const failure{world_source::StorePacked(world_source_prefab::StoreName(root, hash), world_source_prefab::Pack(definition), counts)}; false == failure.empty())
		fail(failure);
	return hash;
}

void pack(std::string const &scenario, bool const binary) {
	parser_tape::writer tape;
	reading recorded;
	{
		cParser input{scenario, cParser::buffer_FILE, root, true};
		input.startRecording(tape);
		transformations location;
		recorded = read_scenery(input, &tape, location);
	}
	auto const files{tape.files()};
	auto const bytes{tape.finish()};
	world_source_prefab::MakeDefinitions(binary ? &make_definition : nullptr);
	world_source::split_result result;
	if (auto const failure{world_source::split(bytes, files, recorded.table, read_file, result, recorded.surroundings)}; false == failure.empty())
		fail(failure);
	for (auto const &[file, reason] : result.skipped)
		std::printf("skipped %s: %s\n", file.c_str(), reason.c_str());
	std::vector<std::string> held;
	std::vector<world_source::stored_run> runs;
	world_source::write_counts counts;
	for (auto &package : result.packages) {
		package.stamps = world_logic_cache::stamp_files(package.files);
		package.source = world_logic_cache::source_hash(package.files, package.stamps, world_source::MapSettings());
		package.binary = binary;
		auto const folder{world_source::PackageFolder(root, package)};
		if (auto const failure{world_source::write(folder, package)}; false == failure.empty())
			fail(failure);
		std::printf("package %s\n", folder.c_str());
		runs.emplace_back(folder.substr(root.size()), package.stands_for);
		for (auto const &file : package.files)
			held.push_back(file.substr(root.size()));
	}
	auto stored{held};
	for (auto const &file : result.readAsFiles) {
		std::string content;
		if (false == read_file(file, content))
			continue;
		auto const name{file.substr(root.size())};
		if (auto const failure{world_source::StoreFile(world_source::StoredFileName(root, file), name, content, counts)}; false == failure.empty())
			fail(failure);
		stored.push_back(name);
	}
	std::ranges::sort(stored);
	stored.erase(std::ranges::unique(stored).begin(), stored.end());
	std::string content;
	if (false == read_file(root + scenario, content))
		fail("no scenario");
	if (auto const failure{world_source::StoreScenario(world_source::StoredFileName(root, root + scenario), scenario, content, runs, counts)}; false == failure.empty())
		fail(failure);
	scenario_index::Index index;
	auto const reader{[](std::string const &name, std::string &bytes) { return read_file(root + name, bytes); }};
	if (auto const failure{scenario_index::Make(scenario, reader, held, nullptr, index)}; false == failure.empty())
		fail(failure);
	index.stored = stored;
	if (auto const failure{scenario_index::Write(scenario_index::FileName(root, scenario), index)}; false == failure.empty())
		fail(failure);
}

bool read_stored(std::string const &name, std::string &bytes) {
	if (true == world_source_prefab::ReadNoted(root, name, [](std::string const &path) { return path; }, bytes))
		return true;
	auto const stored{world_source::StoredFileName(root, name)};
	return false == stored.empty() && true == world_source::ReadStoredFile(stored, bytes);
}

void read(std::string const &scenario) {
	cParser::ReadStoredFiles(&read_stored);
	cParser input{scenario, cParser::buffer_FILE, root, true};
	transformations location;
	std::vector<std::string> used;
	input.substituteIncludes([&](std::string const &file, std::string_view const text) {
		auto found{world_source::substitute(root, file, text, location.context(), world_source::MapSettings(), true)};
		if (true == found.has_value())
			used.push_back(found->name);
		return found;
	});
	auto const result{read_scenery(input, nullptr, location)};
	for (auto const &name : used)
		std::printf("package %s%s\n", root.c_str(), name.c_str());
	for (auto const &line : result.transcript)
		std::printf("%s\n", line.c_str());
}

void texts(std::string const &name) {
	for (auto const &folder : list(name)) {
		std::string text;
		if (auto const failure{world_source::read(folder, text)}; false == failure.empty())
			fail(folder + ": " + failure);
		std::printf("%s %zu\n", folder.c_str(), text.size());
		std::fwrite(text.data(), 1, text.size(), stdout);
	}
}

// what is in a file, written the same way by both sides. bytes outside of ASCII are left out, as we decode names and they
// don't, and question marks too, which some of them become
struct Dump {
	std::uint64_t hash{0xcbf29ce484222325ull};

	void operator()(std::string_view const text) {
		for (auto const c : text) {
			if (static_cast<unsigned char>(c) < 0x80 && c != '?')
				hash = (hash ^ static_cast<unsigned char>(c)) * 0x100000001b3ull;
		}
		hash = (hash ^ 0xff) * 0x100000001b3ull;
	}
	void operator()(std::integral auto const number) { (*this)(std::string_view{std::to_string(number)}); }
	void operator()(float const number) { (*this)(std::bit_cast<std::uint32_t>(number)); }
	void operator()(double const number) { (*this)(std::bit_cast<std::uint64_t>(number)); }
};

std::string judge(std::string const &kind, std::string const &bytes, Dump &dump) {
	if (kind == "package") {
		world_source::PackageFile found;
		if (auto const failure{world_source::ReadPackageFile(bytes, found)}; false == failure.empty())
			return failure;
		dump(found.version);
		dump(found.runs);
		dump(found.header.source);
		dump(found.header.stands_for);
		for (auto const number : found.header.rotation)
			dump(number);
		dump(found.header.origin.has_value() ? 1 : 0);
		for (auto const number : found.header.origin.value_or(std::array<double, 3>{}))
			dump(number);
		dump(found.header.scale.has_value() ? 1 : 0);
		for (auto const number : found.header.scale.value_or(std::array<float, 3>{}))
			dump(number);
		for (auto const *names : {&found.header.files, &found.header.layers, &found.regions}) {
			dump(names->size());
			for (auto const &name : *names)
				dump(name);
		}
		for (auto const &stamp : found.header.stamps) {
			dump(stamp.size);
			dump(stamp.time);
			dump(stamp.content);
		}
		return {};
	}
	if (kind == "region") {
		world_source::RegionFile found;
		if (auto const failure{world_source::ReadRegionFile(bytes, found)}; false == failure.empty())
			return failure;
		// we read whole packages, whose runs are all there
		std::size_t next{0};
		for (auto const &run : found.runs) {
			if (run.index != next++)
				return "a run is missing";
			dump(run.index);
			dump(run.layer);
			dump(run.text);
		}
		return {};
	}
	if (kind == "stored") {
		std::string name;
		std::string content;
		if (auto const failure{world_source::UnpackStoredFile(bytes, name, content)}; false == failure.empty())
			return failure;
		dump(content);
		return {};
	}
	if (kind == "index") {
		scenario_index::Index found;
		if (auto const failure{scenario_index::Parse(bytes, found)}; false == failure.empty())
			return failure;
		// we leave out marks of nothing
		dump(std::ranges::count_if(found.marks, [](scenario_index::Mark const &mark) { return false == mark.text.empty() && mark.text != "\r"; }));
		dump(found.statements.size());
		for (auto const &trainset : found.trainsets) {
			dump(trainset.file);
			dump(trainset.name);
			dump(trainset.offset);
			dump(trainset.velocity);
			dump(trainset.reversed ? 1 : 0);
			dump(trainset.lastLine);
			dump(trainset.vehicles.size());
			for (auto const &vehicle : trainset.vehicles)
				dump(vehicle.name == "none" ? std::string{} : vehicle.name);
		}
		for (auto const &held : found.held)
			dump(held);
		for (auto const &text : found.texts)
			dump(text.bytes);
		dump(found.stored.has_value() ? static_cast<int>(found.stored->size()) : -1);
		return {};
	}
	// a definition, by the number after the kind
	world_source_prefab::Definition found;
	if (auto const failure{world_source_prefab::Unpack(bytes, std::stoull(kind, nullptr, 16), found)}; false == failure.empty())
		return failure;
	dump(found.parameters);
	dump(found.bytes);
	for (auto const &place : found.places) {
		dump(place.offset);
		dump(place.parameter);
	}
	for (auto const &statement : found.statements) {
		dump(static_cast<int>(statement.kind));
		dump(statement.keyword);
		dump(statement.name);
	}
	for (auto const &nested : found.nested) {
		dump(nested.file);
		dump(nested.definition);
	}
	dump(found.leavesRotation ? 1 : 0);
	return {};
}

// each line of the list is a kind and the path of a file
void judge_all(std::string const &name) {
	for (auto const &line : list(name)) {
		auto const space{line.find(' ')};
		std::string bytes;
		if (false == read_file(line.substr(space + 1), bytes))
			fail("can't read " + line);
		Dump dump;
		std::string failure;
		try {
			failure = judge(line.substr(0, space), bytes, dump);
		}
		catch (std::exception const &error) {
			// a file which claims to have more than there is memory for ends the original here
			failure = std::format("thrown: {}", error.what());
		}
		if (false == failure.empty())
			std::printf("- %s\n", failure.c_str());
		else
			std::printf("%016llx\n", static_cast<unsigned long long>(dump.hash));
	}
}

} // namespace

int main(int const count, char **const words) {
	_setmode(_fileno(stdout), _O_BINARY);
	Global.asCurrentSceneryPath = root;
	// a load of packages leaves the binary terrain alone, which would stand for the terrain files
	Global.file_binary_terrain_state = false;
	std::string const command{count > 2 ? words[1] : ""};
	if (command == "pack" && count > 3)
		pack(words[2], std::string{words[3]} == "binary");
	else if (command == "read")
		read(words[2]);
	else if (command == "texts")
		texts(words[2]);
	else if (command == "judge")
		judge_all(words[2]);
	else
		fail("what to do?");
}
