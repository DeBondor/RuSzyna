// SPDX-License-Identifier: MPL-2.0
#include "stdafx.h"
#include "commands.h"

#include <charconv>
#include <format>
#include <functional>

#include "physics/brakes.h"
#include "vehicle/DynObj.h"

namespace reference
{
namespace
{
using physics::Vehicle;

struct call
{
	Vehicle &physics;
	arguments const &given;
	world &around;
	world::item &item;
};
struct operation
{
	std::string arguments; // for the list of them
	std::function<std::string(call const &)> run;
};

std::string told(bool const Value)
{
	return Value ? "1" : "0";
}

std::string told(int const Value)
{
	return std::to_string(Value);
}

// the usual forms of an operation
operation plain(bool (Vehicle::*Method)())
{
	return {"", [Method](call const &c) { return told((c.physics.*Method)()); }};
}
operation plain(void (Vehicle::*Method)())
{
	return {"", [Method](call const &c) { (c.physics.*Method)(); return std::string{}; }};
}
operation switched(bool (Vehicle::*Method)(bool))
{
	return {"on|off", [Method](call const &c) { return told((c.physics.*Method)(c.given.state(0))); }};
}
operation switched(bool (Vehicle::*Method)(bool, range_t))
{
	return {"on|off [range]", [Method](call const &c) { return told((c.physics.*Method)(c.given.state(0), c.given.range(1))); }};
}
operation stepped(bool (Vehicle::*Method)(int))
{
	return {"number", [Method](call const &c) { return told((c.physics.*Method)(c.given.integer(0))); }};
}
operation stepped(bool (Vehicle::*Method)(float))
{
	return {"number", [Method](call const &c) { return told((c.physics.*Method)(static_cast<float>(c.given.number(0)))); }};
}
operation stepped(bool (Vehicle::*Method)(int, range_t))
{
	return {"number [range]", [Method](call const &c) { return told((c.physics.*Method)(c.given.integer(0), c.given.range(1))); }};
}

VehicleSide sideOf(std::string const &Word)
{
	if (Word == "right")
	{
		return VehicleSide::right;
	}
	if (Word == "left")
	{
		return VehicleSide::left;
	}
	throw std::runtime_error("neither left nor right: " + Word);
}

operation_t stateOf(std::string const &Word)
{
	using enum operation_t;
	static std::map<std::string, operation_t, std::less<>> const names{
	    {"none", none}, {"enable", enable}, {"disable", disable}, {"enable_on", enable_on}, {"enable_off", enable_off}, {"disable_on", disable_on}, {"disable_off", disable_off},
	};
	auto const found{names.find(Word)};
	if (found == names.end())
	{
		throw std::runtime_error("no such state of a valve: " + Word);
	}
	return found->second;
}

using table = std::map<std::string, operation, std::less<>>;

void addDriving(table &All)
{
	All["IncMainCtrl"] = stepped(&Vehicle::IncMainCtrl);
	All["DecMainCtrl"] = stepped(&Vehicle::DecMainCtrl);
	All["IncScndCtrl"] = stepped(&Vehicle::IncScndCtrl);
	All["DecScndCtrl"] = stepped(&Vehicle::DecScndCtrl);
	All["DirectionForward"] = plain(&Vehicle::DirectionForward);
	All["DirectionBackward"] = plain(&Vehicle::DirectionBackward);
	All["SandboxManual"] = switched(&Vehicle::SandboxManual);
	All["SandboxAuto"] = switched(&Vehicle::SandboxAuto);
	All["SandboxAutoAllow"] = switched(&Vehicle::SandboxAutoAllow);
	All["Sandbox"] = switched(&Vehicle::Sandbox);
	All["MaxCurrentSwitch"] = switched(&Vehicle::MaxCurrentSwitch);
	All["MinCurrentSwitch"] = switched(&Vehicle::MinCurrentSwitch);
	All["AutoRelaySwitch"] = switched(&Vehicle::AutoRelaySwitch);
	All["CutOffEngine"] = plain(&Vehicle::CutOffEngine);
	All["EmergencyMotorsSwitch"] = switched(&Vehicle::EmergencyMotorsSwitch);
	All["EmergencyExcitationSwitch"] = switched(&Vehicle::EmergencyExcitationSwitch);
	All["AddPulseForce"] = stepped(&Vehicle::AddPulseForce);
	All["SpeedCtrlSwitch"] = switched(&Vehicle::SpeedCtrlSwitch);
	All["SpeedCtrlInc"] = plain(&Vehicle::SpeedCtrlInc);
	All["SpeedCtrlDec"] = plain(&Vehicle::SpeedCtrlDec);
	All["SpeedCtrlPowerInc"] = plain(&Vehicle::SpeedCtrlPowerInc);
	All["SpeedCtrlPowerDec"] = plain(&Vehicle::SpeedCtrlPowerDec);
	All["SpeedCtrlButton"] = {"number", [](call const &c) { c.physics.SpeedCtrlButton(c.given.integer(0)); return std::string{}; }};
	All["SecuritySystemReset"] = plain(&Vehicle::SecuritySystemReset);
	All["cabsignal_reset"] = {"", [](call const &c) { c.physics.SecuritySystem.cabsignal_reset(); return std::string{}; }};
	All["SetWarningSignal"] = {"number", [](call const &c) { c.physics.SetWarningSignal(c.given.integer(0)); return std::string{}; }};
}

void addBrakes(table &All)
{
	All["BrakeLevelSet"] = {"position|bh_*", [](call const &c) {
		                        c.physics.BrakeLevelSet(numberOf(c.given.word(0), &c.physics));
		                        return std::string{};
	                        }};
	All["BrakeLevelAdd"] = {"number", [](call const &c) { return told(c.physics.BrakeLevelAdd(c.given.number(0))); }};
	All["IncLocalBrakeLevel"] = stepped(&Vehicle::IncLocalBrakeLevel);
	All["DecLocalBrakeLevel"] = stepped(&Vehicle::DecLocalBrakeLevel);
	All["IncManualBrakeLevel"] = stepped(&Vehicle::IncManualBrakeLevel);
	All["DecManualBrakeLevel"] = stepped(&Vehicle::DecManualBrakeLevel);
	All["IncDynamicBrakeLevel"] = stepped(&Vehicle::IncDynamicBrakeLevel);
	All["DecDynamicBrakeLevel"] = stepped(&Vehicle::DecDynamicBrakeLevel);
	All["DynamicBrakeLevelSet"] = {"number", [](call const &c) { return told(c.physics.DynamicBrakeLevelSet(c.given.number(0))); }};
	All["DynamicBrakeSwitch"] = switched(&Vehicle::DynamicBrakeSwitch);
	All["EpFuseSwitch"] = switched(&Vehicle::EpFuseSwitch);
	All["SpringBrakeActivate"] = switched(&Vehicle::SpringBrakeActivate);
	All["SpringBrakeShutOff"] = switched(&Vehicle::SpringBrakeShutOff);
	All["SpringBrakeRelease"] = plain(&Vehicle::SpringBrakeRelease);
	All["ReleaseSpringBrake"] = plain(&Vehicle::ReleaseSpringBrake);
	All["PulleeModeSwitch"] = switched(&Vehicle::PulleeModeSwitch);
	All["AlarmChainSwitch"] = switched(&Vehicle::AlarmChainSwitch);
	All["RadiostopSwitch"] = switched(&Vehicle::RadiostopSwitch);
	All["AntiSlippingButton"] = plain(&Vehicle::AntiSlippingButton);
	All["BrakeReleaser"] = stepped(&Vehicle::BrakeReleaser);
	All["UniversalBrakeButton"] = {"button state", [](call const &c) { return told(c.physics.UniversalBrakeButton(c.given.integer(0), c.given.integer(1))); }};
	All["SwitchEPBrake"] = stepped(&Vehicle::SwitchEPBrake);
	All["BrakeDelaySwitch"] = {"bdelay_*", [](call const &c) { return told(c.physics.BrakeDelaySwitch(static_cast<int>(numberOf(c.given.word(0))))); }};
	All["IncBrakeMult"] = plain(&Vehicle::IncBrakeMult);
	All["DecBrakeMult"] = plain(&Vehicle::DecBrakeMult);
	All["SetBrakeOperatingMode"] = {"number", [](call const &c) { c.physics.SetBrakeOperatingMode(c.given.integer(0)); return std::string{}; }};
}

void addSupply(table &All)
{
	All["BatterySwitch"] = switched(&Vehicle::BatterySwitch);
	All["CabActivisation"] = {"[enforce]", [](call const &c) { return told(c.physics.CabActivisation(c.given.has(0) && c.given.state(0))); }};
	All["CabDeactivisation"] = {"[enforce]", [](call const &c) { return told(c.physics.CabDeactivisation(c.given.has(0) && c.given.state(0))); }};
	All["MainSwitch"] = switched(&Vehicle::MainSwitch);
	All["ConverterSwitch"] = switched(&Vehicle::ConverterSwitch);
	All["CompressorSwitch"] = switched(&Vehicle::CompressorSwitch);
	All["ChangeCompressorPreset"] = stepped(&Vehicle::ChangeCompressorPreset);
	All["HeatingSwitch"] = switched(&Vehicle::HeatingSwitch);
	All["FuseOn"] = {"[range]", [](call const &c) { return told(c.physics.FuseOn(c.given.range(0))); }};
	All["RelayReset"] = stepped(&Vehicle::RelayReset);
	All["UniversalResetButton"] = stepped(&Vehicle::UniversalResetButton);
	All["OperatePantographsValve"] = {"enable|disable [range]", [](call const &c) { return told(c.physics.OperatePantographsValve(stateOf(c.given.word(0)), c.given.range(1))); }};
	All["OperatePantographValve"] = {"front|rear enable|disable [range]",
	                                 [](call const &c) { return told(c.physics.OperatePantographValve(c.given.end(0), stateOf(c.given.word(1)), c.given.range(2))); }};
	All["DropAllPantographs"] = switched(&Vehicle::DropAllPantographs);
	All["PantographCompressor"] = {"on|off (pantographAir.SwitchCompressor)", [](call const &c) { c.physics.pantographAir.SwitchCompressor(c.given.state(0)); return std::string{}; }};
	All["PantographsToMainReservoir"] = {"on|off (pantographAir.ConnectToMainReservoir)",
	                                     [](call const &c) { c.physics.pantographAir.ConnectToMainReservoir(c.given.state(0)); return std::string{}; }};
	All["WaterPumpBreakerSwitch"] = switched(&Vehicle::WaterPumpBreakerSwitch);
	All["WaterPumpSwitch"] = switched(&Vehicle::WaterPumpSwitch);
	All["WaterHeaterBreakerSwitch"] = switched(&Vehicle::WaterHeaterBreakerSwitch);
	All["WaterHeaterSwitch"] = switched(&Vehicle::WaterHeaterSwitch);
	All["WaterCircuitsLinkSwitch"] = switched(&Vehicle::WaterCircuitsLinkSwitch);
	All["FuelPumpSwitch"] = switched(&Vehicle::FuelPumpSwitch);
	All["OilPumpSwitch"] = switched(&Vehicle::OilPumpSwitch);
	All["MotorBlowersSwitch"] = {"on|off front|rear [range]", [](call const &c) { return told(c.physics.MotorBlowersSwitch(c.given.state(0), c.given.end(1), c.given.range(2))); }};
	All["MotorBlowersSwitchOff"] = {"on|off front|rear [range]",
	                                [](call const &c) { return told(c.physics.MotorBlowersSwitchOff(c.given.state(0), c.given.end(1), c.given.range(2))); }};
	All["CompartmentLightsSwitch"] = switched(&Vehicle::CompartmentLightsSwitch);
	All["GensetSwitch"] = switched(&Vehicle::GensetSwitch);
	All["TractionModeSwitch"] = {"catenary|genset", [](call const &c) {
		                             return told(c.physics.TractionModeSwitch(c.given.word(0) == "genset" ? Vehicle::traction_mode::genset : Vehicle::traction_mode::catenary));
	                             }};
	All["PermitDoors"] = {"left|right on|off [range]", [](call const &c) { return told(c.physics.PermitDoors(sideOf(c.given.word(0)), c.given.state(1), c.given.range(2))); }};
	All["OperateDoors"] = {"left|right on|off [range]", [](call const &c) { return told(c.physics.OperateDoors(sideOf(c.given.word(0)), c.given.state(1), c.given.range(2))); }};
	All["LockDoors"] = switched(&Vehicle::LockDoors);
	All["PermitDoorStep"] = switched(&Vehicle::PermitDoorStep);
	All["signal_departure"] = switched(&Vehicle::signal_departure);
}

void addTrain(table &All)
{
	All["Dettach"] = {"front|rear", [](call const &c) { return told(c.physics.Dettach(NumberOf(c.given.end(0)))); }};
	All["Attach"] = {"front|rear bits: with the neighbour on that end", [](call const &c) {
		                 auto const end{c.given.end(0)};
		                 auto const &neighbour{c.physics.Neighbours[end]};
		                 if (neighbour.vehicle == nullptr)
		                 {
			                 return told(false);
		                 }
		                 return told(c.physics.Attach(NumberOf(end), neighbour.vehicle_end, neighbour.vehicle->physics, CouplingSet::FromBits(c.given.integer(1))));
	                 }};
	// not an operation of the driver, but a condition of the experiment
	All["FillPipe"] = {"pressure [bar]", [](call const &c) {
		                   c.physics.brakePipe.reservoir->CreatePress(c.given.number(0));
		                   c.physics.brakePipe.SetPressure(c.given.number(0));
		                   return std::string{};
	                   }};
	All["FillMainPipe"] = {"pressure [bar]", [](call const &c) {
		                       c.physics.mainPipe.reservoir->CreatePress(c.given.number(0));
		                       c.physics.mainPipe.SetPressure(c.given.number(0));
		                       return std::string{};
	                       }};
	All["FillMainReservoir"] = {"pressure [bar]", [](call const &c) {
		                            c.physics.air.Fill(c.given.number(0) * c.physics.air.config.mainReservoirVolume);
		                            return std::string{};
	                            }};
	All["ForceEmptiness"] = {"the distributor emptied", [](call const &c) { c.physics.brakes.distributor->ForceEmptiness(); return std::string{}; }};
	All["SetBrakeStatus"] = {"number", [](call const &c) { c.physics.brakes.distributor->SetBrakeStatus(c.given.integer(0)); return std::string{}; }};
	All["dizel_HeatSet"] = {"temperature", [](call const &c) { c.physics.dizel_HeatSet(static_cast<float>(c.given.number(0))); return std::string{}; }};
}

table const &all()
{
	static table const made{[] {
		table result;
		addDriving(result);
		addBrakes(result);
		addSupply(result);
		addTrain(result);
		return result;
	}()};
	return made;
}
} // namespace

std::string const &arguments::word(std::size_t const Index) const
{
	if (Index >= words.size())
	{
		throw std::runtime_error("too few arguments");
	}
	return words[Index];
}

double arguments::number(std::size_t const Index) const
{
	return numberOf(word(Index));
}

bool arguments::state(std::size_t const Index) const
{
	return numberOf(word(Index)) != 0.0;
}

VehicleEnd arguments::end(std::size_t const Index) const
{
	auto const &text{word(Index)};
	if (text != "front" && text != "rear")
	{
		throw std::runtime_error("neither front nor rear: " + text);
	}
	return text == "front" ? VehicleEnd::front : VehicleEnd::rear;
}

range_t arguments::range(std::size_t const Index) const
{
	if (false == has(Index) || words[Index] == "consist")
	{
		return range_t::consist;
	}
	if (words[Index] == "local")
	{
		return range_t::local;
	}
	if (words[Index] == "unit")
	{
		return range_t::unit;
	}
	throw std::runtime_error("no such range: " + words[Index]);
}

double numberOf(std::string_view const Word, physics::Vehicle const *const Physics)
{
	static std::map<std::string, double, std::less<>> const words{
	    {"on", 1.0},
	    {"off", 0.0},
	    {"bdelay_G", bdelay_G},
	    {"bdelay_P", bdelay_P},
	    {"bdelay_R", bdelay_R},
	    {"bdelay_M", bdelay_M},
	};
	static std::map<std::string, int, std::less<>> const functions{
	    {"bh_MIN", bh_MIN}, {"bh_MAX", bh_MAX}, {"bh_FS", bh_FS}, {"bh_RP", bh_RP},   {"bh_NP", bh_NP},   {"bh_MB", bh_MB},
	    {"bh_FB", bh_FB},   {"bh_EB", bh_EB},   {"bh_EPR", bh_EPR}, {"bh_EPN", bh_EPN}, {"bh_EPB", bh_EPB},
	};
	if (auto const found{words.find(Word)}; found != words.end())
	{
		return found->second;
	}
	if (auto const found{functions.find(Word)}; found != functions.end() && Physics != nullptr)
	{
		return Physics->brakes.driverValve->GetPos(found->second);
	}
	double value{0.0};
	if (auto const [end, error]{std::from_chars(Word.data(), Word.data() + Word.size(), value)}; error != std::errc{} || end != Word.data() + Word.size())
	{
		throw std::runtime_error("not a number: " + std::string{Word});
	}
	return value;
}

std::string operate(world &World, world::item &Item, std::string const &Operation, arguments const &Arguments)
{
	auto const found{all().find(Operation)};
	if (found == all().end())
	{
		throw std::runtime_error("no operation " + Operation);
	}
	return found->second.run({*Item.physics, Arguments, World, Item});
}

std::vector<std::string> operations()
{
	std::vector<std::string> result;
	for (auto const &[name, operation] : all())
	{
		result.push_back(name + (operation.arguments.empty() ? "" : " " + operation.arguments));
	}
	return result;
}
} // namespace reference
