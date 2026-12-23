// SPDX-License-Identifier: MPL-2.0
// Runs utilities/motiontelemetry.cpp and utilities/headtrack.cpp of MaSzyna, compiled as they are, on random input and prints
// what they are given and what they give. tests/reference.rs holds the port against that.
//
// Whatever those two files include besides their own headers is replaced by surroundings.h, so nothing else of the game is
// built. In a folder for temporary files, with the g++ of w64devkit:
//
//   here=.../crates/rsz-input/tests/reference; cpp=$RSZ_CPP_DIR; export TMP=$PWD TEMP=$PWD TMPDIR=$PWD
//   mkdir -p shim/{utilities,vehicle,simulation,physics,world}
//   for h in stdafx utilities/{Globals,Logs,Timer} vehicle/Train simulation/simulation physics/vehicle world/worldgeometry; do
//     echo '#include "surroundings.h"' > shim/$h.h; done
//   g++ -std=c++20 -O2 -fno-lifetime-dse -Ishim -I$here -I$cpp $here/generate.cpp \
//     $cpp/utilities/motiontelemetry.cpp $cpp/utilities/headtrack.cpp -lws2_32 -static -o generate.exe
//   ./generate.exe 6 12 | tr -d '\r' > $here/expected.txt     # sequences and packets in each
//   ./generate.exe 4000 50 > larger.txt; RSZ_INPUT_REFERENCE=$PWD/larger.txt cargo test -p rsz-input --test reference -- --ignored --nocapture
//
// The packets go through real sockets, on this computer and on ports the system gives.

#include "surroundings.h"
#include "utilities/motiontelemetry.h"
#include "utilities/headtrack.h"
#include <winsock2.h>
#include <ws2tcpip.h>
#include <cstdint>
#include <cstdio>
#include <new>
#include <random>

global_settings Global;
static double now, delta;
double Timer::GetTime() { return now; }
double Timer::GetDeltaTime() { return delta; }
void WriteLog(std::string const &) {}
TTrain const *simulation::Train;
static world_geometry::body world;
static glm::dmat3 frame;
world_geometry::body const &world_geometry::current_body() { return world; }
glm::dmat3 world_geometry::local_frame(body const &, glm::dvec3 const &) { return frame; }

static std::vector<float> axes;
int glfwJoystickPresent(int id) { return id == 1; }
char const *glfwGetJoystickName(int) { return "stand-in"; }
float const *glfwGetJoystickAxes(int, int *count) { *count = (int)axes.size(); return axes.data(); }

// the last position, speed and turn are not set by the original; here they start as zeros
void *operator new(std::size_t size) { return std::calloc(1, size); }
void operator delete(void *memory) noexcept { std::free(memory); }
void operator delete(void *memory, std::size_t) noexcept { std::free(memory); }

static std::mt19937_64 source(20261223);
static double unit() { return (source() >> 11) * 0x1p-53; }
static double between(double low, double high) { return low + (high - low) * unit(); }
static bool coin() { return source() & 1; }

static void put(double value) { std::printf(" %016llx", (unsigned long long)std::bit_cast<std::uint64_t>(value)); }
static void put(glm::dvec3 const &v) { put(v.x); put(v.y); put(v.z); }
static void put(float value) { std::printf(" %08x", std::bit_cast<std::uint32_t>(value)); }

static void turn(double yaw, double pitch, double roll, glm::dvec3 &front, glm::dvec3 &up, glm::dvec3 &left)
{
	front = {std::sin(yaw) * std::cos(pitch), std::sin(pitch), std::cos(yaw) * std::cos(pitch)};
	glm::dvec3 const left0{std::cos(yaw), 0.0, -std::sin(yaw)};
	glm::dvec3 const up0{glm::cross(front, left0)};
	left = left0 * std::cos(roll) + up0 * std::sin(roll);
	up = up0 * std::cos(roll) - left0 * std::sin(roll);
}

static void motion(int packets)
{
	bool const tcp{coin()};
	SOCKET const listener{socket(AF_INET, tcp ? SOCK_STREAM : SOCK_DGRAM, 0)};
	sockaddr_in address{};
	address.sin_family = AF_INET;
	address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
	int length{sizeof(address)};
	if (bind(listener, (sockaddr *)&address, length) || getsockname(listener, (sockaddr *)&address, &length) || (tcp && listen(listener, 1)))
		std::exit(1);

	auto &conf{Global.motiontelemetry_conf};
	conf = {true, tcp ? "tcp" : "udp", "127.0.0.1", std::to_string(ntohs(address.sin_port)), 0.0f, coin(), coin(), coin(), (float)between(0.0, 3.0)};
	auto const original{std::make_unique<motiontelemetry>()};
	SOCKET const receiver{tcp ? accept(listener, nullptr, nullptr) : listener};

	world.round = source() % 4 == 0;
	if (world.round)
		turn(between(-3.0, 3.0), between(-1.5, 1.5), between(-3.0, 3.0), frame.columns[0], frame.columns[1], frame.columns[2]);
	std::printf("motion %d %d %d %d", conf.includegravity, conf.fwdposbased, conf.latposbased, world.round);
	put(conf.axlebumpscale);
	put(frame.columns[0]); put(frame.columns[1]); put(frame.columns[2]);
	std::printf("\n");

	TTrain train;
	simulation::Train = &train;
	auto &vehicle{train.dynamic};
	auto &physics{train.occupied};
	now = between(0.0, 90000.0);
	vehicle.position = {between(-9e4, 9e4), between(-50.0, 900.0), between(-9e4, 9e4)};
	double yaw{between(-3.2, 3.2)}, pitch{between(-0.05, 0.05)}, roll{between(-0.12, 0.12)};
	bool const wild{source() % 4 == 0}; // a vehicle lying about, not only one on its wheels
	physics.v = between(-45.0, 45.0);
	physics.CabActive = coin() ? 1 : coin() ? -1 : 0;
	for (int i{0}; i < packets; ++i)
	{
		delta = between(0.001, 0.05);
		now += delta;
		yaw += between(-0.02, 0.02);
		pitch = wild ? between(-1.5, 1.5) : pitch + between(-0.002, 0.002);
		roll = wild ? between(-3.1, 3.1) : roll + between(-0.01, 0.01);
		turn(yaw, pitch, roll, vehicle.front, vehicle.up, vehicle.left);
		if (source() % 16 == 0)
			turn(0.0, 0.0, 0.0, vehicle.front, vehicle.up, vehicle.left); // the numbers of a level, straight track
		physics.v += between(-0.1, 0.1);
		vehicle.position = vehicle.position + vehicle.front * (physics.v * delta);
		physics.n = between(-1.5, 1.5);
		physics.vert = between(-1.0, 1.0);
		physics.sv = between(-3.0, 3.0);
		original->update();
		float packet[13]{};
		int const got{recv(receiver, (char *)packet, sizeof(packet), 0)};
		if (got != 48)
			std::exit(2);
		std::printf("packet %d", physics.CabActive);
		put(now); put(delta);
		put(vehicle.position); put(vehicle.front); put(vehicle.up); put(vehicle.left);
		put(physics.v); put(physics.n); put(physics.vert); put(physics.sv);
		for (int k{0}; k < 12; ++k)
			put(packet[k]);
		std::printf("\n");
	}
	simulation::Train = nullptr;
	closesocket(receiver);
	if (tcp)
		closesocket(listener);
}

static void head()
{
	auto &conf{Global.headtrack_conf};
	conf.joy = "stand-in";
	auto const axis{[] { return (int)(source() % 9) - 1; }};
	auto const factor{[] { return (float)between(-3.0, 3.0); }};
	conf.move_axes = {axis(), axis(), axis()};
	conf.rot_axes = {axis(), axis(), axis()};
	conf.move_mul = {factor(), factor(), factor()};
	conf.rot_mul = {factor(), factor(), factor()};
	axes.resize(source() % 9);
	for (auto &value : axes)
		value = (float)between(-1.0, 1.0);
	headtrack original;
	original.update(); // finds the device
	original.update();
	std::printf("head %d %d %d %d %d %d", conf.move_axes.x, conf.move_axes.y, conf.move_axes.z, conf.rot_axes.x, conf.rot_axes.y, conf.rot_axes.z);
	for (auto const &v : {conf.move_mul, conf.rot_mul, Global.viewport_move, Global.viewport_rotate.columns[0], Global.viewport_rotate.columns[1], Global.viewport_rotate.columns[2]})
	{
		put(v.x); put(v.y); put(v.z);
	}
	for (float const value : axes)
		put(value);
	std::printf("\n");
}

int main(int, char **arguments)
{
	WSADATA data;
	if (WSAStartup(MAKEWORD(2, 2), &data))
		return 1;
	int const sequences{std::atoi(arguments[1])}, packets{std::atoi(arguments[2])};
	for (int i{0}; i < sequences; ++i)
	{
		motion(packets);
		head();
	}
}
