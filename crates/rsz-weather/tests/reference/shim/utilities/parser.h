// SPDX-License-Identifier: MPL-2.0
// Words between spaces are all the reader of a weather section asks of the parser.
#pragma once
#include "stdafx.h"
#include "utilities/utilities.h"
class cParser
{
  public:
	explicit cParser(std::string const &Text) : m_text(Text) {}
	template <typename T> T getToken(bool = false)
	{
		T token{};
		m_text >> token;
		return token;
	}

  private:
	std::istringstream m_text;
};
