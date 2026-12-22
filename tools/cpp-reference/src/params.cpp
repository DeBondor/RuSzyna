// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "params.h"

#include <filesystem>
#include <format>
#include <map>

#include "log.h"
#include "utilities/utilities.h"
#include "world.h"

namespace reference
{
namespace
{
using values = std::vector<std::pair<std::string, std::string>>;

class collector : public sink
{
  public:
	explicit collector(patterns const &Wanted) : m_wanted(Wanted) {}
	bool wants(std::string_view const Path) override { return m_wanted.wants(Path); }
	void put(std::string_view const Path, std::string_view const Value) override { taken.emplace_back(Path, Value); }
	values taken;

  private:
	patterns const &m_wanted;
};

values valuesOf(physics::Vehicle const &Physics, patterns const &Wanted)
{
	collector collector{Wanted};
	walk(Physics, collector);
	return std::move(collector.taken);
}

std::vector<std::string> allDefinitions(std::string const &Installation)
{
	namespace fs = std::filesystem;
	std::vector<std::string> result;
	fs::path const root{Installation + "/dynamic"};
	for (auto const &entry : fs::recursive_directory_iterator(root))
	{
		if (entry.is_regular_file() && ToLower(entry.path().extension().string()) == ".fiz")
		{
			result.push_back(fs::relative(entry.path(), root).replace_extension().generic_string());
		}
	}
	std::ranges::sort(result);
	return result;
}

std::string printed(std::string Text)
{
	for (std::size_t at = 0; (at = Text.find_first_of("\\\n\r", at)) != std::string::npos; at += 2)
	{
		Text = Text.substr(0, at) + (Text[at] == '\\' ? "\\\\" : Text[at] == '\n' ? "\\n" : "\\r") + Text.substr(at + 1);
	}
	return Text;
}

struct result
{
	bool loaded{false};
	bool fits{true};
	int error{0};
	std::size_t values{0};
	std::string trouble; // what was thrown
};

result dump(std::string const &Definition, patterns const &Wanted, params_options const &Options, std::ostream &Output)
{
	result result;
	// each definition starts from the same state of the program
	seedRandom(1);
	ConversionError = 0;
	auto const slash{Definition.rfind('/')};
	auto const type{slash == std::string::npos ? Definition : Definition.substr(slash + 1)};
	auto const vehicle{loadVehicle(Options.installation, Definition, type, 0.0, 0)};
	result.error = ConversionError;
	Output << "# " << Definition << ".fiz, " << (Options.setUp ? "set up" : "as read") << "\n";
	if (vehicle == nullptr)
	{
		Output << "# not loaded, error " << result.error << "\n";
		return result;
	}
	result.loaded = true;
	if (Options.setUp)
	{
		result.fits = setUp(*vehicle, vehicle_order{.path = Definition, .name = type});
	}
	auto const values{valuesOf(*vehicle, Wanted)};
	std::map<std::string, std::string, std::less<>> before;
	if (Options.changed)
	{
		physics::Vehicle const empty{0.0, type, type, 0};
		for (auto &[key, value] : valuesOf(empty, Wanted))
		{
			before.emplace(std::move(key), std::move(value));
		}
	}
	for (auto const &[key, value] : values)
	{
		if (auto const found{before.find(key)}; found != before.end() && found->second == value)
		{
			continue;
		}
		Output << key << '=' << printed(value) << '\n';
		++result.values;
	}
	return result;
}
} // namespace

void params(std::vector<std::string> Definitions, patterns const &Wanted, params_options const &Options)
{
	namespace fs = std::filesystem;
	if (Definitions.empty())
	{
		Definitions = allDefinitions(Options.installation);
	}
	loadWeights(Options.installation);
	std::ofstream index;
	if (false == Options.output.empty())
	{
		fs::create_directories(Options.output);
		index.open(Options.output + (Options.parts > 1 ? std::format("/index.{}.csv", Options.part) : "/index.csv"), std::ios::binary);
		index << "definition,loaded,fits,error,values,messages\n";
	}
	std::size_t bad{0};
	std::size_t done{0};
	for (std::size_t i = 0; i < Definitions.size(); ++i)
	{
		if (static_cast<int>(i % static_cast<std::size_t>(Options.parts)) != Options.part)
		{
			continue;
		}
		auto const &definition{Definitions[i]};
		std::vector<std::string> messages;
		Captured = &messages;
		std::ostringstream text;
		result came;
		try
		{
			came = dump(definition, Wanted, Options, text);
		}
		catch (std::exception const &error)
		{
			came.trouble = error.what();
			came.loaded = false;
		}
		Captured = nullptr;
		++done;
		if (false == came.loaded || false == came.fits)
		{
			++bad;
			std::cerr << definition << ": " << (came.trouble.empty() ? came.loaded ? "parameters mismatch" : std::format("not loaded, error {}", came.error) : came.trouble) << "\n";
		}
		if (Options.output.empty())
		{
			std::cout << text.str();
			continue;
		}
		fs::path const file{Options.output + "/" + definition + ".txt"};
		fs::create_directories(file.parent_path());
		std::ofstream{file, std::ios::binary} << text.str();
		std::string said;
		for (auto const &message : messages)
		{
			if (message.starts_with("LOAD FIZ") || message.starts_with("-----") || message.starts_with("init default") || message.starts_with("XBT ") || message.starts_with("CERROR: 0") || message.starts_with("check loco") || message == "Braked" || message == "Ready to depart")
			{
				continue;
			}
			said += (said.empty() ? "" : " | ") + printed(message);
		}
		std::ranges::replace(said, '"', '\'');
		index << '"' << definition << "\"," << came.loaded << ',' << came.fits << ',' << came.error << ',' << came.values << ",\"" << said << "\"\n";
	}
	std::cerr << std::format("{} definitions, {} of them bad\n", done, bad);
}
} // namespace reference
