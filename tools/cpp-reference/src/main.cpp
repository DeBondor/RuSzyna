// SPDX-License-Identifier: MPL-2.0
// The reference for the physics of the vehicles: the sources of MaSzyna run from scenarios. See README.md.
#include "stdafx.h"

#include <filesystem>

#include "commands.h"
#include "log.h"
#include "params.h"
#include "run.h"

namespace
{
constexpr char const *usage{R"(usage:
  cpp-reference run <scenario.txt> [--out <folder>] [--columns <file>] [--column <pattern>]... [--every <frames>] [--iterations <n>]
      runs the scenario: <folder>/<scenario>.csv with the state of every vehicle, <scenario>.ops.csv with the operations
      carried out. without --columns and --column all the values are written
  cpp-reference params [<path below dynamic, without .fiz>]... [--out <folder>] [--set-up] [--changed] [--part <i>/<n>]
                       [--columns <file>] [--column <pattern>]...
      every value of a vehicle after its .fiz was read, as key=value; all the definitions of the installation when none is given
  cpp-reference operations
      the operations a scenario can use
the installation of MaSzyna is in RSZ_MASZYNA_DIR. --log writes what the sources log to the standard error output)"};

struct command_line
{
	std::vector<std::string> names;
	reference::patterns wanted;
	std::string out;
	int every{0};
	int iterations{0};
	reference::params_options params;
};

command_line read(std::vector<std::string> const &Words)
{
	command_line result;
	for (std::size_t i = 0; i < Words.size(); ++i)
	{
		auto const &word{Words[i]};
		auto const next = [&] {
			if (++i >= Words.size())
			{
				throw std::runtime_error("no value of " + word);
			}
			return Words[i];
		};
		if (word == "--out")
		{
			result.out = next();
		}
		else if (word == "--columns")
		{
			result.wanted = reference::patterns::read(next());
		}
		else if (word == "--column")
		{
			result.wanted.add(next());
		}
		else if (word == "--every")
		{
			result.every = std::stoi(next());
		}
		else if (word == "--iterations")
		{
			result.iterations = std::stoi(next());
		}
		else if (word == "--set-up")
		{
			result.params.setUp = true;
		}
		else if (word == "--changed")
		{
			result.params.changed = true;
		}
		else if (word == "--part")
		{
			auto const part{next()};
			result.params.part = std::stoi(part);
			result.params.parts = std::stoi(part.substr(part.find('/') + 1));
		}
		else if (word == "--log")
		{
			reference::Verbosity = reference::log_level::all;
		}
		else if (word.starts_with("--"))
		{
			throw std::runtime_error("unknown option " + word);
		}
		else
		{
			result.names.push_back(word);
		}
	}
	return result;
}

std::string installation()
{
	auto const *const folder{std::getenv("RSZ_MASZYNA_DIR")};
	std::string result{folder != nullptr ? folder : "D:/SteamLibrary/steamapps/common/MaSzyna"};
	std::ranges::replace(result, '\\', '/');
	return result;
}

int start(std::vector<std::string> const &Words)
{
	if (Words.empty())
	{
		std::cerr << usage << "\n";
		return 2;
	}
	auto line{read({Words.begin() + 1, Words.end()})};
	if (Words[0] == "operations")
	{
		for (auto const &operation : reference::operations())
		{
			std::cout << operation << "\n";
		}
		return 0;
	}
	if (Words[0] == "params")
	{
		line.params.installation = installation();
		line.params.output = line.out;
		reference::Verbosity = reference::Verbosity == reference::log_level::all ? reference::log_level::all : reference::log_level::none;
		reference::params(line.names, line.wanted, line.params);
		return 0;
	}
	// one scenario in one process: the settings of the game and its random numbers are of the whole program
	if (Words[0] != "run" || line.names.size() != 1)
	{
		std::cerr << usage << "\n";
		return 2;
	}
	std::filesystem::path const path{line.names[0]};
	auto const folder{line.out.empty() ? std::string{"."} : line.out};
	std::filesystem::create_directories(folder);
	auto const scenario{reference::readScenario(line.names[0])};
	std::cout << path.stem().string() << ": " << scenario.title << "\n";
	reference::run_options const options{installation(), folder + "/" + path.stem().string(), line.every, line.iterations};
	(scenario.about == reference::scenario::subject::steam ? reference::runSteam : reference::run)(scenario, line.wanted, options);
	return 0;
}
} // namespace

int main(int const Count, char **const Words)
{
	try
	{
		return start({Words + 1, Words + Count});
	}
	catch (std::exception const &error)
	{
		std::cerr << "error: " << error.what() << "\n";
		return 1;
	}
}
