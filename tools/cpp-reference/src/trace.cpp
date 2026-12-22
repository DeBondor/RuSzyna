// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "trace.h"

namespace reference
{
namespace
{
bool fits(std::string_view Pattern, std::string_view Text)
{
	// the place after the last * and the place in the text it is tried at
	std::size_t p{0}, t{0}, star{std::string_view::npos}, mark{0};
	while (t < Text.size())
	{
		if (p < Pattern.size() && Pattern[p] == '*')
		{
			star = p++;
			mark = t;
		}
		else if (p < Pattern.size() && Pattern[p] == Text[t])
		{
			++p;
			++t;
		}
		else if (star != std::string_view::npos)
		{
			p = star + 1;
			t = ++mark;
		}
		else
		{
			return false;
		}
	}
	while (p < Pattern.size() && Pattern[p] == '*')
	{
		++p;
	}
	return p == Pattern.size();
}
} // namespace

patterns patterns::read(std::string const &Path)
{
	std::ifstream file{Path};
	if (false == file.is_open())
	{
		throw std::runtime_error("can't read " + Path);
	}
	patterns result;
	for (std::string line; std::getline(file, line);)
	{
		std::istringstream words{line};
		if (std::string word; words >> word && false == word.starts_with('#'))
		{
			result.add(word);
		}
	}
	return result;
}

void patterns::add(std::string const &Pattern)
{
	auto const out{Pattern.starts_with('-')};
	m_patterns.emplace_back(out ? Pattern.substr(1) : Pattern, false == out);
}

bool patterns::wants(std::string_view const Path) const
{
	for (auto i{m_patterns.size()}; i-- > 0;)
	{
		if (fits(m_patterns[i].first, Path))
		{
			return m_patterns[i].second;
		}
	}
	return m_patterns.empty();
}

trace::trace(std::string const &Path, patterns const &Wanted, std::vector<std::string> Key) : m_file{Path, std::ios::binary}, m_wanted{Wanted}, m_key{std::move(Key)}
{
	if (false == m_file.is_open())
	{
		throw std::runtime_error("can't write " + Path);
	}
}

bool trace::taker::wants(std::string_view const Path)
{
	std::string const name{Path};
	auto const [found, added]{m_trace.m_columns.try_emplace(name, -1)};
	if (added && m_trace.m_wanted.wants(Path))
	{
		if (m_trace.m_declaring || false == m_trace.m_settled)
		{
			found->second = static_cast<int>(m_trace.m_names.size());
			m_trace.m_names.push_back(name);
			m_trace.m_values.emplace_back();
			m_trace.m_told.push_back(0);
		}
		else
		{
			m_trace.m_strange.push_back(name + " (too late for a column)");
		}
	}
	m_column = found->second;
	return m_column >= 0 && false == m_trace.m_declaring;
}

void trace::taker::put(std::string_view const, std::string_view const Value)
{
	auto const column{static_cast<std::size_t>(m_column)};
	m_trace.m_values[column] = Value;
	if ((Value == "nan" || Value == "inf" || Value == "-inf") && m_trace.m_told[column] == 0)
	{
		m_trace.m_told[column] = 1;
		m_trace.m_strange.push_back(m_trace.m_names[column] + "=" + std::string{Value});
	}
}

void trace::begin()
{
	m_declaring = false;
	m_values.assign(m_names.size(), {});
}

void trace::end(std::vector<std::string> const &Key)
{
	std::string line;
	for (auto const &value : Key)
	{
		line += (line.empty() ? "" : ",") + value;
	}
	for (auto &value : m_values)
	{
		std::ranges::replace(value, ',', ';'); // of a text
		line += ',';
		line += value;
	}
	++m_rows;
	if (m_settled)
	{
		write(std::move(line), m_values.size());
		return;
	}
	m_waiting.emplace_back(std::move(line), m_values.size());
	if (m_waiting.size() >= patience)
	{
		header();
	}
}

void trace::header()
{
	m_settled = true;
	std::string line;
	for (auto const &name : m_key)
	{
		line += (line.empty() ? "" : ",") + name;
	}
	for (auto const &name : m_names)
	{
		line += "," + name;
	}
	m_file << line << '\n';
	for (auto &[text, values] : m_waiting)
	{
		write(std::move(text), values);
	}
	m_waiting.clear();
}

void trace::write(std::string &&Line, std::size_t const Values)
{
	Line.append(m_names.size() - Values, ',');
	Line += '\n';
	m_file.write(Line.data(), static_cast<std::streamsize>(Line.size()));
}

trace::~trace()
{
	if (false == m_settled)
	{
		header();
	}
}
} // namespace reference
