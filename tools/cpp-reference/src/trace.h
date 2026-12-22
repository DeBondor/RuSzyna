// SPDX-License-Identifier: MPL-2.0
// The CSV of a run: a row for every vehicle at every n-th frame, a column for every value the patterns let through.
#pragma once
#include <fstream>
#include <string>
#include <string_view>
#include <unordered_map>
#include <vector>

#include "reflect.h"

namespace reference
{
// which of the values are wanted: * stands for any characters, the last pattern which fits decides, one with a - before it
// keeps the value out
class patterns
{
  public:
	// from a file with a pattern in a line, # begins a comment
	static patterns read(std::string const &Path);
	void add(std::string const &Pattern);
	bool wants(std::string_view Path) const;
	bool empty() const { return m_patterns.empty(); }

  private:
	std::vector<std::pair<std::string, bool>> m_patterns;
};

class trace
{
  public:
	// Key: the names of the columns before those of the values
	trace(std::string const &Path, patterns const &Wanted, std::vector<std::string> Key);
	// what the rows can hold: Walk gives the values to a sink. called for everything traced, before the first row
	template <class T> void declare(T const &Value)
	{
		m_declaring = true;
		walk(Value, m_sink);
	}
	template <class... T> void row(std::vector<std::string> const &Key, T const &...Values)
	{
		begin();
		(walk(Values, m_sink), ...);
		end(Key);
	}
	~trace();

	std::size_t columns() const { return m_names.size(); }
	std::size_t rows() const { return m_rows; }
	// the columns which had a value that is no number, and those which came up too late and aren't there
	std::vector<std::string> const &strange() const { return m_strange; }

  private:
	class taker : public sink
	{
	  public:
		explicit taker(trace &Trace) : m_trace(Trace) {}
		bool wants(std::string_view Path) override;
		void put(std::string_view Path, std::string_view Value) override;

	  private:
		trace &m_trace;
		int m_column{-1};
	};
	void begin();
	void end(std::vector<std::string> const &Key);
	void header();
	void write(std::string &&Line, std::size_t Values);

	std::ofstream m_file;
	patterns const &m_wanted;
	std::vector<std::string> m_key;
	std::unordered_map<std::string, int> m_columns; // -1: not wanted
	std::vector<std::string> m_names;
	std::vector<std::string> m_values;
	std::vector<std::string> m_strange;
	std::vector<char> m_told;
	std::size_t m_rows{0};
	bool m_declaring{false};
	// the first rows wait for the columns to come: some values are there only after the first steps
	static constexpr std::size_t patience{2000};
	std::vector<std::pair<std::string, std::size_t>> m_waiting;
	bool m_settled{false};
	taker m_sink{*this};
};
} // namespace reference
