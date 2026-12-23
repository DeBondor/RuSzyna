// SPDX-License-Identifier: MPL-2.0
// The side of the original in the comparison of differential.rs: the same dice, the same states, the same calls. It is no
// part of the crate. Built with the headers and the objects of the original (see tools/cpp-reference), with
// -fno-access-control as it sets private fields, and run in the folder of the definitions differential.rs wrote, it prints
// the number of the letters and the hash of what every train left. A number as an argument writes the text of that train.
#include "stdafx.h"

#include <cmath>
#include <cstdint>
#include <cstring>
#include <format>
#include <fstream>
#include <iostream>
#include <iterator>
#include <memory>

#include "physics/vehicle.h"
#include "utilities/Globals.h"
#include "vehicle/fieldshunting.h"

namespace
{

struct Dice
{
	std::uint64_t state;
	double health{1.0};
	std::uint64_t next()
	{
		state += 0x9E3779B97F4A7C15ULL;
		auto z{state};
		z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9ULL;
		z = (z ^ (z >> 27)) * 0x94D049BB133111EBULL;
		return z ^ (z >> 31);
	}
	int below(int const count) { return count > 0 ? static_cast<int>(next() % static_cast<std::uint64_t>(count)) : 0; }
	double unit() { return static_cast<double>(next() >> 11) * 0x1p-53; }
	bool coin() { return below(2) == 1; }
	bool good() { return unit() < health; }
	bool bad() { return !good(); }
	// a value of a range, its ends often
	double mixed(double const low, double const high)
	{
		switch (below(4))
		{
		case 0: return low;
		case 1: return high;
		default: return low + (high - low) * unit();
		}
	}
	double rarely(double const low, double const high) { return coin() ? mixed(low, high) : 0.0; }
};

struct Text
{
	std::string text;
	void add(double const value)
	{
		if (std::isnan(value))
			text += "nan ";
		else if (value == 0.0)
			text += "0 ";
		else if (std::abs(value) < 1e15 && value == std::trunc(value))
			text += std::format("{} ", static_cast<std::int64_t>(value));
		else
		{
			std::uint64_t bits;
			std::memcpy(&bits, &value, sizeof bits);
			text += std::format("{:016x} ", bits);
		}
	}
	template <typename... Values> void all(Values const... values) { (add(static_cast<double>(values)), ...); }
};

using Vehicle = physics::Vehicle;

void set_valve(physics::basic_valve &valve, Dice &dice)
{
	valve.is_enabled = dice.coin();
	valve.is_disabled = dice.coin();
	valve.is_active = dice.coin();
}

void set_controllers(Vehicle &v, Dice &dice)
{
	v.mainCtrlPos = dice.below(v.MainCtrlPosNo + 1);
	v.scndCtrlPos = dice.coin() ? 0 : dice.below(v.scndCtrlPosNo + 1);
	v.MainCtrlActualPos = dice.coin() ? v.mainCtrlPos : dice.below(v.MainCtrlPosNo + 1);
	v.ScndCtrlActualPos = dice.coin() ? v.scndCtrlPos : dice.below(4);
	v.DirActive = dice.below(3) - 1;
	int const cabs[]{-1, 0, 1, 1};
	v.CabActive = cabs[dice.below(4)];
	v.cabOccupied = cabs[dice.below(4)];
	v.cabMaster = dice.good();
	// the original never comes back from a train brake on the controller of a cab nobody drives from
	if (v.UniCtrlIntegratedBrakePNCtrl && v.CabActive == 0)
		v.cabOccupied = 1;
	v.DirAbsolute = v.DirActive * v.CabActive;
	v.delayCtrlFlag = dice.coin();
	v.autoRelayFlag = dice.coin();
	v.ShuntMode = dice.bad();
	v.eimic = dice.rarely(-1.0, 1.0);
	v.eimicReal = dice.mixed(-1.0, 1.0);
	v.eimicAnalog = dice.rarely(0.0, 1.0);
	v.eimic_step_progress = dice.rarely(0.0, 0.1);
	v.eim_localbrake = dice.mixed(0.0, 1.0);
	auto &unit{v.SpeedCtrlUnit};
	unit.IsActive = dice.coin();
	unit.ManualStateOverride = dice.coin();
	unit.BrakeIntervention = dice.coin();
	unit.BrakeInterventionBraking = dice.coin();
	unit.BrakeInterventionUnbraking = dice.coin();
	unit.Standby = dice.coin();
	unit.Parking = dice.coin();
	unit.DesiredPower = dice.mixed(0.0, 1.0);
	v.SpeedCtrlValue = dice.mixed(0.0, 160.0);
	v.eimicSpeedCtrlValue = dice.mixed(-1.0, 1.0);
	v.eimicSpeedCtrlIntegral = dice.mixed(-1.0, 1.0);
	v.pulleeMode = dice.bad();
}

void set_circuit(Vehicle &v, Dice &dice)
{
	v.lineBreaker.closed = dice.coin();
	v.lineBreaker.initCountdown = dice.mixed(-0.1, 0.5);
	v.lineContactors.closed = dice.coin();
	v.lineContactors.forcedOpen = dice.bad();
	v.lineContactors.lastSwitchTime = dice.mixed(0.0, 3.0);
	v.protection.noVoltage = dice.good();
	v.protection.overvoltage = dice.good();
	v.protection.ground = dice.good();
	v.protection.pressureSwitch = dice.coin();
	v.protection.pipeTripped = dice.coin();
	v.Im = dice.mixed(-300.0, 300.0);
	v.Itot = dice.mixed(-1000.0, 1000.0);
	v.TotalCurrent = dice.mixed(0.0, 200.0);
	v.imin = dice.coin() ? v.IminHi : v.IminLo;
	v.Imax = dice.coin() ? v.imaxHi : v.imaxLo;
	v.EngineVoltage = dice.mixed(0.0, 3000.0);
	v.ResistorsFlag = dice.coin();
	v.FuseFlag = dice.bad();
	v.enrot = dice.mixed(-20.0, 30.0);
	for (auto &blower : v.MotorBlowers)
	{
		blower.is_enabled = dice.coin();
		blower.is_disabled = dice.bad();
		blower.is_active = dice.coin();
	}
	if (v.EngineType == TEngineType::ElectricInductionMotor)
	{
		v.inductionMotor.state.lineCurrent = dice.mixed(-200.0, 200.0);
		v.inductionMotor.forceShare = dice.mixed(-0.2, 1.2);
	}
}

// the faults alone, with the delays SetEquipmentFaults() makes of them: what else it switches is not to be compared here
void set_faults(Vehicle &v, EquipmentFaultSet const faults, double const (&delays)[3])
{
	constexpr double offset{100000001};
	v.equipmentFaults = faults;
	v.initialCtrlDelay = faults.HasAll(EquipmentFault::control) ? delays[0] + offset : delays[0];
	v.CtrlDelay = faults.HasAll(EquipmentFault::camshaft) ? delays[1] + offset : delays[1];
	v.CtrlDownDelay = faults.HasAll(EquipmentFault::camshaft) ? delays[2] + offset : delays[2];
}

void set_surroundings(Vehicle &v, Dice &dice, double const (&delays)[3])
{
	v.brakePipe.SetPressure(dice.mixed(2.0, 5.4));
	v.mainPipe.SetPressure(dice.mixed(0.0, 9.0));
	v.brakes.cylinderPressure = dice.mixed(0.0, 4.0);
	v.brakes.controlReservoirPressure = dice.mixed(0.0, 5.0);
	v.brakes.electrodynamic.on = dice.coin();
	v.brakes.spring.isActive = dice.bad();
	v.brakes.pipeLock.locked = dice.bad();
	v.brakes.SetIndependentPosition(dice.rarely(0.0, 1.0));
	v.air.SetPressureForTest(dice.mixed(0.0, 9.0));
	v.Vel = dice.rarely(0.0, 160.0);
	v.LastSwitchingTime = dice.mixed(0.0, 3.0);
	v.DamageFlag = DamageSet::FromBits(dice.good() ? 0 : 0x80);
	auto const fault{1 << dice.below(6)};
	set_faults(v, EquipmentFaultSet::FromBits(dice.good() ? 0 : fault), delays);
	v.Doors.instances[VehicleSide::left].open_permit = dice.bad();
	v.Doors.instances[VehicleSide::right].open_permit = dice.bad();
	v.diesel.startupRequested = dice.bad();
	v.WaterPump.is_enabled = dice.coin();
	v.WaterPump.is_active = dice.coin();
	v.FuelPump.is_enabled = dice.coin();
	v.FuelPump.is_active = dice.coin();
}

void set_electrics(Vehicle &v, Dice &dice)
{
	auto &low{v.lowVoltage};
	low.batteryOn = dice.good();
	low.batteryVoltage = low.config.nominalBatteryVoltage * dice.mixed(0.6, 1.0);
	low.power110vAvailable = dice.coin();
	low.power24vAvailable = dice.good();
	low.power24vVoltage = low.power24vAvailable ? low.batteryVoltage : 0.0;
	auto &converter{v.converter};
	converter.allow = dice.coin();
	converter.allowLocal = dice.good();
	converter.running = dice.coin();
	converter.overloaded = dice.bad();
	converter.startDelayTimer = dice.rarely(0.0, 0.3);
	for (auto &pantograph : v.pantographs)
	{
		set_valve(pantograph.valve, dice);
		pantograph.is_active = dice.coin();
	}
	auto &air{v.pantographAir};
	set_valve(air.valve, dice);
	air.volume = dice.mixed(0.05, 0.6);
	air.pressure = dice.mixed(3.0, 5.0);
	air.compressorRunning = dice.coin();
	air.connectedToMainReservoir = dice.coin();
	air.pressureSwitchActive = dice.coin();
	air.pressureLockActive = dice.bad();
	v.pantographCircuit.SetSupplyVoltage(dice.rarely(0.0, 3600.0));
	v.pantographCircuit.SetAllDown(dice.bad());
	auto &genset{v.Genset};
	genset.is_enabled = dice.coin();
	genset.is_disabled = dice.bad();
	genset.is_active = dice.coin();
	genset.is_cranking = dice.coin();
	genset.timer = dice.mixed(0.0, 10.0);
	genset.target = dice.mixed(0.0, 30.0);
	genset.fuel_level = dice.mixed(0.0, 0.001);
	genset.fault = dice.bad() ? physics::genset_device::fault_t::fuel : physics::genset_device::fault_t::none;
	genset.revolutions = dice.mixed(0.0, 30.0);
	genset.voltage = dice.mixed(0.0, 3000.0);
	genset.output = dice.mixed(0.0, 500.0);
	genset.fuel_flow = dice.mixed(0.0, 100.0);
	genset.fuel_used = dice.mixed(0.0, 10.0);
	auto const on_genset{dice.coin()};
	v.tractionModeSetting = genset.fitted() && on_genset ? Vehicle::traction_mode::genset : Vehicle::traction_mode::catenary;
	v.PowerCircuits[0].second = dice.mixed(0.0, 20.0);
	v.PowerCircuits[1].second = dice.mixed(0.0, 20.0);
	v.trainHeating.on = dice.coin();
	v.trainHeating.allow = dice.coin();
	v.HeatingPowerSource.EngineGenerator.voltage = dice.mixed(-3000.0, 3000.0);
	v.litLights[VehicleEnd::front] = dice.below(128);
	v.litLights[VehicleEnd::rear] = dice.below(128);
	v.modernDimmerPosition = dice.below(5) - 1;
	auto &lights{v.CompartmentLights};
	lights.is_enabled = dice.coin();
	lights.is_disabled = dice.coin();
	lights.is_active = dice.coin();
	lights.dimming = dice.coin() ? 1.0f : 0.5f;
	for (auto &coupler : v.Couplers)
		for (auto *power : {&coupler.power_high, &coupler.power_110v, &coupler.power_24v})
		{
			power->current = dice.mixed(0.0, 50.0);
			power->voltage = dice.mixed(0.0, 3000.0);
			power->is_local = dice.coin();
			power->is_live = dice.coin();
		}
}

void set_vehicle(Vehicle &v, Dice &dice, double const (&delays)[3])
{
	double const healths[]{0.5, 0.9, 0.98, 1.0};
	dice.health = healths[dice.below(4)];
	set_controllers(v, dice);
	set_circuit(v, dice);
	set_surroundings(v, dice, delays);
	set_electrics(v, dice);
	v.CommandIn = {};
	v.soundFlag = 0;
}

void write_controllers(Vehicle &v, Text &text)
{
	text.all(v.mainCtrlPos, v.scndCtrlPos, v.MainCtrlActualPos, v.ScndCtrlActualPos, v.DirActive, v.DirAbsolute, v.delayCtrlFlag, v.autoRelayFlag, v.ShuntMode);
	text.all(v.eimic, v.eimicReal, v.eimic_step_progress, v.eim_localbrake);
	auto const &unit{v.SpeedCtrlUnit};
	text.all(unit.IsActive, unit.Standby, unit.Parking, unit.BrakeInterventionBraking, unit.BrakeInterventionUnbraking, unit.DesiredPower, v.SpeedCtrlValue, v.eimicSpeedCtrlValue,
	         v.eimicSpeedCtrlIntegral);
}

void write_circuit(Vehicle &v, Text &text)
{
	text.all(v.lineBreaker.closed, v.lineBreaker.initCountdown, v.lineContactors.closed, v.lineContactors.lastSwitchTime);
	text.all(v.protection.noVoltage, v.protection.overvoltage, v.protection.ground, v.protection.pressureSwitch, v.protection.pipeTripped);
	text.all(v.Im, v.Itot, v.TotalCurrent, v.ResistorsFlag, v.brakes.electrodynamic.on, v.brakes.HandlePosition(), v.air.compressor.allow, v.LastSwitchingTime);
	text.all(v.diesel.startupRequested, v.WaterPump.is_active, v.FuelPump.is_active, v.diesel.fill);
	text.all(v.FuseFlag, v.lineContactors.forcedOpen, v.MotorBlowers[VehicleEnd::front].is_active, v.MotorBlowers[VehicleEnd::rear].is_active);
	auto const sounds{v.soundFlag};
	text.all((sounds & sound::relay) != 0, (sounds & sound::parallel) != 0, (sounds & sound::shuntfield) != 0, (sounds & sound::loud) != 0);
	v.soundFlag = 0;
}

void write_electrics(Vehicle &v, Text &text)
{
	auto const &low{v.lowVoltage};
	text.all(low.batteryOn, low.batteryVoltage, low.power110vAvailable, low.power24vAvailable, low.power24vVoltage);
	text.all(v.converter.allow, v.converter.allowLocal, v.converter.running, v.converter.overloaded, v.converter.startDelayTimer);
	for (auto const &pantograph : v.pantographs)
		text.all(pantograph.valve.is_enabled, pantograph.valve.is_disabled, pantograph.valve.is_active, pantograph.is_active);
	auto const &air{v.pantographAir};
	text.all(air.valve.is_enabled, air.valve.is_disabled, air.valve.is_active, air.volume, air.pressure, air.compressorRunning, air.pressureSwitchActive, air.pressureLockActive,
	         v.pantographCircuit.AllDown());
	auto const &genset{v.Genset};
	text.all(genset.is_enabled, genset.is_active, genset.is_cranking, genset.timer, genset.target, genset.fuel_level, genset.fault == physics::genset_device::fault_t::fuel, genset.revolutions,
	         genset.voltage, genset.output, genset.fuel_flow, genset.fuel_used);
	text.all(v.PowerCircuits[0].first, v.PowerCircuits[0].second, v.PowerCircuits[1].first, v.PowerCircuits[1].second);
	text.all(v.trainHeating.on, v.trainHeating.allow, v.HeatingPowerSource.EngineGenerator.voltage);
	text.all(v.modernDimmerPosition, v.CompartmentLights.is_enabled, v.CompartmentLights.is_disabled, v.CompartmentLights.is_active, v.CompartmentLights.intensity);
	for (auto const &coupler : v.Couplers)
		for (auto const *power : {&coupler.power_high, &coupler.power_110v, &coupler.power_24v})
			text.all(power->current, power->voltage, power->is_local, power->is_live);
}

range_t scope(Dice &dice)
{
	range_t const scopes[]{range_t::local, range_t::unit, range_t::consist};
	return scopes[dice.below(3)];
}

double control(Vehicle &v, Dice &dice, Text &text, int const what, double const dt)
{
	int const speeds[]{1, 1, 1, 2, 3, 0};
	switch (what)
	{
	case 0: return v.IncMainCtrl(speeds[dice.below(6)]);
	case 1: return v.DecMainCtrl(speeds[dice.below(6)]);
	case 2: return v.IncScndCtrl(speeds[dice.below(6)]);
	case 3: return v.DecScndCtrl(speeds[dice.below(6)]);
	case 4: return v.AutoRelaySwitch(dice.coin());
	case 5: return v.AutoRelayCheck();
	case 6: return v.MotorConnectorsCheck();
	case 7:
		// a vehicle without a controller gets a demand which isn't a number, 0 by 0
		if (v.MainCtrlPosNo > 0)
			v.CheckEIMIC(dt);
		return 0.0;
	case 8: v.CheckSpeedCtrl(dt); return 0.0;
	case 9: return v.SpeedCtrlSwitch(dice.coin());
	case 10: v.SpeedCtrlButton(dice.below(10)); return 0.0;
	case 11: v.SpeedCtrlInc(); return 0.0;
	case 12: v.SpeedCtrlDec(); return 0.0;
	case 13: return v.SpeedCtrlPowerInc();
	case 14: return v.SpeedCtrlPowerDec();
	case 15:
	{
		text.all(v.IsMainCtrlNoPowerPos(), v.IsMainCtrlActualNoPowerPos(), v.IsMainCtrlMaxPowerPos(), v.MainCtrlNoPowerPos(), v.MainCtrlPowerPos(), v.IsMainCtrlEmergencyPos(), v.MainCtrlPosForCoupled(),
		         v.IsScndCtrlLockedByMainCtrl(), v.GetVirtualScndPos(), v.IsScndCtrlNoPowerPos(), v.IsScndCtrlMaxPowerPos());
		text.all(fieldshunting::diesel_electric(v.autoRelayType, v.fieldShuntSwitch, v.autoRelayFlag), v.initialCtrlDelay, v.CtrlDelay, v.CtrlDownDelay);
		auto disconnector{v.motorDisconnector};
		disconnector.Switch(dice.coin());
		auto const position{dice.below(v.MainCtrlPosNo + 1)};
		auto const &row{disconnector.RowOf(position)};
		// only a diesel-electric with the disconnector has the rows of both lists put together
		if (v.EngineType == TEngineType::DieselElectric && (v.motorDisconnector.IsAvailable() || v.motorDisconnector.HasRows()))
			text.all(disconnector.IsOn(), disconnector.PoweredAxles(), disconnector.GeneratorPosition(position), row.rpm, row.genPower, row.umax, row.imax);
		return 0.0;
	}
	default: return 0.0;
	}
}

double electrics(Vehicle &v, Dice &dice, Text &text, int const what, double const dt)
{
	switch (what)
	{
	case 0: v.UpdatePantVolume(dt); return 0.0;
	case 1: v.PantPressureSwitchCheck(); return 0.0;
	case 2: v.UpdateBatteryVoltage(dt); return 0.0;
	case 3: v.MainsCheck(dt); return 0.0;
	case 4: v.LowVoltagePowerCheck(dt); return 0.0;
	case 5: v.PowerCouplersCheck(dt, Coupling::highVoltage); return 0.0;
	case 6: v.PowerCouplersCheck(dt, Coupling::power110v); return 0.0;
	case 7: v.PowerCouplersCheck(dt, Coupling::power24v); return 0.0;
	case 8: v.ConverterCheck(dt); return 0.0;
	case 9: v.HeatingCheck(dt); return 0.0;
	case 10: v.PantographsCheck(dt); return 0.0;
	case 11: v.GensetCheck(dt); return 0.0;
	case 12: v.LightsCheck(dt); return 0.0;
	case 13: { auto const on{dice.coin()}; return v.BatterySwitch(on, scope(dice)); }
	case 14: { auto const on{dice.coin()}; return v.CompartmentLightsSwitch(on, scope(dice)); }
	case 15: { auto const on{dice.coin()}; return v.CompartmentLightsSwitchOff(on, scope(dice)); }
	case 16: { auto const on{dice.coin()}; return v.MainSwitch(on, scope(dice)); }
	case 17: { auto const on{dice.coin()}; return v.ConverterSwitch(on, scope(dice)); }
	case 18: { auto const on{dice.coin()}; return v.HeatingSwitch(on, scope(dice)); }
	case 19: { auto const on{dice.coin()}; return v.GensetSwitch(on, scope(dice)); }
	case 20: return v.GensetFuel(dice.mixed(-10.0, 1000.0));
	case 21: { auto const operation{static_cast<operation_t>(dice.below(7))}; return v.OperatePantographsValve(operation, scope(dice)); }
	case 22:
	{
		auto const end{dice.coin() ? VehicleEnd::rear : VehicleEnd::front};
		auto const operation{static_cast<operation_t>(dice.below(7))};
		return v.OperatePantographValve(end, operation, scope(dice));
	}
	case 23: { auto const on{dice.coin()}; return v.DropAllPantographs(on, scope(dice)); }
	case 24: return v.stepDimmerPosition(dice.below(5) - 2);
	case 25:
	{
		text.all(v.GetTrainsetVoltage(Coupling::highVoltage), v.GetTrainsetVoltage(Coupling::heating), v.GetTrainsetVoltage(Coupling::power110v), v.GetTrainsetVoltage(Coupling::power24v),
		         v.GetTrainsetVoltage(Coupling::power110v | Coupling::power24v), v.GetTrainsetHighVoltage());
		text.all(v.TractionSourceVoltage(), v.TractionSupplyVoltage(), v.TractionSupplyMinVoltage(), v.GensetTractionPowerLimit(), v.EnginePowerSourceVoltage(), v.MainCircuitPowered(),
		         v.CatenaryCurrent(), v.IsVehicleEIMBrakingFactor(), v.EmergencyBrakeHoldsMainOff());
		auto const &genset{v.Genset};
		text.all(genset.available_power(), genset.has_fuel(), genset.fuel_reserve(), genset.load(), genset.sound_rpm(), genset.sound_share(), genset.rise(), genset.smoke_fill(), genset.smoke_load());
		auto const position{v.currentDimPosition()};
		text.all(position.isOff, position.isDimmed, position.isHighBeam);
		for (auto preset = -1; preset < 6; ++preset)
		{
			auto const light{v.LightsPresetCabLight(preset)};
			text.all(light.has_value(), light && light->light, light && light->dim);
		}
		return 0.0;
	}
	default: return 0.0;
	}
}

std::string read_all(std::string const &path)
{
	std::ifstream input{path, std::ios::binary};
	if (!input)
	{
		std::cerr << "no " << path << "\n";
		std::exit(1);
	}
	return {std::istreambuf_iterator<char>{input}, std::istreambuf_iterator<char>{}};
}

// as test::vehicle of tests/unit/vehicle.cpp puts one down
std::unique_ptr<Vehicle> placed(int const number, std::string const &name)
{
	auto vehicle{std::make_unique<Vehicle>(0.0, "test", name, 1)};
	if (!vehicle->LoadFIZ_Text(read_all(std::format("{:03}.txt", number))))
	{
		std::cerr << "doesn't load: " << number << "\n";
		std::exit(1);
	}
	vehicle->AssignLoad("", 0.f);
	vehicle->ComputeMass();
	vehicle->CheckLocomotiveParameters(false, 1);
	vehicle->SetMainCtrlPos(vehicle->MainCtrlNoPowerPos());
	vehicle->brakes.SetIndependentPosition(0.0);
	vehicle->brakes.SetHandlePosition(static_cast<int>(std::floor(vehicle->brakes.driverValve->GetPos(bh_NP))));
	vehicle->BrakeLevelSet(vehicle->brakes.HandlePosition());
	return vehicle;
}

std::string train_of(int const number, int const count, int const cases)
{
	std::unique_ptr<Vehicle> train[]{placed(number, "a"), placed(number, "b"), placed((number * 7 + 3) % count, "c")};
	auto const turned{number % 2 == 1};
	auto const first{CouplingSet::FromBits(3)};
	auto const faces{turned ? VehicleEnd::rear : VehicleEnd::front};
	train[0]->Attach(VehicleEnd::rear, VehicleEnd::front, train[1].get(), first, true, false);
	train[1]->Attach(VehicleEnd::front, VehicleEnd::rear, train[0].get(), first, true, false);
	train[1]->Attach(VehicleEnd::rear, faces, train[2].get(), first, true, false);
	train[2]->Attach(faces, VehicleEnd::rear, train[1].get(), first, true, false);

	double delays[3][3];
	for (auto index = 0; index < 3; ++index)
	{
		delays[index][0] = train[index]->initialCtrlDelay;
		delays[index][1] = train[index]->CtrlDelay;
		delays[index][2] = train[index]->CtrlDownDelay;
	}
	Dice dice{static_cast<std::uint64_t>(number)};
	Text text;
	for (auto index = 0; index < cases; ++index)
	{
		for (auto each = 0; each < 3; ++each)
			set_vehicle(*train[each], dice, delays[each]);
		auto const flags = [&dice] { return dice.coin() ? 0x7ff : 1 | dice.below(2048); };
		auto const front{CouplingSet::FromBits(flags())};
		auto const rear{CouplingSet::FromBits(flags())};
		train[0]->Couplers[VehicleEnd::rear].CouplingFlag = front;
		train[1]->Couplers[VehicleEnd::front].CouplingFlag = front;
		train[1]->Couplers[VehicleEnd::rear].CouplingFlag = rear;
		train[2]->Couplers[faces].CouplingFlag = rear;
		for (auto call = 0; call < 6; ++call)
		{
			auto const who{dice.below(3)};
			auto &vehicle{*train[who]};
			double const steps[]{0.01, 0.02, 0.05, 0.2};
			auto const dt{steps[dice.below(4)]};
			auto const what{dice.below(42)};
			text.text += std::format("#{}.{} {} {} ", index, call, what, who);
			auto const result{what < 16 ? control(vehicle, dice, text, what, dt) : electrics(vehicle, dice, text, what - 16, dt)};
			text.all(result);
			for (auto const &each : train)
			{
				text.text += "\n";
				write_controllers(*each, text);
				write_circuit(*each, text);
				write_electrics(*each, text);
			}
			text.text += "\n";
		}
	}
	return text.text;
}

std::uint64_t fnv(std::string const &text)
{
	std::uint64_t hash{1469598103934665603ULL};
	for (auto const letter : text)
	{
		hash ^= static_cast<unsigned char>(letter);
		hash *= 1099511628211ULL;
	}
	return hash;
}

} // namespace

int main(int const count, char const *const *const arguments)
{
	auto const definitions{std::stoi(read_all("count.txt"))};
	auto const cases{count > 2 ? std::stoi(arguments[2]) : 40};
	auto const only{count > 1 ? std::stoi(arguments[1]) : -1};
	std::string all;
	for (auto number = 0; number < definitions; ++number)
	{
		if (only >= 0 && number != only)
			continue;
		auto const text{train_of(number, definitions, cases)};
		if (only >= 0)
		{
			std::ofstream{std::format("{:03}.cpp.out", number), std::ios::binary} << text;
			return 0;
		}
		all += std::format("{:03} {} {:016x}\n", number, text.size(), fnv(text));
	}
	std::ofstream{"trains.cpp.out", std::ios::binary} << all;
	std::cout << std::format("{:016x}\n", fnv(all));
	return 0;
}
