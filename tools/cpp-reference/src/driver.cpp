// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/drive.cpp
#include "stdafx.h"
#include "driver.h"

#include "physics/brakes.h"
#include "vehicle/fieldshunting.h"

namespace reference
{
namespace
{
using physics::Vehicle;

// the vehicles joined with Item by any of the couplings, Item the first
std::vector<world::item *> joined(world &World, world::item &Item, CouplingSet const Couplings)
{
	std::vector<world::item *> result{&Item};
	for (std::size_t next = 0; next < result.size(); ++next)
	{
		for (auto const &coupler : result[next]->physics->Couplers)
		{
			if (coupler.Connected == nullptr || false == coupler.CouplingFlag.HasAny(Couplings))
			{
				continue;
			}
			for (auto const &candidate : World.items)
			{
				if (candidate->physics.get() == coupler.Connected && std::ranges::find(result, candidate.get()) == result.end())
				{
					result.push_back(candidate.get());
				}
			}
		}
	}
	return result;
}

bool isPowered(Vehicle const &Physics)
{
	using enum TEngineType;
	auto const type{Physics.EngineType};
	return Physics.Power > 1.0 && (type == ElectricSeriesMotor || type == ElectricInductionMotor || type == DieselEngine || type == DieselElectric);
}

bool hasPantographs(Vehicle const &Physics)
{
	return Physics.EnginePowerSource.SourceType == TPowerSource::CurrentCollector && Physics.EnginePowerSource.CollectorParameters.CollectorsNo > 0;
}

// the vehicles the driver controls the engine and the pantographs of
struct driven
{
	world::item *cab;
	world::item *controlling;
	world::item *pantographs;
};

driven drivenBy(world &World, world::item &Item)
{
	driven result{&Item, &Item, &Item};
	auto const train{joined(World, Item, Coupling::control)};
	if (auto const found{std::ranges::find_if(train, [](world::item const *Other) { return isPowered(*Other->physics); })}; found != train.end())
	{
		result.controlling = *found;
	}
	if (auto const found{std::ranges::find_if(train, [](world::item const *Other) { return hasPantographs(*Other->physics); })}; found != train.end())
	{
		result.pantographs = *found;
	}
	return result;
}

void raisePantographs(driven const &Driven, driver::act const &Act)
{
	auto const &unit{*Driven.pantographs->physics};
	if (unit.pantographAir.Pressure() < (unit.TrainType() == train_type::emu ? 2.5 : 3.5) + 0.1)
	{
		if (false == unit.pantographAir.config.autoValve)
		{
			Act(*Driven.pantographs, "PantographsToMainReservoir", {"off"});
		}
		Act(*Driven.pantographs, "PantographCompressor", {"on"});
	}
	else if (false == unit.pantographAir.IsConnectedToMainReservoir() || unit.pantographAir.Pressure() <= unit.mainPipe.Pressure())
	{
		Act(*Driven.pantographs, "PantographCompressor", {"off"});
	}
	Act(*Driven.cab, "OperatePantographsValve", {"enable"});
	Act(*Driven.cab, "OperatePantographValve", {"rear", "enable"});
}

void closeLineBreaker(driven const &Driven, driver::act const &Act)
{
	auto const &controlling{*Driven.controlling->physics};
	for (int i = 0; i < 100 && controlling.MainCtrlPos() > controlling.MainCtrlNoPowerPos(); ++i)
	{
		Act(*Driven.controlling, "DecMainCtrl", {"1"});
	}
	if (controlling.ScndCtrlPos() > 0)
	{
		Act(*Driven.controlling, "DecScndCtrl", {"2"});
	}
	Act(*Driven.cab, "RelayReset", {std::to_string(relay_t::maincircuitground | relay_t::tractionnmotoroverload | relay_t::primaryconverteroverload)});
	if (controlling.EngineType == TEngineType::DieselEngine)
	{
		// a mechanical diesel starts at the first position giving the engine fuel
		for (int i = 0; i < 64 && controlling.RList[controlling.MainCtrlPos()].Mn == 0 && controlling.MainCtrlPos() < controlling.MainCtrlPosNo; ++i)
		{
			Act(*Driven.controlling, "IncMainCtrl", {"1"});
		}
	}
	Act(*Driven.cab, "MainSwitch", {"on"});
}

void switchAuxiliaries(world::item &Cab, driver::act const &Act)
{
	auto const &physics{*Cab.physics};
	Act(Cab, "ConverterSwitch", {"on"});
	Act(Cab, "CompressorSwitch", {"on"});
	for (auto const side : VehicleEnds)
	{
		if (physics.MotorBlowers[side].speed != 0)
		{
			std::string const name{side == VehicleEnd::front ? "front" : "rear"};
			Act(Cab, "MotorBlowersSwitchOff", {"off", name});
			Act(Cab, "MotorBlowersSwitch", {"on", name});
		}
	}
	if (physics.EngineType == TEngineType::DieselElectric && fieldshunting::has_switch(physics.AutoRelayType(), physics.FieldShuntSwitch()))
	{
		Act(Cab, "AutoRelaySwitch", {"on"});
	}
}

void setForward(world::item &Cab, driver::act const &Act)
{
	for (int i = 0; i < 3 && Cab.physics->DirActive <= 0; ++i)
	{
		Act(Cab, "DirectionForward", {});
	}
}

bool isReady(Vehicle const &Physics)
{
	auto const air{Physics.air.config.mainReservoirVolume <= 0.0 || Physics.mainPipe.Pressure() >= 4.5};
	auto const converter{Physics.converter.config.start != start_t::manual || Physics.converter.IsRunning()};
	return Physics.lineBreaker.IsClosed() && air && converter;
}
} // namespace

void driver::attend(world::item &Item, act const &Act)
{
	auto const &security{Item.physics->SecuritySystem};
	if (security.is_cabsignal_blinking() && security.has_separate_acknowledge())
	{
		Act(Item, "cabsignal_reset", {});
	}
	if (security.is_blinking())
	{
		Act(Item, "SecuritySystemReset", {});
	}
}

bool driver::prepare(world &World, world::item &Item, act const &Act)
{
	auto const driven{drivenBy(World, Item)};
	auto const &controlling{*driven.controlling->physics};
	if (controlling.lineBreaker.IsClosed() && isReady(controlling))
	{
		return true;
	}
	auto const diesel{controlling.EngineType == TEngineType::DieselEngine || controlling.EngineType == TEngineType::DieselElectric};
	Act(Item, "BatterySwitch", {"on"});
	Act(Item, "CabActivisation", {});
	if (diesel)
	{
		Act(Item, "OilPumpSwitch", {"on"});
		Act(*driven.controlling, "WaterPumpBreakerSwitch", {"on"});
		Act(*driven.controlling, "WaterPumpSwitch", {"on"});
		Act(*driven.controlling, "WaterHeaterBreakerSwitch", {"on"});
		Act(*driven.controlling, "WaterHeaterSwitch", {"on"});
		Act(Item, "FuelPumpSwitch", {"on"});
	}
	if (controlling.lineBreaker.config.pantographsRequireIt && false == controlling.lineBreaker.IsClosed())
	{
		setForward(Item, Act);
		closeLineBreaker(driven, Act);
	}
	auto const collector{hasPantographs(*driven.pantographs->physics)};
	if (collector)
	{
		raisePantographs(driven, Act);
	}
	if (false == collector || std::max(controlling.GetTrainsetHighVoltage(), controlling.pantographCircuit.SupplyVoltage()) > controlling.EnginePowerSource.CollectorParameters.MinV)
	{
		setForward(Item, Act);
		if (false == controlling.lineBreaker.IsClosed())
		{
			closeLineBreaker(driven, Act);
		}
		else
		{
			switchAuxiliaries(Item, Act);
		}
	}
	return false;
}

void driver::release(world &World, world::item &Item, act const &Act)
{
	Act(Item, "BrakeLevelSet", {"bh_RP"});
	Act(Item, "DecLocalBrakeLevel", {std::to_string(LocalBrakePosNo)});
	Act(Item, "SpringBrakeActivate", {"off"});
	for (auto *const vehicle : joined(World, Item, CouplingSet::All()))
	{
		Act(*vehicle, "DecManualBrakeLevel", {std::to_string(ManualBrakePosNo)});
		if (vehicle != &Item)
		{
			Act(*vehicle, "ReleaseSpringBrake", {});
		}
	}
}
} // namespace reference
