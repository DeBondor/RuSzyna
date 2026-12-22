// SPDX-License-Identifier: MPL-2.0
// Every value a structure of the physics holds, under the names of its members in the C++: brakes.config.cylinders.count,
// Couplers.0.CForce (0 is the front). Numbers are written so that reading them back gives the same bits.
#pragma once
#include <charconv>
#include <cstdint>
#include <memory>
#include <optional>
#include <string>
#include <string_view>
#include <type_traits>
#include <typeinfo>

#include "physics/brakes.h"
#include "physics/components/sm41/maincircuit.h"
#include "physics/components/sp32/maincircuit.h"
#include "physics/components/st43/maincircuit.h"
#include "physics/components/st44/maincircuit.h"
#include "physics/consistbraking.h"
#include "physics/oerlikonest.h"
#include "physics/steam/locomotive.h"
#include "physics/vehicle.h"

namespace reference
{
// takes the values one by one, in a fixed order
class sink
{
  public:
	virtual ~sink() = default;
	// asked before a value is written out as text
	virtual bool wants(std::string_view Path) = 0;
	virtual void put(std::string_view Path, std::string_view Value) = 0;
};

template <class T> struct fields; // the members of T, from fields_*.inc

namespace detail
{
template <class Dependent, class T> struct later
{
	using type = T;
};
template <class T> inline constexpr bool unknown_type = false;

template <class T> struct is_smart : std::false_type
{
};
template <class T> struct is_smart<std::shared_ptr<T>> : std::true_type
{
};
template <class T> struct is_smart<std::unique_ptr<T>> : std::true_type
{
};
template <class T> struct is_optional : std::false_type
{
};
template <class T> struct is_optional<std::optional<T>> : std::true_type
{
};
template <class T> struct is_pair : std::false_type
{
};
template <class A, class B> struct is_pair<std::pair<A, B>> : std::true_type
{
};
template <class T> struct is_enum_set : std::false_type
{
};
template <class E> struct is_enum_set<EnumSet<E>> : std::true_type
{
};
template <class T> concept has_fields = requires { sizeof(fields<T>); };
template <class T> concept is_map = requires { typename T::mapped_type; };
inline std::string keyed(std::string_view const Key)
{
	return std::string{Key};
}
template <class T> requires(std::is_arithmetic_v<T> || std::is_enum_v<T>) std::string keyed(T const Key)
{
	return std::to_string(static_cast<long long>(Key));
}
template <class T> concept range = requires(T const &Value) { Value.begin() != Value.end(); };

inline std::string printed(double const Value)
{
	if (Value != Value)
	{
		return "nan";
	}
	char text[40];
	return {text, std::to_chars(text, text + sizeof text, Value).ptr};
}
inline std::string printed(float const Value)
{
	if (Value != Value)
	{
		return "nan";
	}
	char text[40];
	return {text, std::to_chars(text, text + sizeof text, Value).ptr};
}
} // namespace detail

class walker
{
  public:
	explicit walker(sink &Sink) : m_sink(Sink) {}

	template <class T> void member(std::string_view const Name, T const &Value)
	{
		auto const length{m_path.size()};
		if (length != 0)
		{
			m_path += '.';
		}
		m_path += Name;
		value(Value);
		m_path.resize(length);
	}

	template <class T> void value(T const &Value)
	{
		using namespace detail;
		if constexpr (std::is_pointer_v<T> || std::is_same_v<T, std::ofstream> || std::is_same_v<T, plc::basic_controller>)
		{
			// whom it points at is told elsewhere; the log of the blending; the program of the ladder logic
		}
		else if constexpr (std::is_same_v<T, bool>)
		{
			// by its byte: a bool nobody set may hold any
			text(*reinterpret_cast<unsigned char const *>(&Value) != 0 ? "1" : "0");
		}
		else if constexpr (std::is_enum_v<T>)
		{
			integer(static_cast<std::int64_t>(static_cast<std::underlying_type_t<T>>(Value)));
		}
		else if constexpr (std::is_integral_v<T>)
		{
			integer(static_cast<std::int64_t>(Value));
		}
		else if constexpr (std::is_floating_point_v<T>)
		{
			if (m_sink.wants(m_path))
			{
				m_sink.put(m_path, printed(Value));
			}
		}
		else if constexpr (std::is_convertible_v<T const &, std::string_view>)
		{
			text(Value);
		}
		else if constexpr (is_enum_set<T>::value)
		{
			integer(Value.Bits());
		}
		else if constexpr (is_optional<T>::value)
		{
			if (Value)
			{
				value(*Value);
			}
		}
		else if constexpr (is_pair<T>::value)
		{
			member("first", Value.first);
			member("second", Value.second);
		}
		else if constexpr (is_smart<T>::value)
		{
			if (Value)
			{
				pointed(*Value);
			}
		}
		else if constexpr (std::is_same_v<T, TPowerParameters>)
		{
			power(Value);
		}
		else if constexpr (std::is_same_v<T, glm::vec3> || std::is_same_v<T, glm::dvec3>)
		{
			member("x", Value.x);
			member("y", Value.y);
			member("z", Value.z);
		}
		else if constexpr (std::is_same_v<T, physics::DieselElectricCircuitSlot>)
		{
			if (Value)
			{
				pointed(*Value.Get());
			}
		}
		else if constexpr (std::is_bounded_array_v<T>)
		{
			for (std::size_t i = 0; i < std::extent_v<T>; ++i)
			{
				member(std::to_string(i), Value[i]);
			}
		}
		else if constexpr (range<T>)
		{
			std::size_t i{0};
			for (auto const &item : Value)
			{
				if constexpr (is_map<T>)
				{
					member(keyed(item.first), item.second);
				}
				else
				{
					member(std::to_string(i++), item);
				}
			}
		}
		else if constexpr (has_fields<T>)
		{
			fields<T>::each(Value, *this);
			if constexpr (std::is_base_of_v<TReservoir, T>)
			{
				member("P", const_cast<T &>(Value).P());
			}
		}
		else
		{
			static_assert(unknown_type<T>, "a type which fields_*.inc doesn't have");
		}
	}

  private:
	void text(std::string_view const Value)
	{
		if (m_sink.wants(m_path))
		{
			m_sink.put(m_path, Value);
		}
	}
	void integer(std::int64_t const Value)
	{
		if (m_sink.wants(m_path))
		{
			m_sink.put(m_path, std::to_string(Value));
		}
	}

	void power(TPowerParameters const &Value);
	void pointed(TReservoir const &Value);
	void pointed(TBrake const &Value);
	void pointed(TDriverHandle const &Value);
	void pointed(TFricMat const &Value);
	void pointed(physics::DieselElectricMainCircuit const &Value);
	void pointed(bufferstop::installation const &Value);
	template <class First, class... Rest, class Base> bool as(Base const &Value, std::string_view Names);

	sink &m_sink;
	std::string m_path;
};

#define BEGIN(T)                                                                                                       \
	template <> struct fields<T>                                                                                       \
	{                                                                                                                  \
		template <class W> static void each(T const &o, W &w)                                                          \
		{                                                                                                              \
			(void)o;                                                                                                   \
			(void)w;
#define BASE(B) fields<typename detail::later<W, B>::type>::each(o, w);
#define F(m) w.member(#m, o.m);
#define END                                                                                                            \
	}                                                                                                                  \
	}                                                                                                                  \
	;
#include "fields_brakes.inc"
#include "fields_components.inc"
#include "fields_etcs.inc"
#include "fields_steam.inc"
#include "fields_vehicle.inc"
template <> struct fields<decltype(physics::Vehicle::sleep_brakes)>
{
	template <class W> static void each(decltype(physics::Vehicle::sleep_brakes) const &o, W &w)
	{
		F(cylinder) F(spring) F(manual) F(local)
	}
};
#undef BEGIN
#undef BASE
#undef F
#undef END

// all the values of a vehicle
void walk(physics::Vehicle const &Vehicle, sink &Sink);
void walk(steam::detailed::locomotive const &Locomotive, sink &Sink);
void walk(steam::detailed::locomotive_output const &Output, sink &Sink);
} // namespace reference
