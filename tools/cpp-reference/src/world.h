// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp, vehicle/dynamic/update.cpp,
// vehicle/dynamic/movement.cpp, vehicle/dynamic/vehicletable.cpp, tests/unit/consist.cpp
//
// Vehicles on one straight line, what the game does around their physics and nothing else. The line runs along X; the first
// vehicle of the list is the farthest along it, each next one behind it. A vehicle not reversed has its front along X.
#pragma once
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "physics/components/hosetrains.h"
#include "physics/consistbraking.h"
#include "physics/vehicle.h"
#include "physics/weatherphysics.h"

namespace reference
{
// what is around the vehicles, the same for all of them
struct surroundings
{
	TTrackShape shape; // for a vehicle not reversed: dHtrack above 0 goes down, so that it pulls along X
	TTrackParam track; // friction_dry and friction are worked out of trackFriction
	bool ownCategory{true}; // the track is of the kind (rail, road) of the vehicle on it
	float trackFriction{0.25f}; // TTrack::Friction()
	double voltage{0.0}; // of the overhead line [V]
	TWeatherParam weather; // wind_along is along X
	weather_physics::railhead rails; // with physics_weather.enabled
	double sinceWheels{-1.0};
};

struct vehicle_order
{
	std::string path; // of the .fiz, below dynamic/ of the installation, without the extension
	std::string name;
	int cab{0}; // the cab with the driver: 1 front, -1 rear, 0 nobody
	bool reversed{false};
	bool ready{true}; // as the game sets up a vehicle with a velocity: air in it, the brakes released
	double speed{0.0}; // along X [km/h]
	std::string load;
	float loadAmount{0.f};
	std::string brakeDelay; // G, P, R, M; empty: as the physics chooses
	int coupling{0}; // of the coupler with the vehicle before it in the list
	double gap{0.0}; // [m]
	// pressures at the beginning [bar], in place of those the vehicle is set up with: the operation and the value
	std::vector<std::pair<std::string, std::string>> pressures;
	bool permissive{false}; // go on although CheckLocomotiveParameters() says the definition doesn't add up
};

class world
{
  public:
	struct item
	{
		vehicle_order order;
		std::unique_ptr<physics::Vehicle> physics;
		std::vector<std::byte> object; // stands for its TDynamicObject
		double position{0.0};
		double withoutVoltage{0.0}; // TDynamicObject::NoVoltTime
		physics::ConsistBrakeBlending blending;

		double heading() const { return order.reversed ? -1.0 : 1.0; }
		VehicleEnd ahead() const { return order.reversed ? VehicleEnd::rear : VehicleEnd::front; }
		VehicleEnd behind() const { return Opposite(ahead()); }
	};

	// adds the vehicle behind the last one; throws std::runtime_error when its definition doesn't load
	item &add(vehicle_order const &Order, std::string const &Installation);
	// a frame: Iterations steps of Dt
	void step(double Dt, int Iterations);
	void updateNeighbours();

	std::vector<std::unique_ptr<item>> items;
	surroundings around;

  private:
	TTrackShape shapeFor(item const &Item) const;
	TTrackParam trackFor(item const &Item) const;
	TWeatherParam weatherFor(item const &Item) const;
	void updateVehicle(item &Item, double Dt, double Frame);
	void updateDriver(item &Item, double Frame);
	void updatePipes(double Dt);
	void drawVoltage(item &Item, double Frame, TTractionParam &Traction) const;


	physics::hose_trains_cache m_hoses;
	std::string m_trackname{"track"};
};

// makes the vehicle as the game does, without putting it anywhere; Vehicle is null when the definition doesn't load
std::unique_ptr<physics::Vehicle> loadVehicle(std::string const &Installation, std::string const &Path, std::string const &Name, double Velocity, int Cab);
// what the game does with a loaded vehicle before it is let into the world; returns what CheckLocomotiveParameters() said
bool setUp(physics::Vehicle &Physics, vehicle_order const &Order);
// the weights of the loads, from data/load_weights.txt of the installation
void loadWeights(std::string const &Installation);
// the generators of random numbers of the game, set to where Seed gives
void seedRandom(unsigned Seed);
} // namespace reference
