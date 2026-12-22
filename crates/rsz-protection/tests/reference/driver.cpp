// SPDX-License-Identifier: MPL-2.0
// Prints the state of the on-board ETCS, the braking curves and the security system of MaSzyna over runs of a fixed random
// generator: the reference files beside it, which tests/reference.rs runs the crate against. runs.rs makes the same runs, call by
// call.
//
// To print them anew, with $S the sources of MaSzyna: make a stdafx.h which includes <cmath>, <map>, <string> and <vector>; a
// security.h with stdafx.h, "inline bool DebugModeFlag = false;" and the class TSecuritySystem of $S/physics/vehicle.h as a
// struct; a security.cpp with security.h and the functions of TSecuritySystem but load() of
// $S/physics/components/securitysystem.cpp. Then
//   g++ -std=c++20 -O1 -ffp-contract=off -I. -I$S -o driver driver.cpp security.cpp $S/physics/etcs/*.cpp $S/physics/components/atp.cpp
//   driver onboard 24 4000 250 0 > onboard.txt; driver curves 30 0 0 0 > curves.txt; driver security 20 2000 100 0 > security.txt
#include "stdafx.h"
#include "physics/components/atp.h"
#include "security.h"
#include <cstdint>
#include <cstdio>
#include <cstdlib>

using namespace physics;

struct Random {
	std::uint64_t state;
	std::uint32_t next() {
		state = state * 6364136223846793005ULL + 1442695040888963407ULL;
		return static_cast<std::uint32_t>(state >> 33);
	}
	int below(int n) { return static_cast<int>(next() % static_cast<std::uint32_t>(n)); }
	bool chance(int n) { return below(n) == 0; }
	double real(double a, double b) { return a + (b - a) * next() / 2147483648.0; }
	template <std::size_t N> double pick(double const (&of)[N]) { return of[below(N)]; }
};

struct Line {
	bool on;
	void text(std::string const &t) { if (on) std::printf(" %s", t.c_str()); }
	void whole(long long v) { if (on) std::printf(" %lld", v); }
	void number(double v) { if (on) std::printf(" %.17g", v + 0.0); }
	void optional(double v) { number(v < 0.0 ? -1.0 : v); }
	void end() { if (on) std::printf("\n"); }
};

static EtcsLevel level(int i) {
	EtcsLevel const levels[]{EtcsLevel::level0, EtcsLevel::ntc, EtcsLevel::level1, EtcsLevel::level2};
	return levels[i];
}
static std::string name(EtcsLevel l) { return l == EtcsLevel::unknown ? "?" : std::string(EtcsLevelName(l)); }

static EtcsMessage message(Random &r) {
	EtcsMessage m;
	if (r.below(10) < 7) {
		EtcsMovementAuthority a;
		a.endOfAuthority = r.chance(8) ? r.real(-10, 30) : r.real(50, 4000);
		a.targetSpeed = r.chance(5) ? 40.0 : 0.0;
		a.releaseSpeed = r.pick({0.0, 15.0, 20.0});
		a.dangerPoint = r.pick({0.0, 50.0, 200.0, 350.0});
		m.authority = a;
	}
	double at = 0.0;
	for (int n = r.below(5); n > 0; --n) {
		double const speed = 20.0 * (1 + r.below(9));
		m.speedProfile.push_back({at, speed});
		at += r.real(50, 1500);
	}
	at = r.real(-200, 100);
	for (int n = r.below(4); n > 0; --n) {
		double const gradient = r.below(41) - 20;
		m.gradients.push_back({at, gradient});
		at += r.real(100, 1500);
	}
	if (r.chance(5)) {
		EtcsMode const modes[]{EtcsMode::onSight, EtcsMode::shunting, EtcsMode::limitedSupervision};
		EtcsModeArea a;
		a.mode = modes[r.below(3)];
		a.start = r.real(0, 1500);
		a.length = r.real(0, 1000);
		a.speed = r.pick({25.0, 40.0, 30.0, 100.0});
		m.modeAreas.push_back(a);
	}
	if (r.chance(3)) {
		for (int n = r.below(4); n > 0; --n) {
			EtcsTrackCondition c;
			c.kind = static_cast<EtcsTrackConditionKind>(r.below(14));
			c.start = r.real(0, 2000);
			c.length = r.real(0, 500);
			c.value = r.below(6);
			m.conditions.push_back(c);
		}
	}
	if (r.chance(4)) {
		EtcsSpeedRestriction s;
		s.start = r.real(0, 2000);
		s.length = r.real(0, 500);
		s.speed = 10.0 * (1 + r.below(10));
		s.id = r.below(4);
		m.restrictions.push_back(s);
	}
	if (r.chance(6))
		m.revokedRestrictions.push_back(r.below(4));
	if (r.chance(5)) {
		EtcsLevelCrossing c;
		c.id = r.below(3);
		c.start = r.real(50, 2000);
		c.length = r.real(5, 30);
		c.isProtected = r.chance(3);
		c.speed = 10.0 * (1 + r.below(4));
		if (r.chance(2))
			c.stopArea = r.real(0, 100);
		m.levelCrossings.push_back(c);
	}
	if (r.chance(6)) {
		EtcsLevelTransition t;
		t.level = level(r.below(4));
		t.at = r.real(0, 500);
		if (r.chance(2))
			t.rbc = std::to_string(1 + r.below(9));
		if (r.chance(2))
			t.acknowledgeWindow = r.real(0, 200);
		for (int n = r.below(3); n > 0; --n)
			t.alternatives.push_back(level(r.below(4)));
		m.levelTransition = t;
	}
	m.stopIfInStaffResponsible = r.chance(12);
	m.stopIfInShunting = r.chance(6);
	if (r.chance(4)) {
		m.text.text = "t" + std::to_string(r.below(3));
		m.text.important = r.chance(2);
		m.text.confirm = r.below(4);
		if (r.chance(2))
			m.text.length = r.real(0, 500);
	}
	m.emergencyStop = r.chance(15);
	return m;
}

static void request(Random &r, EtcsOnboard &unit) {
	if (r.chance(3)) {
		unit.Request(EtcsRequest::acknowledge, 0);
		return;
	}
	int kind = 1 + r.below(20);
	int value = 0;
	switch (kind) {
	case 1: value = r.below(10000); break;
	case 2: value = r.below(5); break;
	case 3: value = r.below(100000); break;
	case 4: value = 30 + r.below(200); break;
	case 5: value = r.below(900); break;
	case 6: value = 20 + r.below(200); break;
	case 7: case 13: case 14: value = r.below(2); break;
	case 9: value = r.below(20); break;
	case 16: if (!r.chance(10)) kind = 10; break;
	case 17: value = r.below(6); break;
	case 19: value = r.below(200); break;
	case 20: value = r.below(300); break;
	default: break;
	}
	unit.Request(static_cast<EtcsRequest>(kind), value);
}

static void supervision(Line &l, EtcsSupervision const &s) {
	l.whole(static_cast<int>(s.status));
	l.whole(static_cast<int>(s.monitoring));
	l.whole(s.targetMonitoring);
	l.whole(s.serviceBrake);
	l.whole(s.emergencyBrake);
	l.whole(s.warning);
	for (double v : {s.permitted, s.warningSpeed, s.sbi, s.ebi, s.targetSpeed, s.targetLocation})
		l.number(v);
	l.optional(s.targetDistance);
	l.number(s.releaseSpeed);
	l.optional(s.indicationDistance);
	l.optional(s.timeToIndication);
}

static void show(Line &l, EtcsOnboard const &unit, AtpDemand const &d) {
	auto const s{unit.Display()};
	l.whole(s.powered);
	l.text(std::string(EtcsModeName(s.mode)));
	for (auto v : {s.level, s.storedLevel, s.acknowledgedLevel, s.announcedLevel})
		l.text(name(v));
	l.whole(static_cast<int>(s.start));
	l.whole(static_cast<int>(s.acknowledgement));
	supervision(l, s.supervision);
	for (long long v : {static_cast<int>(s.planning), s.brake, static_cast<int>(s.overrideActive), static_cast<int>(s.radio), s.radioBlockCentre, s.driverId, s.trainRunningNumber, static_cast<int>(s.trainData.category), static_cast<int>(s.trainDataValid), s.brakeRegime, static_cast<int>(s.brakeTest), s.informationSound, static_cast<int>(s.conditionsAutomatic), static_cast<int>(s.levelCrossingNotProtected)})
		l.whole(v);
	l.number(s.trainData.length);
	l.number(s.trainData.brakePercentage);
	l.number(s.trainData.maxSpeed);
	l.optional(s.announcedDistance);
	l.number(s.staffResponsibleSpeed);
	l.optional(s.staffResponsibleDistance);
	l.text("speeds");
	for (auto const &v : s.speeds) { l.number(v.start); l.number(v.speed); }
	l.text("gradients");
	for (auto const &v : s.gradients) { l.number(v.start); l.number(v.gradient); }
	l.text("messages");
	for (auto const &v : s.messages) { l.whole(v.id); l.text(v.code); l.whole(v.important); l.whole(v.acknowledge); }
	l.text("conditions");
	for (auto const &v : s.conditions) { l.whole(static_cast<int>(v.condition.kind)); l.number(v.condition.start); l.number(v.condition.length); l.whole(v.condition.value); l.whole(static_cast<int>(v.phase)); }
	l.text("demand");
	for (bool v : {d.emergencyBrake, d.serviceBrake, d.tractionCutOff, d.lowerPantographs, unit.NationalSystemActive(), unit.RadioSession()})
		l.whole(v);
	l.number(unit.Odometer());
}

static void onboard(int seed, int steps, int every) {
	Random r{static_cast<std::uint64_t>(seed) * 7919 + 1};
	EtcsOnboard unit;
	unit.config.level1 = true;
	unit.config.level2 = !r.chance(4);
	unit.config.nationalSystem = !r.chance(4);
	unit.config.tractionCutOff = r.real(0.5, 3);
	unit.config.maxSpeed = r.pick({120.0, 160.0, 200.0});
	unit.config.trainInterface = r.chance(2);
	unit.config.antenna = r.real(0, 12);
	EtcsTrainData train;
	train.category = static_cast<EtcsTrainCategory>(r.below(5));
	train.length = r.real(20, 700);
	train.brakePercentage = r.real(40, 210);
	train.maxSpeed = r.pick({80.0, 100.0, 160.0, 200.0});
	bool const missions = r.chance(3);
	if (!missions)
		unit.StartForTest(level(r.below(4)), train);
	double dt = 0.1, speed = 0.0, target = 40.0, pipe = 5.0;
	bool obey = true, stuck = false, person = !r.chance(4);
	int cab = 1, back = 0, dark = 0;
	AtpDemand last;
	for (int step = 0; step < steps; ++step) {
		if (missions && step % 400 == 150) {
			// the start of a mission as a driver goes through it
			int const values[][2]{{1, 77}, {2, 1 + r.below(2)}, {9, 3}, {7, 1}, {4, 90}, {5, 250}, {6, 140}, {8, 0}, {3, 4711}, {15, 0}};
			for (auto const &v : values)
				unit.Request(static_cast<EtcsRequest>(v[0]), v[1]);
			target = 0.0;
			speed = 0.0;
		}
		if (missions && step % 400 == 260) {
			unit.Request(EtcsRequest::start, 0);
			unit.Request(EtcsRequest::acknowledge, 0);
			target = 30.0;
		}
		if (!missions && (unit.Mode() == EtcsMode::standBy || unit.Mode() == EtcsMode::nonLeading) && r.chance(50))
			unit.StartForTest(level(r.below(4)), train);
		if (r.chance(60)) {
			AtpTelegram t;
			t.system = AtpSystem::etcs;
			t.etcs = message(r);
			unit.Read(t);
		}
		if (r.chance(60))
			unit.Radio(message(r));
		if (r.chance(30))
			request(r, unit);
		if (r.chance(120))
			dt = r.pick({0.1, 0.1, 0.02, 0.5});
		if (r.chance(80)) {
			target = r.pick({0.0, 0.0, 5.0, 10.0, 20.0, 30.0, 40.0, 60.0, 80.0, 100.0, 120.0, 160.0});
			obey = r.chance(2);
		}
		if (r.chance(300))
			person = !person;
		// the brake pipe not vented, for the test of the brake
		if (r.chance(400))
			stuck = r.chance(3);
		if (r.chance(3000))
			dark = r.below(30);
		if (speed == 0.0 && r.chance(cab == 0 ? 5 : 150))
			cab = r.below(3) - 1;
		if (speed == 0.0 && unit.Odometer() > 60.0 && r.chance(60))
			back = r.below(40);
		double goal = target, brake = 0.9;
		if (obey && unit.Supervision().permitted > 0.0 && unit.Supervision().permitted < goal)
			goal = unit.Supervision().permitted;
		if (last.emergencyBrake) {
			goal = 0.0;
			brake = 1.2;
		} else if (last.serviceBrake)
			goal = 0.0;
		if (speed < goal)
			speed = std::min(goal, speed + 0.6 * 3.6 * dt);
		else
			speed = std::max(goal, speed - brake * 3.6 * dt);
		double run = speed;
		if (back > 0) {
			--back;
			speed = 0.0;
			run = -4.0;
		}
		pipe = last.emergencyBrake && !stuck ? std::max(0.0, pipe - 3.0 * dt) : std::min(5.0, pipe + 1.0 * dt);
		AtpInputs in;
		in.velocity = std::abs(run);
		if (run > 1.0)
			in.velocity += r.real(-0.2, 0.2);
		in.powered = dark == 0;
		if (dark > 0)
			--dark;
		in.cab = cab;
		in.moved = run / 3.6 * dt;
		in.brakePipe = pipe;
		in.personDriving = person;
		last = unit.Update(in, dt);
		Line l{step % every == every - 1};
		if (l.on)
			std::printf("onboard %d %d", seed, step);
		show(l, unit, last);
		l.end();
	}
}

static void curves(int seed) {
	Random r{static_cast<std::uint64_t>(seed) * 104729 + 5};
	EtcsBrakeModel model;
	model.train.category = static_cast<EtcsTrainCategory>(r.below(5));
	model.train.length = r.real(20, 700);
	model.train.brakePercentage = r.real(30, 250);
	model.train.maxSpeed = 160.0;
	model.tractionCutOff = r.real(0, 5);
	std::vector<EtcsGradientStep> gradients;
	double at = r.real(-500, 500);
	for (int n = r.below(5); n > 0; --n) {
		gradients.push_back({at, r.real(-30, 30)});
		at += r.real(10, 1500);
	}
	std::vector<EtcsTarget> targets;
	for (int n = 1 + r.below(4); n > 0; --n) {
		EtcsTarget t;
		t.kind = static_cast<EtcsTarget::Kind>(r.below(3));
		t.location = r.real(500, 4000);
		t.speed = t.kind == EtcsTarget::Kind::speedDecrease ? r.real(5, 120) : 0.0;
		t.release = r.chance(2);
		targets.push_back(t);
	}
	EtcsSupervisor supervisor;
	supervisor.Prepare(model, targets, gradients);
	Line l{true};
	std::printf("curves %d", seed);
	l.number(supervisor.ReleaseSpeed());
	bool const toStop = r.chance(2);
	l.number(model.EmergencyBuildUp(toStop));
	l.number(model.ServiceBuildUp(toStop));
	for (int n = 0; n < 4; ++n) {
		double const speed = r.real(0, 260), gradient = r.real(-30, 30);
		l.number(model.SafeDeceleration(speed, gradient));
		l.number(model.ExpectedDeceleration(speed, gradient));
		l.number(EtcsEbiMargin(speed));
		l.number(EtcsSbiMargin(speed));
		l.number(EtcsWarningMargin(speed));
	}
	EtcsSupervision previous;
	for (int n = 0; n < 6; ++n) {
		EtcsSupervisionInput in;
		in.front = r.real(0, 4000);
		in.speed = r.real(0, 170);
		in.acceleration = r.real(-1, 1);
		double place = r.real(-300, 0);
		for (int m = 1 + r.below(3); m > 0; --m) {
			in.profile.push_back({place, r.real(20, 160)});
			place += r.real(100, 2000);
		}
		in.releaseSpeed = r.chance(2) ? r.real(5, 40) : 0.0;
		auto const s{supervisor.Supervise(in)};
		supervision(l, s);
		l.whole(static_cast<int>(EtcsNextStatus(previous.status, s, in.speed, r.chance(2))));
		previous = s;
	}
	l.end();
}

static void security(int seed, int steps, int every) {
	Random r{static_cast<std::uint64_t>(seed) * 15485863 + 9};
	TSecuritySystem s;
	s.vigilance_enabled = !r.chance(4);
	s.cabsignal_enabled = !r.chance(3);
	s.radiostop_enabled = r.chance(2);
	s.is_sifa = r.chance(3);
	s.separate_acknowledge = r.chance(3);
	s.AwareDelay = r.pick({5.0, 10.0, 60.0});
	s.AwareMinSpeed = r.pick({0.0, 5.0, 10.0});
	s.SoundSignalDelay = r.pick({1.0, 2.5, 5.0});
	s.EmergencyBrakeDelay = r.pick({1.0, 2.5});
	s.MaxHoldTime = r.pick({1.0, 1.5, 3.0});
	s.CabDependent = r.chance(2);
	s.AwareOffInShuntMode = r.chance(2);
	s.StandAwareDelay = r.pick({0.0, 4.0, 15.0});
	s.StandMaxSpeed = r.pick({0.0, 30.0});
	bool power = true, shunting = false, neutral = false;
	double speed = 0.0;
	int cab = 1;
	s.set_enabled(true);
	for (int step = 0; step < steps; ++step) {
		if (r.chance(40)) s.set_enabled(!r.chance(8));
		if (r.chance(60)) s.acknowledge_press();
		if (r.chance(15)) s.acknowledge_release();
		if (r.chance(80)) s.cabsignal_reset();
		if (r.chance(60)) s.set_cabsignal();
		if (r.chance(50)) s.set_cabsignal_lock(r.chance(4));
		if (r.chance(60)) shunting = r.chance(3);
		if (r.chance(60)) neutral = r.chance(2);
		if (r.chance(30)) speed = r.pick({0.0, 5.0, 10.0, 25.0, 60.0});
		if (r.chance(50)) power = !r.chance(6);
		if (r.chance(60)) cab = r.below(3) - 1;
		if (r.chance(200)) {
			auto const state{s.state()};
			TSecuritySystem other{s};
			other.set_enabled(false);
			other.state(state);
			s = other;
		}
		s.set_shunt_mode(shunting);
		s.set_neutral(neutral);
		s.update(0.1, speed, power, cab);
		Line l{step % every == every - 1};
		if (l.on)
			std::printf("security %d %d", seed, step);
		for (bool v : {s.is_blinking(), s.is_vigilance_blinking(), s.is_cabsignal_blinking(), s.is_beeping(), s.is_cabsignal_beeping(), s.is_braking(), s.is_engine_blocked()})
			l.whole(v);
		for (double v : s.state())
			l.number(v);
		l.end();
	}
}

int main(int argc, char **argv) {
	// the seeds of each, the steps of a run and how many of them a line stands for
	if (argc != 6)
		return 1;
	int const seeds = std::atoi(argv[2]), steps = std::atoi(argv[3]), every = std::atoi(argv[4]), first = std::atoi(argv[5]);
	std::string const what{argv[1]};
	for (int seed = first; seed < first + seeds; ++seed)
		if (what == "onboard")
			onboard(seed, steps, every);
		else if (what == "curves")
			curves(seed);
		else if (what == "security")
			security(seed, steps, every);
	return 0;
}
