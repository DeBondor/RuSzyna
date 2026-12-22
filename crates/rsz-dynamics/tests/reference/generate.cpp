// SPDX-License-Identifier: MPL-2.0
// Writes expected.txt: what the original C++ of MaSzyna gives for random inputs, for the tests to hold the port against.
//
// S is the source tree of MaSzyna, W a folder for stand-ins of the two headers its files include for everything else: an
// empty W/stdafx.h, and W/utilities/utilities.h with
//     #pragma once
//     #include <algorithm>
//     template <typename T> T safe_clamp(T v, T lo, T hi) { return std::min(std::max(v, lo), hi); }
// and three functions of the vehicle cut out of the original, W/induction.inc:
//     for f in Drive ForceLimits; do sed -n "/^void physics::Vehicle::InductionMotor$f(/,/^}/p" S/physics/components/traction.cpp; done
//     sed -n '/^void physics::Vehicle::UpdateInverterFrequency(/,/^}/p' S/physics/components/traction.cpp
//
//     g++ -std=c++23 -O2 -ffp-contract=off -I W -I S generate.cpp S/physics/{couplerphysics,collision,derailment,
//         bufferstop,jointjolt,roadmotion,weatherphysics}.cpp S/physics/components/{wheelsetadhesion,dieselcooling}.cpp
//     ./a.exe 12 > expected.txt
//
// The argument is the number of the cases of each section; ../reference.rs draws the same inputs in the same order. A line
// is a section, its case, and the bits of the values.

#include <bit>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <numbers>
#include <string>
#include <string_view>
#include <vector>

#include "physics/bufferstop.h"
#include "physics/collision.h"
#include "physics/components/dieselcooling.h"
#include "physics/components/inductionmotor.h"
#include "physics/components/seriesmotor.h"
#include "physics/components/wheelsetadhesion.h"
#include "physics/couplerphysics.h"
#include "physics/derailment.h"
#include "physics/jointjolt.h"
#include "physics/roadmotion.h"
#include "physics/weatherphysics.h"

namespace cp = coupler_physics;
namespace cl = collision;
namespace dr = derailment;
namespace bs = bufferstop;
namespace wp = weather_physics;

// rsz_core::Rng
struct rng {
	std::uint64_t state;
	explicit rng(std::string_view const Name) {
		std::uint64_t hash{0xcbf29ce484222325ull};
		for (unsigned char const c : Name) {
			hash = (hash ^ c) * 0x100000001b3ull;
		}
		state = 1 ^ hash;
	}
	std::uint64_t next() {
		state += 0x9e3779b97f4a7c15ull;
		auto z{state};
		z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9ull;
		z = (z ^ (z >> 27)) * 0x94d049bb133111ebull;
		return z ^ (z >> 31);
	}
	double unit() { return static_cast<double>(next() >> 11) / static_cast<double>(1ull << 53); }
	double range(double const Low, double const High) { return Low + (High - Low) * unit(); }
	bool flag() { return unit() < 0.5; }
	int below(int const Count) { return static_cast<int>(unit() * Count); }
};

void out(double const Value) {
	std::printf(" %llx", static_cast<unsigned long long>(std::bit_cast<std::uint64_t>(Value)));
}
void out(std::optional<double> const &Value) { out(Value ? *Value : -1.0); }

cp::spring_curve random_spring(rng &R) {
	cp::spring_curve s;
	s.stiffness = R.range(1e6, 2e7);
	s.travel = R.range(0.03, 0.15);
	s.progression = R.range(0.0, 0.9);
	return s;
}

cp::end_parameters random_end(rng &R) {
	cp::end_parameters e;
	e.buffers = random_spring(R);
	e.draw_gear = random_spring(R);
	e.slack = R.range(-0.01, 0.06);
	e.buffers_unloading = R.range(0.2, 0.9);
	e.draw_gear_unloading = R.range(0.2, 0.9);
	e.damping = R.range(0.0, 1e5);
	e.link_stiffness = R.range(1e8, 4e8);
	e.crush_force = R.range(1e6, 3e6);
	e.solid_restitution = R.range(0.1, 0.5);
	e.link.yield = R.range(5e5, 8e5);
	e.link.ultimate = e.link.yield * 1.25;
	e.link.hardening = R.range(5e6, 2e7);
	e.link.breakable = R.unit() < 0.9;
	return e;
}

cl::vehicle_kind random_kind(rng &R) { return static_cast<cl::vehicle_kind>(R.below(4)); }

void springs(rng &R) {
	auto const a{random_spring(R)};
	auto const b{random_spring(R)};
	auto const deflection{R.range(0.0, 0.3)};
	out(a.force(deflection));
	out(a.deflection(a.force(deflection)));
	out(a.energy(deflection));
	auto const split{cp::series(a, b, deflection)};
	out(split.force);
	out(split.first);
	out(split.second);
	cp::hysteresis device;
	auto const transition{3.0 * a.end_force() / a.travel};
	auto at{0.0};
	for (int step = 0; step < 20; ++step) {
		at = std::max(at + R.range(-0.02, 0.025), 0.0);
		out(device.update(at, a.force(at), 0.5 * a.force(at), transition));
	}
	for (int end = 0; end < 2; ++end) {
		out(cp::strength_scatter(std::string("wagon") + std::to_string(R.below(1000)), end));
	}
}

void pairs(rng &R) {
	auto const a{random_end(R)};
	auto const b{random_end(R)};
	cp::pair_state state;
	cp::pair_input input;
	input.coupled = R.unit() < 0.8;
	input.adapter = R.unit() < 0.2;
	input.damage = R.unit() < 0.8;
	auto gap{0.0};
	for (int step = 0; step < 25; ++step) {
		input.gap_rate = R.range(-2.0, 2.2);
		gap += input.gap_rate * 0.03;
		input.gap = gap;
		auto const result{cp::update_pair(a, b, state, input)};
		out(result.force);
		out(result.buffers_deflection);
		out(state.elongation);
		out(state.stop + 10 * result.overloaded + 100 * result.broken);
	}
	auto const velocity{R.range(-0.5, 2.0)};
	auto const mass{R.range(1e4, 1e5)};
	auto const impact{cp::impact(a, b, state, velocity, mass, 4e4)};
	out(impact.force);
	out(impact.broken + 2 * impact.crushed);
	out(state.stop_force);
	out(cp::solid_hit_loss(a, b));
	out(cp::weaker_link(a, b).ultimate);
}

void hits(rng &R) {
	cl::end_state const a{cl::default_crush(random_kind(R)), R.unit() < 0.5 ? 0.0 : R.range(0.0, 2.0)};
	cl::end_state const b{cl::default_crush(random_kind(R)), R.unit() < 0.5 ? 0.0 : R.range(0.0, 2.0)};
	cl::hit_input input;
	input.velocity = R.range(0.0, 25.0);
	input.mass1 = R.range(1e4, 1.2e5);
	input.mass2 = R.unit() < 0.2 ? 1e12 : R.range(1e4, 1.2e5);
	input.restitution = R.range(0.0, 0.5);
	input.stiffness = R.range(5e7, 3e8);
	input.springs = R.range(0.0, 2e6);
	input.dt = R.range(0.002, 0.03);
	input.start_velocity = R.unit() < 0.5 ? 0.0 : input.velocity + R.range(0.0, 0.3);
	auto const budget{R.range(0.0, 3e6)};
	if (R.flag()) {
		input.budget = budget;
	}
	auto const hit{cl::hit(a, b, input)};
	out(hit.crushing + 2 * hit.spent);
	if (hit.crushing) {
		for (auto const value : {hit.impulse, hit.velocity, hit.force, hit.duration, hit.crush1, hit.crush2, hit.work}) {
			out(value);
		}
	}
	auto const from{R.range(0.0, 2.0)};
	auto const to{from + R.range(0.0, 2.0)};
	out(a.curve.energy(from, to));

	cl::contact_energy contact;
	for (int step = 0; step < 20; ++step) {
		auto const pressed{R.unit() < 0.95};
		auto const solid{R.unit() < 0.2};
		auto const closing{R.range(-1.0, 2.0)};
		auto const force{R.range(0.0, 1e6)};
		auto const compression{R.range(0.0, 0.1)};
		contact.update(pressed, solid, closing, force, compression, 0.01);
	}
	out(contact.absorbed());
	out(contact.budget(4e4, R.range(0.0, 3.0), 6e4));

	cl::override_input over;
	over.crush1 = R.range(0.0, 1.0);
	over.crush2 = R.range(0.0, 1.0);
	over.mass1 = R.range(1e4, 1e5);
	over.mass2 = R.range(1e4, 1e5);
	over.height1 = R.range(0.94, 1.06);
	over.height2 = R.range(0.94, 1.06);
	over.derailed1 = R.unit() < 0.2;
	over.derailed2 = R.unit() < 0.2;
	over.anticlimber1 = R.flag();
	over.anticlimber2 = R.flag();
	over.zone1 = R.range(0.0, 1.0);
	over.zone2 = R.range(0.0, 1.0);
	auto const climbs{cl::override_of(over)};
	out(climbs.first + 2 * climbs.second);

	cl::pushed_vehicle vehicle;
	vehicle.mass = R.range(1e4, 1e5);
	vehicle.axles = 2 * (1 + R.below(3));
	vehicle.length = R.range(9.0, 25.0);
	vehicle.pivots = R.range(4.0, 17.0);
	vehicle.axle_base = R.range(1.8, 6.0);
	cl::pushed_end end;
	end.force = R.range(-1e5, 4e6);
	end.other_length = R.range(9.0, 25.0);
	end.crush = R.range(-0.5, 0.5);
	auto const radius{R.flag() ? 0.0 : R.range(150.0, 2000.0)};
	auto const wheel{cl::pushed_forces(vehicle, end, radius)};
	out(wheel.y);
	out(wheel.q);
	out(cl::pushed_ratio(vehicle, end, radius));
}

void definitions(rng &R) {
	cl::end_definition d;
	auto const maybe = [&R](double const Low, double const High) {
		auto const value{R.range(Low, High)};
		return R.flag() ? std::optional<double>{value} : std::nullopt;
	};
	d.peak = maybe(-1e6, 5e6);
	d.plateau = maybe(-1e6, 4e6);
	d.onset = maybe(-0.1, 0.2);
	d.densify = maybe(-0.1, 1.5);
	d.hardening = maybe(-1.0, 4.0);
	d.ceiling = maybe(-1e6, 8e6);
	d.limit = maybe(-1.0, 4.0);
	if (auto const zone{R.flag()}; R.flag()) {
		d.crash_zone = zone;
	}
	if (auto const holds{R.flag()}; R.flag()) {
		d.anticlimber = holds;
	}
	d.buffer_height = maybe(-1.0, 1.2);
	auto const kind{random_kind(R)};
	auto const curve{cl::crush_of(d, kind)};
	for (auto const value : {curve.peak, curve.plateau, curve.onset, curve.densify, curve.hardening, curve.ceiling, curve.limit}) {
		out(value);
	}
	out(cl::anticlimber_of(d, kind));
	out(cl::buffer_height(d, kind, R.range(-0.2, 1.5)));
	auto const category{static_cast<cl::buffer_category>(R.below(5))};
	out(cl::buffer_curve(category, R.range(0.0, 0.9)).stiffness);
	auto const length{R.range(10.0, 25.0)};
	auto const pivots{R.range(2.0, 17.0)};
	out(cl::running_gear_reach(length, pivots, R.range(1.7, 6.0), 0.6, 0.8));
}

dr::vehicle_state random_vehicle(rng &R) {
	dr::vehicle_state v;
	v.mass = R.range(1e4, 1.2e5);
	v.axles = 2 * (1 + R.below(3));
	v.length = R.range(9.0, 25.0);
	v.axle_base = R.range(1.8, 6.0);
	v.centre_of_gravity = R.range(0.8, 2.2);
	for (auto &end : v.ends) {
		end.compression = R.unit() < 0.3 ? 0.0 : R.range(-4e5, 1.2e6);
		end.other_length = R.range(9.0, 25.0);
	}
	return v;
}

dr::track_state random_track(rng &R) {
	dr::track_state t;
	t.radius = R.unit() < 0.2 ? 0.0 : (R.flag() ? 1.0 : -1.0) * R.range(140.0, 1500.0);
	t.cant = R.range(-0.1, 0.1);
	t.gauge = R.unit() < 0.9 ? 1.435 : 1.520;
	t.uneven_curvature = R.unit() < 0.5 ? 0.0 : R.range(-0.002, 0.002);
	t.uneven_cross = R.unit() < 0.5 ? 0.0 : R.range(-60.0, 60.0);
	t.buckle_curvature = R.unit() < 0.8 ? 0.0 : R.range(-0.01, 0.01);
	t.damage = R.unit() < 0.5 ? 0 : R.below(32);
	return t;
}

void derailments(rng &R) {
	auto const vehicle{random_vehicle(R)};
	auto const track{random_track(R)};
	auto const velocity{R.range(-60.0, 60.0)};
	auto const forces{dr::flange_forces(vehicle, track, velocity)};
	out(forces.lateral);
	out(forces.y);
	out(forces.q);
	auto const acceleration{dr::body_acceleration(vehicle, track, velocity)};
	out(acceleration);
	out(dr::unloading_ratio(acceleration, vehicle.centre_of_gravity, dr::contact_spacing(track.gauge)));
	out(dr::line_curvature(track));
	out(dr::line_acceleration(track, velocity));
	out(dr::coupling_angle(vehicle.length, vehicle.ends[0].other_length, track.radius));
	out(dr::overturning_speed(track.radius, track.cant, vehicle.centre_of_gravity, track.gauge));
	out(dr::climbing_speed(vehicle, track));
	out(dr::curve_speed(vehicle, track, 60.0));
	auto const height{R.range(1.0, 5.0)};
	auto const kind{R.flag() ? dr::vehicle_class::powered : dr::vehicle_class::unpowered};
	auto const empty{dr::default_centre_of_gravity(height, kind)};
	out(empty);
	auto const load{R.range(0.0, 6e4)};
	auto const share{R.range(0.0, 1.2)};
	auto const floor{R.range(0.0, 1.3)};
	out(dr::loaded_centre_of_gravity(empty, 2e4, load, share, floor, height));
	auto const angle{R.range(1.0, 1.4)};
	out(dr::nadal_limit(angle, R.range(0.1, 0.5)));

	dr::monitor monitor;
	auto speed{std::abs(velocity)};
	for (int step = 0; step < 6; ++step) {
		speed += R.range(-1.0, 3.0);
		auto const verdict{monitor.update(vehicle, track, speed, R.range(0.0, 1.0))};
		auto const limit{R.range(-20.0, 160.0)};
		auto const held{dr::limit_answers_for(verdict, vehicle, track, speed, limit)};
		out(static_cast<int>(verdict.result) + 10 * held + 100 * static_cast<int>(dr::limited_verdict(verdict, held, speed, limit).result));
		out(verdict.flange_ratio);
	}
}

void stops(rng &R) {
	static char const *const attributes[]{"rigid", "buffered", "buffered;45", "hydraulic", "hydraulic;200;0.4", "friction", "friction;4;3;2", "friction;8;10"};
	auto const stop{*bs::read_attribute(attributes[R.below(8)])};
	auto const kind{random_kind(R)};
	bs::contact_input input;
	input.mass = R.range(1e4, 5e5);
	input.vehicle_end = {cl::default_crush(kind), R.unit() < 0.8 ? 0.0 : R.range(0.0, 0.5)};
	input.buffers = R.unit() < 0.2 ? cp::spring_curve{2.5e7, 0.02, 0.0} : cl::buffer_curve(static_cast<cl::buffer_category>(R.below(5)), 0.5);
	input.vehicle_capacity = input.buffers.energy(input.buffers.travel);
	input.vehicle_height = R.range(0.9, 1.1);
	input.anticlimber = R.unit() < 0.3;
	input.zone = R.range(0.0, 1.0);
	input.stiffness = R.range(5e7, 3e8);
	input.dt = R.range(0.004, 0.03);
	auto const budget{R.range(0.0, 1e6)};
	if (R.unit() < 0.3) {
		input.budget = budget;
	}
	input.closing = R.range(0.2, 14.0);
	input.penetration = -0.01;
	bs::state state;
	auto const push{R.range(0.0, 1e5) / input.mass};
	for (int step = 0; step < 150; ++step) {
		auto const result{bs::contact(stop, state, input)};
		if (step < 40 && step % 4 == 0) {
			out(result.velocity);
			out(result.force);
			out(result.impulse);
			out(static_cast<int>(result.result) + 10 * result.touched + 100 * result.climbed);
		}
		input.vehicle_end.crush += result.vehicle_crush;
		input.penetration += result.travel;
		input.closing = result.velocity + push * input.dt;
		if (result.climbed) {
			out(result.residual);
			break;
		}
	}
	for (auto const value : {input.closing, input.penetration, input.vehicle_end.crush, state.absorber, state.slid, state.crush, state.peak_force, state.absorbed}) {
		out(value);
	}
	bs::state fresh;
	auto const over{bs::after_override(stop, fresh, input.mass, R.range(-1.0, 15.0))};
	out(over.velocity);
	out(over.residual);
	out(static_cast<int>(over.result));
}

void rides(rng &R) {
	auto const vmax{R.range(0.0, 200.0)};
	auto const speed{R.range(0.0, 220.0)};
	auto const jolt{joint_jolt::strength(vmax, speed, R.below(140) - 5)};
	out(jolt);
	out(joint_jolt::on_plain_track(jolt).vertical);
	out(joint_jolt::on_switch(jolt, R.below(4)).horizontal);

	auto const mass{R.range(500.0, 20000.0)};
	auto const limits{road_motion::LimitsOf(mass, vmax)};
	auto velocity{R.range(0.0, 30.0)};
	road_motion::Demand demand;
	for (int step = 0; step < 12; ++step) {
		demand.speed = R.unit() < 0.2 ? 0.0 : R.range(0.0, 30.0);
		demand.acceleration = R.range(-9.0, 3.0);
		demand.power = R.flag();
		auto const outside{R.range(-1.5, 1.5)};
		velocity += road_motion::Acceleration(velocity, demand, limits, 0.5, outside) * 0.5;
		out(velocity);
	}
}

void weather(rng &R) {
	wp::settings const s;
	wp::railhead rail;
	rail.water = static_cast<float>(R.range(0.0, 1.0));
	rail.dirt = static_cast<float>(R.range(0.0, 1.0));
	rail.ice = static_cast<float>(R.range(0.0, 1.0));
	rail.leaves = static_cast<float>(R.range(0.0, 1.0));
	auto const snow{R.flag() ? 0.0 : R.range(0.0, 0.04)};
	auto const since{R.range(0.0, 3000.0)};
	auto const factor{wp::adhesion_factor(s, rail, snow, R.flag() ? since : -1.0)};
	out(factor);
	out(wp::sanded(s, 0.15 * factor, 0.15, R.range(1.0, 1.5)));
	wp::brake_state brakes;
	for (int step = 0; step < 40; ++step) {
		wp::brake_weather w;
		w.rain = R.flag() ? 0.0 : R.range(0.0, 1.0);
		w.snow = R.flag() ? 0.0 : R.range(0.0, 1.0);
		w.temperature = R.range(-15.0, 10.0);
		auto const speed{R.range(0.0, 40.0)};
		auto const power{R.unit() < 0.8 ? 0.0 : R.range(0.0, 1e5)};
		wp::update_brakes(brakes, w, speed, power, 4e4, 30.0);
	}
	out(brakes.water);
	out(brakes.ice);
	out(wp::brake_factor(s, static_cast<wp::brake_material>(R.below(3)), brakes));
	auto const density{wp::air_density(R.range(-40.0, 50.0))};
	out(density);
	auto const velocity{R.range(-40.0, 40.0)};
	auto const along{R.range(-20.0, 20.0)};
	auto const across{R.range(-20.0, 20.0)};
	out(wp::aerodynamic_force(3.0, velocity, along, across, density, s.wind_yaw));
	auto const length{R.range(30.0, 75.0)};
	auto const thickness{R.range(0.0, 0.01)};
	out(wp::wire_sway(s, length, 2.0 * across, thickness, density));
	auto const glaze{R.range(-0.001, 0.005)};
	auto const hard{R.range(-0.001, 0.005)};
	auto const soft{R.range(-0.001, 0.005)};
	auto const ice{wp::contact_ice(s, glaze, hard, soft, R.range(-0.001, 0.005))};
	out(ice);
	out(wp::arc_strength(R.range(-800.0, 800.0)));
	auto const plaster{R.range(0.0, 1.0)};
	out(wp::break_rate(s, ice, plaster, velocity, R.flag()));
	out(wp::break_length(s, ice, R.range(0.0, 1.0)));
	auto const track{static_cast<float>(R.range(0.05, 0.4))};
	auto const setting{static_cast<float>(R.range(0.5, 1.5))};
	out(wp::plain_friction(track, setting, 0.85f));
}

void wheelsets(rng &R) {
	physics::WheelsetAdhesion adhesion;
	adhesion.config.pivotHeight = R.flag() ? 0.0 : R.range(0.5, 1.0);
	adhesion.config.speedA = 0.161;
	adhesion.config.speedB = R.flag() ? 0.0 : 7.5;
	adhesion.config.speedC = 44.0;
	physics::WheelsetAdhesion::Inputs in;
	in.radius = R.range(0.4, 0.65);
	in.inertia = R.range(80.0, 400.0);
	in.weight = R.range(2e5, 1.2e6);
	in.wheelsets = 1 + R.below(8);
	in.powered = 1 + R.below(in.wheelsets);
	in.dt = 0.01;
	in.pivotBase = R.range(6.0, 12.0);
	in.bogieBase = R.range(2.0, 4.0);
	std::vector<double> const shares(static_cast<std::size_t>(in.wheelsets), 2.0);
	if (R.unit() < 0.3) {
		in.forceShares = shares;
		in.forceDivisor = 2.0 * in.wheelsets;
	}
	auto const friction{R.range(0.0, 0.2)};
	in.rail = adhesion.Rail(friction, R.flag());
	in.speed = R.range(-5.0, 40.0);
	in.tractiveForce = R.range(-2e5, 5e5);
	in.brakeForce = R.flag() ? 0.0 : R.range(0.0, 4e5);
	for (int step = 0; step < 60; ++step) {
		auto const force{adhesion.Update(in)};
		if (step % 10 == 0) {
			out(force);
		}
	}
	out(adhesion.RimSpeed(in.speed));
	out(adhesion.IsSlipping());
	out(adhesion.SpeedFactor(in.speed));
	for (std::size_t k = 0; k < adhesion.SlipVelocities().size(); ++k) {
		out(adhesion.NormalLoads()[k]);
	}
}

void cooling(rng &R) {
	physics::DieselCooling c;
	c.config.enabled = true;
	c.Set(R.range(0.0, 90.0));
	physics::DieselCooling::Inputs in;
	in.ambient = R.range(-30.0, 40.0);
	in.dt = R.range(0.01, 5.0);
	for (int part = 0; part < 4; ++part) {
		in.fuel = R.range(0.0, 0.12);
		in.shaftPower = R.range(-1e4, 1.5e6);
		in.engineRpm = R.unit() < 0.2 ? 0.0 : R.range(300.0, 800.0);
		in.speed = R.range(-30.0, 30.0);
		in.automatic = R.unit() < 0.7;
		in.waterShutters = R.flag();
		in.oilShutters = R.flag();
		in.fan = R.flag();
		in.air = R.unit() < 0.9;
		in.heater = R.unit() < 0.3;
		for (int step = 0; step < 60; ++step) {
			c.Update(in);
		}
		out(c.EngineWater());
		out(c.Oil());
		out(c.OilWater());
		out(c.FanRpm());
		out(c.FanPower());
		out(c.EngineShutters() + 2 * c.OilShutters());
	}
}

void motors(rng &R) {
	physics::SeriesMotor m;
	m.config.fluxSaturation = R.range(2.0, 6.0);
	m.config.fluxKnee = R.range(200.0, 600.0);
	m.config.fluxSlope = R.range(0.0, 0.002);
	m.config.armatureReaction = R.range(0.0, 0.1);
	m.config.resistance = R.range(0.02, 0.2);
	m.config.idleLoss = R.range(0.0, 8e3);
	m.config.loadLoss = R.range(0.0, 5e3);
	m.config.ratedSpeed = R.range(400.0, 1000.0);
	m.config.ratedCurrent = R.range(300.0, 900.0);
	if (R.flag()) {
		m.config.froelichSlope = 0.012;
		m.config.froelichBend = 0.002;
		m.config.fluxResidual = 0.05;
	}
	auto const current{R.range(-1200.0, 1200.0)};
	auto const share{R.range(0.2, 1.0)};
	auto const omega{R.range(-150.0, 150.0)};
	auto const temperature{R.range(-20.0, 150.0)};
	out(m.Flux(current, share));
	out(m.FluxSlope(current, share));
	out(m.FieldFlux(current));
	out(m.FieldFluxSlope(current));
	out(m.ArmatureResistance(temperature));
	out(m.FieldResistance(temperature));
	out(m.Resistance(share, temperature));
	out(m.BrushDrop(current));
	out(m.Losses(omega, current, share));
	out(m.LossMoment(omega, current, share));
	out(m.Moment(current, omega, share));
	out(m.Heat(temperature, current, share, 20.0, R.flag(), 0.5));
	out(m.HeatWinding({temperature, 7e3, 9e3, 110.0, 20.0, 0.25, 1.0}));
}

// ---- the drive of asynchronous motors: the original functions in as much of the vehicle as they touch

namespace physics {
struct Vehicle {
	InductionMotor inductionMotor;
	struct {
		struct {
			bool on{false};
		} electrodynamic;
	} brakes;
	struct {
		struct {
			double MaxV{4000.0};
		} CollectorParameters;
	} EnginePowerSource;
	struct {
		double Ratio{1.0};
		double Efficiency{1.0};
	} Transmision;
	struct scheme {
		double v{0.0};
		double freq{0.0};
	};
	scheme FFlist[33];
	scheme FFEDlist[33];
	int FFListSize{0};
	int FFEDListSize{0};
	int nPoweredAxles{4};
	double EngineVoltage{0.0}, enrot{0.0}, wheelDiameter{1.0}, DirAbsolute{1.0}, DirActive{1.0}, Vel{0.0}, travelSpeed{0.0};
	double Im{0.0}, Vadd{0.0}, Itot{0.0}, EnginePower{0.0}, motorMoment{0.0}, Mw{0.0}, Fw{0.0}, ft{0.0}, genset{-1.0};
	bool GensetSelected() const { return genset >= 0.0; }
	double GensetTractionPowerLimit() const { return genset; }
	void InductionMotorDrive(double dt);
	void InductionMotorForceLimits();
	void UpdateInverterFrequency();
};
} // namespace physics
namespace slice {
double const Pirazy2 = 2.0 * std::numbers::pi;
double square(double const Value) { return Value * Value; }
double Sign(double const Value) { return Value >= 0 ? 1.0 : -1.0; }
} // namespace slice
using namespace slice;
using std::abs;
#include "induction.inc"

void induction(rng &R) {
	physics::Vehicle v;
	auto &m{v.inductionMotor};
	m.motor = {R.range(50.0, 200.0), R.range(1.0, 5.0), 2.0, R.range(15.0, 40.0), R.range(20.0, 60.0), R.range(1.0, 2.0)};
	m.converter = {R.range(1000.0, 3000.0), R.range(1000.0, 3000.0), R.range(0.0, 50.0), R.range(0.0, 30.0), R.range(15.0, 40.0), R.range(15.0, 40.0)};
	m.traction = {R.range(100.0, 400.0), R.range(0.0, 1.0), R.range(1000.0, 7000.0), R.range(500.0, 5000.0)};
	m.braking.maxForce = R.range(50.0, 250.0);
	m.braking.maxPower = R.range(1000.0, 6000.0);
	m.logForce = R.flag();
	m.inverterCount = 1 + R.below(4);
	m.inverters.resize(m.inverterCount);
	m.inverters[0].Failure_Drive = R.unit() < 0.2;
	v.FFListSize = 1 + R.below(5);
	for (int i = 0; i < v.FFListSize; ++i) {
		v.FFlist[i].v = 15.0 * i;
		v.FFlist[i].freq = R.range(200.0, 1500.0);
	}
	v.FFEDListSize = R.flag() ? 0 : 2;
	for (int i = 0; i < v.FFEDListSize; ++i) {
		v.FFEDlist[i].v = 30.0 * i;
		v.FFEDlist[i].freq = R.range(200.0, 1500.0);
	}
	v.Transmision = {R.range(2.0, 6.0), R.range(0.9, 1.0)};
	v.wheelDiameter = R.range(0.8, 1.25);
	v.nPoweredAxles = 2 + 2 * R.below(2);
	v.DirAbsolute = R.flag() ? 1.0 : -1.0;
	v.DirActive = v.DirAbsolute;
	v.genset = R.unit() < 0.8 ? -1.0 : R.range(100.0, 2000.0);
	v.travelSpeed = R.range(-50.0, 50.0);
	for (int part = 0; part < 4; ++part) {
		v.EngineVoltage = R.range(1500.0, 3600.0);
		auto const braking{R.flag()};
		v.brakes.electrodynamic.on = braking;
		auto const share{braking ? -R.unit() : R.unit()};
		auto const slips{R.unit() < 0.1};
		for (int step = 0; step < 100; ++step) {
			v.travelSpeed += 0.002 * (braking ? -1.0 : 1.0);
			v.Vel = std::abs(v.travelSpeed) * 3.6;
			v.enrot = v.travelSpeed / (std::numbers::pi * v.wheelDiameter) * v.Transmision.Ratio;
			// the lines of InductionMotorTractionForce() around the drive
			double ActiveInverters = 0.0;
			for (auto const &inv : m.inverters) {
				if (inv.IsActive)
					ActiveInverters += 1.0;
			}
			m.inverterRatio = (m.inverterCount > 0 ? ActiveInverters / (double)m.inverterCount : 0.0);
			double PosRatio = slips ? 0.0 : share;
			double tmp = slips ? 10.0 : braking ? 5.0 : 4.0;
			if (ActiveInverters == 0.0) {
				PosRatio = 0;
				m.forceShare = 0;
			}
			m.forceShare += std::max(std::min(PosRatio - m.forceShare, 0.02), -0.02) * 12 * tmp * 0.01;
			v.InductionMotorDrive(0.01);
		}
		for (auto const value : {v.ft, v.Im, v.EnginePower, v.Mw, m.forceShare, m.state.fullForce, m.state.maxForce, m.state.force, m.state.lineCurrent, m.state.supplyFrequency, m.state.flux, m.state.powerLimit, m.state.mechanicalPower, m.state.efficiency, m.inverterFrequency}) {
			out(value);
		}
	}
}

// ---- a train of wagons on their couplings, ../train/mod.rs in C++

struct wagon {
	double mass;
	double length;
	double x;
	double v;
	double acceleration;
};

struct coupling {
	cp::pair_state state;
	cl::contact_energy contact;
	bool coupled{true};
	double closing{0.0}; // at the start of the step
	double compression{0.0};
};

void train(rng &R) {
	constexpr double dt{0.01};
	constexpr int count{40};
	std::vector<wagon> wagons;
	std::vector<cp::end_parameters> ends;
	std::vector<double> crush(2 * count, 0.0);
	auto x{0.0};
	auto const start{R.range(0.0, 15.0)};
	// the first five wagons run into the others standing
	auto const struck{R.flag()};
	for (int i = 0; i < count; ++i) {
		wagon w;
		w.mass = R.range(1.5e4, 8e4);
		w.length = R.range(10.0, 20.0);
		x -= 0.5 * w.length;
		w.x = x;
		x -= 0.5 * w.length + (struck && i == 4 ? 5.0 : 0.02);
		w.v = struck && i > 4 ? 0.0 : start;
		w.acceleration = 0.0;
		wagons.push_back(w);
		for (int end = 0; end < 2; ++end) {
			cp::end_parameters e;
			e.buffers = {9.2e6, 0.11, 0.5};
			e.draw_gear = {4.5e6, 0.1, 0.3};
			e.slack = 0.02;
			e.buffers_unloading = 0.58;
			e.draw_gear_unloading = 0.58;
			e.damping = R.range(3e4, 8e4);
			e.link_stiffness = 850e3 / 0.003;
			e.crush_force = 2125e3;
			e.link = {680e3, 850e3, 170e3 / 0.02, true};
			ends.push_back(e);
		}
	}
	std::vector<coupling> couplings(count - 1);
	if (struck) {
		couplings[4].coupled = false;
		// the wagon in front hits with its rear end at the head of the others: turned round, they run backwards
		for (auto &w : wagons) {
			w.v = -w.v;
		}
	}
	auto const pull{struck ? 0.0 : R.range(5e4, 4e5)};
	auto const brake{R.range(0.0, 0.8)};
	std::vector<double> forces(count);
	for (int step = 0; step < 3000; ++step) {
		auto const braking{step >= 1500};
		for (int i = 0; i < count; ++i) {
			forces[i] = i == 0 && false == braking ? pull : 0.0;
		}
		for (int i = 0; i + 1 < count; ++i) {
			auto &c{couplings[i]};
			auto const gap{wagons[i].x - 0.5 * wagons[i].length - (wagons[i + 1].x + 0.5 * wagons[i + 1].length)};
			c.closing = wagons[i + 1].v - wagons[i].v;
			cp::pair_input input;
			input.gap = gap;
			input.gap_rate = -c.closing;
			input.coupled = c.coupled;
			input.damage = true;
			input.crush = crush[2 * i + 1] + crush[2 * i + 2];
			auto const result{cp::update_pair(ends[2 * i + 1], ends[2 * i + 2], c.state, input)};
			c.contact.update(gap < 0.0, c.state.stop < 0, c.closing, result.compression, std::max(0.0, -gap), dt);
			c.compression = result.compression;
			c.coupled = c.coupled && false == result.broken;
			forces[i] -= result.force;
			forces[i + 1] += result.force;
		}
		for (int i = 0; i < count; ++i) {
			auto &w{wagons[i]};
			// the brakes come on along the train at 250 m/s
			auto const since{(step - 1500) * dt - i * 15.0 / 250.0};
			auto const share{braking ? std::clamp(since / 3.0, 0.0, 1.0) * brake : 0.0};
			auto const stand{w.mass * (0.02 + share)};
			auto const total{forces[i] - (w.v > 0.0 ? 1.0 : w.v < 0.0 ? -1.0 : 0.0) * stand};
			auto const before{w.acceleration};
			w.acceleration = 0.5 * before + 0.5 * (total / w.mass);
			auto const previous{w.v};
			w.v += (3.0 * w.acceleration - before) * dt / 2.0;
			if (w.v * previous <= 0.0 && stand > std::abs(forces[i])) {
				w.v = 0.0;
				w.acceleration = 0.0;
			}
			w.x += (3.0 * w.v - previous) * dt / 2.0;
		}
		for (int i = 0; i + 1 < count; ++i) {
			auto &c{couplings[i]};
			auto &a{wagons[i]};
			auto &b{wagons[i + 1]};
			auto const closing{c.state.stop < 0 ? b.v - a.v : a.v - b.v};
			if (c.state.stop == 0 || closing <= 0.0) {
				continue;
			}
			auto const &front{ends[2 * i + 1]};
			auto const &rear{ends[2 * i + 2]};
			auto const impact{cp::impact(front, rear, c.state, closing, a.mass, b.mass)};
			if (impact.broken) {
				c.coupled = false;
				continue;
			}
			auto const loss{cp::solid_hit_loss(front, rear)};
			auto const reduced{a.mass * b.mass / (a.mass + b.mass)};
			auto const sign{c.state.stop < 0 ? 1.0 : -1.0};
			if (c.state.stop < 0 && c.closing >= 0.0) {
				cl::hit_input input;
				input.velocity = closing;
				input.mass1 = a.mass;
				input.mass2 = b.mass;
				input.restitution = std::sqrt(1.0 - loss);
				input.stiffness = front.link_stiffness * rear.link_stiffness / (front.link_stiffness + rear.link_stiffness);
				input.springs = c.compression;
				input.dt = dt;
				input.start_velocity = c.closing;
				input.budget = c.contact.budget(reduced, std::max(closing, c.closing), 120e3);
				auto const curve{cl::default_crush(cl::vehicle_kind::wagon)};
				auto const hit{cl::hit({curve, crush[2 * i + 1]}, {curve, crush[2 * i + 2]}, input)};
				if (hit.crushing) {
					a.v += hit.impulse / a.mass;
					b.v -= hit.impulse / b.mass;
					crush[2 * i + 1] += hit.crush1;
					crush[2 * i + 2] += hit.crush2;
					c.contact.crushed(hit.work);
					if (std::max(crush[2 * i + 1], crush[2 * i + 2]) >= cl::draw_gear_crush) {
						c.coupled = false;
					}
					continue;
				}
			}
			auto const impulse{reduced * closing * (1.0 + std::sqrt(1.0 - loss))};
			a.v += sign * impulse / a.mass;
			b.v -= sign * impulse / b.mass;
		}
		if (step % 300 == 299) {
			auto momentum{0.0};
			for (auto const &w : wagons) {
				momentum += w.mass * w.v;
			}
			out(momentum);
			out(wagons.front().x);
			out(wagons.back().x);
			out(couplings[20].state.draw_gear.force);
			auto crushed{0.0};
			for (auto const value : crush) {
				crushed += value;
			}
			out(crushed);
		}
	}
}

int main(int const Count, char const *const *const Arguments) {
	auto const cases{Count > 1 ? std::atoi(Arguments[1]) : 12};
	struct section {
		char const *name;
		void (*run)(rng &);
		int share;
	};
	section const sections[]{{"springs", springs, 1}, {"pairs", pairs, 1}, {"hits", hits, 2}, {"definitions", definitions, 1}, {"derailments", derailments, 2}, {"stops", stops, 2}, {"rides", rides, 1}, {"weather", weather, 1}, {"wheelsets", wheelsets, 1}, {"cooling", cooling, 1}, {"motors", motors, 1}, {"induction", induction, 1}, {"train", train, 0}};
	for (auto const &section : sections) {
		rng r{section.name};
		auto const count{section.share > 0 ? cases * section.share : 4 + cases / 12};
		for (int index = 0; index < count; ++index) {
			std::printf("%s %d", section.name, index);
			section.run(r);
			std::printf("\n");
		}
	}
	return 0;
}
