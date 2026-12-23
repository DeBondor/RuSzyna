// SPDX-License-Identifier: MPL-2.0
// The environment without its sounds, stars and clouds. light() is the part of update() which makes the light.
#pragma once
#include "stdafx.h"
#include "environment/moon.h"
#include "environment/skydome.h"
#include "environment/sun.h"
#include "environment/weather.h"

struct basic_wind
{
	float azimuth, azimuth_change, velocity, velocity_change, change_time;
	glm::vec3 vector;
};

class world_environment
{
  public:
	void compute_weather() const;
	void light();
	void update_wind(float);
	void update_described_wind(float);
	cSun const &sun() const { return m_sun; }
	world_weather &weather() { return m_weather; }

	cSun m_sun;
	cMoon m_moon;
	CSkyDome m_skydome;
	world_weather m_weather;
	float m_lightintensity;
	basic_wind m_wind{};
};
namespace simulation
{
extern world_environment Environment;
}
