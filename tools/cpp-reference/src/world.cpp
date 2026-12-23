// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp, vehicle/dynamic/update.cpp,
// vehicle/dynamic/movement.cpp, vehicle/dynamic/vehicletable.cpp, tests/unit/consist.cpp
#include "stdafx.h"
#include "world.h"

#include <format>

#include "physics/brakes.h"
#include "physics/vehiclecommand.h"
#include "utilities/Globals.h"
#include "utilities/parser.h"
#include "vehicle/DynObj.h"

namespace reference
{
namespace
{
TDynamicObject *objectOf(world::item &Item)
{
	return reinterpret_cast<TDynamicObject *>(Item.object.data());
}
} // namespace

void seedRandom(unsigned const Seed)
{
	Global.random_engine.seed(Seed);
	Global.local_random_engine.seed(Seed);
}

void loadWeights(std::string const &Installation)
{
	// application/application.cpp, init_data()
	cParser file{"load_weights.txt", cParser::buffer_FILE, Installation + "/data/"};
	cParser weights{file.getToken<std::string>(true, "{}"), cParser::buffer_TEXT};
	while (weights.getTokens(2))
	{
		std::pair<std::string, float> weight;
		weights >> weight.first >> weight.second;
		if (false == weight.first.empty())
		{
			weight.first.pop_back(); // the ':' of the key
		}
		simulation::Weights.emplace(weight.first, weight.second);
	}
}

std::unique_ptr<physics::Vehicle> loadVehicle(std::string const &Installation, std::string const &Path, std::string const &Name, double const Velocity, int const Cab)
{
	auto const slash{Path.rfind('/')};
	auto const folder{slash == std::string::npos ? std::string{} : Path.substr(0, slash + 1)};
	auto const type{slash == std::string::npos ? Path : Path.substr(slash + 1)};
	auto vehicle{std::make_unique<physics::Vehicle>(Velocity, type, Name, Cab)};
	// cpp:docs/st43_v1/st43 is a definition the sources of MaSzyna come with
	std::string const sources{"cpp:"};
	auto root{Installation + "/dynamic/" + folder};
	if (Path.starts_with(sources))
	{
		auto const *const place{std::getenv("RSZ_CPP_DIR")};
		root = std::string{place != nullptr ? place : "D:/maszyna-rust-plan/research/maszyna-staging"} + "/" + folder.substr(sources.size());
	}
	if (false == vehicle->LoadFIZ(root))
	{
		return nullptr;
	}
	return vehicle;
}

bool setUp(physics::Vehicle &Physics, vehicle_order const &Order)
{
	// TDynamicObject::Init(). `ready` is its driveractive, a velocity other than 0
	auto const velocity{Order.reversed ? -Order.speed : Order.speed};
	auto const cab{Order.cab};
	Physics.AssignLoad(Order.load, Order.loadAmount);
	Physics.ComputeMass();
	auto const fits{Physics.CheckLocomotiveParameters(Order.ready, (velocity > 0 ? 1 : -1) * cab)};
	Physics.SetMainCtrlPos(Physics.MainCtrlNoPowerPos());
	Physics.brakes.SetIndependentPosition(0.0);
	auto const handle = [&Physics](int const Function) { Physics.brakes.SetHandlePosition(static_cast<int>(std::floor(Physics.brakes.driverValve->GetPos(Function)))); };
	if (Order.ready)
	{
		handle(cab == 0 ? bh_NP : bh_RP);
		if (cab != 0 && Physics.brakes.config.localKind != TLocalBrake::ManualBrake && Order.speed < 1.0)
		{
			Physics.IncLocalBrakeLevel(LocalBrakePosNo);
			if (Physics.EIMCtrlEmergency())
			{
				Physics.DecLocalBrakeLevel(1);
			}
		}
	}
	else
	{
		handle(bh_NP);
	}
	Physics.BrakeLevelSet(Physics.brakes.HandlePosition());
	for (auto const setting : Order.brakeDelay)
	{
		switch (setting)
		{
		case 'G':
			Physics.BrakeDelaySwitch(bdelay_G);
			break;
		case 'P':
			Physics.BrakeDelaySwitch(bdelay_P);
			break;
		case 'R':
			Physics.BrakeDelaySwitch(bdelay_R);
			break;
		case 'M':
			Physics.BrakeDelaySwitch(bdelay_R);
			Physics.BrakeDelaySwitch(bdelay_R + bdelay_M);
			break;
		default:
			throw std::runtime_error(std::format("unknown brake setting '{}'", setting));
		}
	}
	return fits;
}

world::item &world::add(vehicle_order const &Order, std::string const &Installation)
{
	using enum VehicleEnd;
	auto added{std::make_unique<item>()};
	added->order = Order;
	added->physics = loadVehicle(Installation, Order.path, Order.name, Order.reversed ? -Order.speed : Order.speed, Order.cab);
	if (added->physics == nullptr)
	{
		throw std::runtime_error("the definition " + Order.path + ".fiz doesn't load");
	}
	auto &physics{*added->physics};
	if (false == setUp(physics, Order) && false == Order.permissive)
	{
		throw std::runtime_error("parameters mismatch in " + Order.path + ".fiz (add `permissive` to go on)");
	}
	added->object.resize(sizeof(TDynamicObject));
	objectOf(*added)->physics = &physics;
	if (items.empty())
	{
		physics.SetLoc(TLocation{0.0, 0.0, 0.0});
	}
	else
	{
		auto &last{*items.back()};
		added->position = last.position - 0.5 * (last.physics->Dim.L + physics.Dim.L) - Order.gap;
		physics.SetLoc(TLocation{added->position, 0.0, 0.0});
		if (auto const couplings{CouplingSet::FromBits(Order.coupling)}; false == couplings.Empty())
		{
			last.physics->Attach(NumberOf(last.behind()), NumberOf(added->ahead()), &physics, couplings, true, false);
			physics.Attach(NumberOf(added->ahead()), NumberOf(last.behind()), last.physics.get(), couplings, true, false);
		}
	}
	items.push_back(std::move(added));
	updateNeighbours();
	return *items.back();
}

void world::updateNeighbours()
{
	// TDynamicObject::update_neighbours()
	for (std::size_t i = 0; i < items.size(); ++i)
	{
		auto &own{*items[i]};
		for (auto const along : {true, false})
		{
			auto const end{along ? own.ahead() : own.behind()};
			auto &neighbour{own.physics->Neighbours[end]};
			if (along ? i == 0 : i + 1 == items.size())
			{
				neighbour = neighbour_data();
				continue;
			}
			auto &other{*items[along ? i - 1 : i + 1]};
			auto const otherEnd{along ? other.behind() : other.ahead()};
			auto const distance{physics::Vehicle::CouplerDist(own.physics.get(), other.physics.get()) - own.physics->Couplers[end].adapter_length - other.physics->Couplers[otherEnd].adapter_length};
			if (own.physics->Couplers[end].Connected == nullptr && distance > std::max(10.0, std::abs(own.physics->V())) + 40.0)
			{
				neighbour = neighbour_data();
				continue;
			}
			neighbour.vehicle = objectOf(other);
			neighbour.vehicle_end = NumberOf(otherEnd);
			neighbour.distance = static_cast<float>(distance);
			neighbour.other_length = other.physics->Dim.L;
		}
	}
}

TTrackShape world::shapeFor(item const &Item) const
{
	auto shape{around.shape};
	if (Item.order.reversed)
	{
		shape.dHtrack = -shape.dHtrack;
		shape.R = -shape.R;
		shape.dHrail = -shape.dHrail;
	}
	return shape;
}

TTrackParam world::trackFor(item const &Item) const
{
	// TDynamicObject::updateTrackParameters(), rails_on_track()
	auto track{around.track};
	if (around.ownCategory)
	{
		track.CategoryFlag = Item.physics->CategoryFlag != 0 ? Item.physics->CategoryFlag : 1;
	}
	track.Name = &m_trackname;
	track.friction_dry = around.trackFriction * Global.fFriction;
	auto const &settings{Global.physics_weather};
	if (false == settings.enabled || false == settings.adhesion || (track.CategoryFlag & 1) == 0)
	{
		track.friction = weather_physics::plain_friction(around.trackFriction, Global.fFriction, Global.FrictionWeatherFactor);
	}
	else
	{
		track.friction = track.friction_dry * std::min(1.0, weather_physics::adhesion_factor(settings, around.rails, track.snow, around.sinceWheels));
	}
	return track;
}

TWeatherParam world::weatherFor(item const &Item) const
{
	// TDynamicObject::weather_around()
	TWeatherParam weather;
	weather.temperature = Global.AirTemperature;
	weather.air_density = weather_physics::air_density(weather.temperature);
	if (false == Global.physics_weather.enabled)
	{
		return weather;
	}
	weather.rain = around.weather.rain;
	weather.snow = around.weather.snow;
	weather.wind_along = Item.heading() * around.weather.wind_along;
	weather.wind_across = around.weather.wind_across;
	return weather;
}

void world::drawVoltage(item &Item, double const Frame, TTractionParam &Traction) const
{
	auto &physics{*Item.physics};
	// a raised pantograph is at the wire at once: the game moves its arms (TDynamicObject::updateCurrentCollectors())
	physics.pantographCircuit.SetFrontVoltage(physics.pantographs[VehicleEnd::front].is_active ? around.voltage : 0.0);
	physics.pantographCircuit.SetRearVoltage(physics.pantographs[VehicleEnd::rear].is_active ? around.voltage : 0.0);
	// TDynamicObject::updateTractionVoltage()
	if (physics.EnginePowerSource.SourceType == TPowerSource::CurrentCollector)
	{
		Traction.TractionVoltage = std::max(std::abs(physics.pantographCircuit.RearVoltage()), std::abs(physics.pantographCircuit.FrontVoltage()));
		if (Traction.TractionVoltage > 0.0)
		{
			Item.withoutVoltage = 0.0;
		}
		else
		{
			Item.withoutVoltage += Frame;
			if (Item.withoutVoltage <= 0.2)
			{
				Traction.TractionVoltage = physics.pantographCircuit.SupplyVoltage();
			}
		}
	}
	else
	{
		Traction.TractionVoltage = 0.95 * physics.EnginePowerSource.MaxVoltage;
	}
	Traction.TractionFreq = 0;
	Traction.TractionMaxCurrent = 7500;
	Traction.TractionResistivity = 0.3;
	physics.pantographCircuit.SetSupplyVoltage(Traction.TractionVoltage);
}

void world::updateDriver(item &Item, double const Frame)
{
	// TDynamicObject::updateDriver(), without the AI
	using enum TEngineType;
	auto &physics{*Item.physics};
	{
		// GetEPP(): the pipe pressure of the vehicles the brake hose joins, by their lengths
		auto pressures{0.0};
		auto lengths{0.0};
		for (auto const end : VehicleEnds)
		{
			auto const *vehicle{&physics};
			auto side{end};
			for (int i = 0; i < 300 && vehicle != nullptr; ++i)
			{
				pressures += vehicle->brakePipe.Pressure() * vehicle->Dim.L;
				lengths += vehicle->Dim.L;
				auto const &coupler{vehicle->Couplers[side]};
				if (false == coupler.CouplingFlag.HasAll(Coupling::brakeHose))
				{
					break;
				}
				side = Opposite(static_cast<VehicleEnd>(coupler.ConnectedNr));
				vehicle = coupler.Connected;
			}
		}
		pressures -= physics.brakePipe.Pressure() * physics.Dim.L;
		lengths -= physics.Dim.L;
		physics.SetEquivalentPipePressure(static_cast<float>(pressures / lengths));
	}
	if ((physics.EngineType == DieselEngine || physics.EngineType == DieselElectric) && physics.EIMCtrlType > 0)
	{
		physics.CheckEIMIC(Frame);
		if (physics.SpeedCtrl())
		{
			physics.CheckSpeedCtrl(Frame);
		}
		physics.SetEimicReal(std::min(physics.eimic, physics.eimicSpeedCtrl()));
		physics.SendCtrlToNext(VehicleCommand::integratedController, physics.EimicReal(), physics.CabActive);
	}
	if (physics.EngineType == ElectricInductionMotor)
	{
		// TDynamicObject::distributeInductionBraking(): the vehicles joined by the control, from the end of the occupied cab
		auto const first{physics.CabOccupied() < 0 ? VehicleEnd::rear : VehicleEnd::front};
		auto const next = [](physics::Vehicle const *&Vehicle, VehicleEnd &Side) {
			auto const &coupler{Vehicle->Couplers[Side]};
			if (coupler.Connected == nullptr || false == coupler.CouplingFlag.HasAll(Coupling::control))
			{
				return false;
			}
			Side = Opposite(static_cast<VehicleEnd>(coupler.ConnectedNr));
			Vehicle = coupler.Connected;
			return true;
		};
		physics::Vehicle const *vehicle{&physics};
		auto side{first};
		for (int i = 0; i < 300 && next(vehicle, side); ++i)
		{
			// to the end of the consist
		}
		std::vector<physics::Vehicle *> consist;
		side = Opposite(side);
		do
		{
			consist.push_back(const_cast<physics::Vehicle *>(vehicle));
		} while (consist.size() < 300 && next(vehicle, side));
		// TController::Controlling() of the driver: the vehicle with the engine
		auto const *controlling{&physics};
		if (auto const powered{std::ranges::find_if(consist, [](physics::Vehicle const *Vehicle) { return Vehicle->Power > 1.0; })}; physics.Power <= 1.0 && powered != consist.end())
		{
			controlling = *powered;
		}
		Item.blending.Update(physics, consist, {.owner = controlling, .aiDriving = false}, Frame);
	}
}

void world::updateVehicle(item &Item, double const Dt, double const Frame)
{
	// TDynamicObject::Update()
	auto &physics{*Item.physics};
	if (false == physics.PhysicActivation())
	{
		return; // asleep
	}
	auto const shape{shapeFor(Item)};
	auto const track{trackFor(Item)};
	physics.SetRunningWeather(weatherFor(Item));
	physics.SetInsideConsist(physics.Couplers[VehicleEnd::front].CouplingFlag != Coupling::none && physics.Couplers[VehicleEnd::rear].CouplingFlag != Coupling::none);
	TTractionParam traction;
	drawVoltage(Item, Frame, traction);
	physics.AtpPersonDriving(Item.order.cab != 0);
	if (Item.order.cab != 0)
	{
		updateDriver(Item, Frame);
	}
	physics.SetRoadSimple(false);
	// TDynamicObject::switchOffMainsWithoutBattery()
	if (physics.lineBreaker.IsClosed() && false == (physics.lowVoltage.Is24vAvailable() || physics.lowVoltage.Is110vAvailable()) && physics.EngineType != TEngineType::DieselEngine &&
	    physics.EngineType != TEngineType::WheelsDriven && physics.MainSwitch(false, physics.TrainType() == train_type::emu ? range_t::unit : range_t::local))
	{
		physics.RaiseEventFlag();
	}
	// TDynamicObject::UpdateMovement() and moveByPhysics(): the way of the quick steps of this frame and of this one together
	auto const move{physics.MoveLength() + physics.ComputeMovement(Dt, Frame, shape, track, traction, TLocation{Item.position, 0.0, 0.0}, TRotation{0.0, 0.0, 0.0})};
	Item.position += Item.heading() * move;
	physics.SetMoveLength(0.0);
}

void world::updatePipes(double const Dt)
{
	// vehicle_table::update_brake_pipes()
	std::vector<physics::Vehicle *> vehicles;
	for (auto const &item : items)
	{
		vehicles.push_back(item->physics.get());
	}
	physics::UpdatePipeCouplers(vehicles, Dt, m_hoses);
}

void world::step(double const Dt, int const Iterations)
{
	// vehicle_table::update()
	for (auto const &item : items)
	{
		item->physics->ComputeConstans();
	}
	updateNeighbours();
	for (int iteration = 1; iteration < Iterations; ++iteration)
	{
		for (auto const &item : items)
		{
			item->physics->ComputeTotalForce(Dt);
		}
		for (auto const &item : items)
		{
			// TDynamicObject::FastUpdate()
			if (item->physics->PhysicActivation())
			{
				auto track{trackFor(*item)};
				auto const move{item->physics->FastComputeMovement(Dt, shapeFor(*item), track, TLocation{item->position, 0.0, 0.0}, TRotation{0.0, 0.0, 0.0})};
				// TDynamicObject::FastMove(): the vehicle stays where it is until the end of the frame, the couplers count with the way
				item->physics->SetMoveLength(item->physics->MoveLength() + move);
			}
		}
		updatePipes(Dt);
	}
	for (auto const &item : items)
	{
		item->physics->ComputeTotalForce(Dt);
	}
	for (auto const &item : items)
	{
		updateVehicle(*item, Dt, Dt * Iterations);
	}
	updatePipes(Dt);
}
} // namespace reference
