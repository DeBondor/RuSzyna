// SPDX-License-Identifier: MPL-2.0
// Stand-ins for what utilities/motiontelemetry.cpp and utilities/headtrack.cpp use of the rest of the game. See generate.cpp.
// The vector functions do the same operations in the same order as those of the GLM library, which the game uses.
#pragma once

#include <array>
#include <bit>
#include <chrono>
#include <cmath>
#include <cstdlib>
#include <cstring>
#include <math.h>
#include <memory>
#include <span>
#include <stdlib.h>
#include <string>
#include <vector>

namespace glm
{
template <class T> struct vec3_of
{
	T x, y, z;
	vec3_of() : x(0), y(0), z(0) {}
	vec3_of(T a, T b, T c) : x(a), y(b), z(c) {}
	vec3_of &operator/=(T s) { x /= s; y /= s; z /= s; return *this; }
	template <class U> vec3_of &operator*=(U s) { x *= static_cast<T>(s); y *= static_cast<T>(s); z *= static_cast<T>(s); return *this; }
};
template <class T> vec3_of<T> operator+(vec3_of<T> const &a, vec3_of<T> const &b) { return {a.x + b.x, a.y + b.y, a.z + b.z}; }
template <class T> vec3_of<T> operator-(vec3_of<T> const &a, vec3_of<T> const &b) { return {a.x - b.x, a.y - b.y, a.z - b.z}; }
template <class T> vec3_of<T> operator*(vec3_of<T> const &a, T s) { return {a.x * s, a.y * s, a.z * s}; }
template <class T> vec3_of<T> operator/(vec3_of<T> const &a, T s) { return {a.x / s, a.y / s, a.z / s}; }
template <class T> T dot(vec3_of<T> const &a, vec3_of<T> const &b)
{
	vec3_of<T> const p{a.x * b.x, a.y * b.y, a.z * b.z};
	return p.x + p.y + p.z;
}
template <class T> vec3_of<T> cross(vec3_of<T> const &a, vec3_of<T> const &b)
{
	return {a.y * b.z - b.y * a.z, a.z * b.x - b.z * a.x, a.x * b.y - b.x * a.y};
}
template <class T> vec3_of<T> normalize(vec3_of<T> const &v) { return v * (T(1) / std::sqrt(dot(v, v))); }
template <class T> T degrees(T radians) { return radians * static_cast<T>(57.295779513082320876798154814105); }

template <class T> struct mat3_of
{
	vec3_of<T> columns[3]{{1, 0, 0}, {0, 1, 0}, {0, 0, 1}};
};
template <class T> vec3_of<T> operator*(mat3_of<T> const &m, vec3_of<T> const &v)
{
	auto const &c{m.columns};
	return {c[0].x * v.x + c[1].x * v.y + c[2].x * v.z, c[0].y * v.x + c[1].y * v.y + c[2].y * v.z, c[0].z * v.x + c[1].z * v.y + c[2].z * v.z};
}
using dvec3 = vec3_of<double>;
using vec3 = vec3_of<float>;
using ivec3 = vec3_of<int>;
using dmat3 = mat3_of<double>;
using mat3 = mat3_of<float>;

// yawPitchRoll(angles.z, angles.x, angles.y)
inline mat3 orientate3(vec3 const &angles)
{
	float const ch{std::cos(angles.z)}, sh{std::sin(angles.z)}, cp{std::cos(angles.x)}, sp{std::sin(angles.x)}, cb{std::cos(angles.y)}, sb{std::sin(angles.y)};
	mat3 m;
	m.columns[0] = {ch * cb + sh * sp * sb, sb * cp, -sh * cb + ch * sp * sb};
	m.columns[1] = {-ch * sb + sh * sp * cb, cb * cp, sb * sh + ch * sp * cb};
	m.columns[2] = {sh * cp, -sp, ch * cp};
	return m;
}
} // namespace glm

#include "utilities/motiontelemetry.h"

struct global_settings
{
	motiontelemetry::conf_t motiontelemetry_conf;
	int iPause = 0;
	struct
	{
		std::string joy;
		glm::ivec3 move_axes, rot_axes;
		glm::vec3 move_mul, rot_mul;
	} headtrack_conf;
	glm::vec3 viewport_move;
	glm::mat3 viewport_rotate;
};
extern global_settings Global;
void WriteLog(std::string const &text);
namespace Timer
{
double GetTime();
double GetDeltaTime();
} // namespace Timer

struct vehicle_stand_in
{
	glm::dvec3 position, front, up, left;
	glm::dvec3 VectorFront() const { return front; }
	glm::dvec3 VectorUp() const { return up; }
	glm::dvec3 VectorLeft() const { return left; }
	glm::dvec3 GetPosition() const { return position; }
};
struct physics_stand_in
{
	double v = 0, n = 0, vert = 0, sv = 0;
	int CabActive = 0;
	double V() const { return v; }
	double AccN() const { return n; }
	double AccVert() const { return vert; }
	double AccSVBased() const { return sv; }
};
struct TTrain
{
	vehicle_stand_in dynamic;
	physics_stand_in occupied;
	vehicle_stand_in const *Dynamic() const { return &dynamic; }
	physics_stand_in const *Occupied() const { return &occupied; }
};
namespace simulation
{
extern TTrain const *Train;
}
namespace world_geometry
{
struct body
{
	bool round = false;
	bool curved() const { return round; }
};
body const &current_body();
glm::dmat3 local_frame(body const &Body, glm::dvec3 const &Point);
} // namespace world_geometry

inline constexpr std::size_t GLFW_JOYSTICK_1 = 0, GLFW_JOYSTICK_LAST = 15;
int glfwJoystickPresent(int id);
char const *glfwGetJoystickName(int id);
float const *glfwGetJoystickAxes(int id, int *count);
