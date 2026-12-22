// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "reflect.h"

#include "physics/friction.h"

namespace reference
{
// the value as the class it was made of, the first name of Names being that of First
template <class First, class... Rest, class Base> bool walker::as(Base const &Value, std::string_view const Names)
{
	auto const comma{Names.find(',')};
	auto name{Names.substr(0, comma)};
	while (name.starts_with(' '))
	{
		name.remove_prefix(1);
	}
	if (typeid(Value) == typeid(First))
	{
		member("class", name);
		if constexpr (detail::has_fields<First>)
		{
			fields<First>::each(static_cast<First const &>(Value), *this);
		}
		return true;
	}
	if constexpr (sizeof...(Rest) > 0)
	{
		return as<Rest...>(Value, Names.substr(comma + 1));
	}
	return false;
}

#define AS(...) as<__VA_ARGS__>(Value, #__VA_ARGS__)

namespace
{
[[noreturn]] void not_known(char const *const What, std::type_info const &Type)
{
	throw std::runtime_error(std::string{"reflect.cpp doesn't know the "} + What + " " + Type.name());
}
} // namespace

void walker::pointed(TReservoir const &Value)
{
	if (typeid(Value) != typeid(TReservoir) && typeid(Value) != typeid(TBrakeCyl))
	{
		if (false == AS(TRura, TPrzeciwposlizg, TRapid, TPrzekCiagly, TPrzek_PZZ, TPrzekZalamany, TPrzekED))
		{
			not_known("reservoir", typeid(Value));
		}
	}
	else
	{
		fields<TReservoir>::each(Value, *this);
	}
	member("P", const_cast<TReservoir &>(Value).P());
}

void walker::pointed(TBrake const &Value)
{
	if (false == AS(TBrake, TWest, TESt, TESt3, TESt3AL2, TESt4R, TLSt, TEStED, TEStEP2, TEStEP1, TCV1, TCV1L_TR, TKE, TNESt3))
	{
		not_known("distributor", typeid(Value));
	}
}

void walker::pointed(TDriverHandle const &Value)
{
	if (false == AS(TDriverHandle, TFV4a, TFV4aM, TMHZ_EN57, TMHZ_K5P, TMHZ_6P, TM394, TH14K1, TSt113, KnorrD2, Ttest, TFD1, TH1405, TFVel6, TFVE408))
	{
		not_known("driver's valve", typeid(Value));
	}
}

void walker::pointed(TFricMat const &Value)
{
	if (false == AS(TFricMat, TP10Bg, TP10Bgu, TP10yBg, TP10yBgu, TP10, TFR513, TFR510, TCosid, TDisk1, TDisk2))
	{
		not_known("friction material", typeid(Value));
	}
}

void walker::pointed(physics::DieselElectricMainCircuit const &Value)
{
	if (auto const *st44{dynamic_cast<physics::st44::MainCircuit const *>(&Value)}; st44 != nullptr)
	{
		member("class", std::string_view{"st44"});
		fields<physics::st44::MainCircuit>::each(*st44, *this);
	}
	else if (auto const *st43{dynamic_cast<physics::st43::MainCircuit const *>(&Value)}; st43 != nullptr)
	{
		member("class", std::string_view{"st43"});
		member("circuit", st43->Circuit());
	}
	else if (auto const *sp32{dynamic_cast<physics::sp32::MainCircuit const *>(&Value)}; sp32 != nullptr)
	{
		member("class", std::string_view{"sp32"});
		member("circuit", sp32->Circuit());
	}
	else if (auto const *sm41{dynamic_cast<physics::sm41::MainCircuit const *>(&Value)}; sm41 != nullptr)
	{
		member("class", std::string_view{"sm41"});
		member("circuit", sm41->Circuit());
	}
	else
	{
		not_known("main circuit", typeid(Value));
	}
}

void walker::pointed(bufferstop::installation const &Value)
{
	value(Value);
}

void walker::power(TPowerParameters const &Value)
{
	member("MaxVoltage", Value.MaxVoltage);
	member("MaxCurrent", Value.MaxCurrent);
	member("IntR", Value.IntR);
	member("SourceType", Value.SourceType);
	// of the union, only what the kind of the source has
	switch (Value.SourceType)
	{
	case TPowerSource::Heater:
		member("RHeater", Value.RHeater);
		break;
	case TPowerSource::PowerCable:
		member("RPowerCable", Value.RPowerCable);
		break;
	case TPowerSource::CurrentCollector:
		member("CollectorParameters", Value.CollectorParameters);
		break;
	case TPowerSource::Accumulator:
		member("RAccumulator", Value.RAccumulator);
		break;
	case TPowerSource::Generator:
		member("EngineGenerator", Value.EngineGenerator);
		break;
	case TPowerSource::Transducer:
		member("InputVoltage", Value.Transducer.InputVoltage);
		break;
	default:
		member("PowerType", Value.PowerType);
		break;
	}
}

void walk(physics::Vehicle const &Vehicle, sink &Sink)
{
	walker{Sink}.value(Vehicle);
}

void walk(steam::detailed::locomotive const &Locomotive, sink &Sink)
{
	walker{Sink}.member("state", Locomotive);
}

void walk(steam::detailed::locomotive_output const &Output, sink &Sink)
{
	walker{Sink}.member("output", Output);
}
} // namespace reference
