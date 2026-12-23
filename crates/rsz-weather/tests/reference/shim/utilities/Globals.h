// SPDX-License-Identifier: MPL-2.0
// The settings of the game the weather reads, with the values it has by default.
#pragma once
#include "stdafx.h"
#include "physics/weatherphysics.h"

struct global_light
{
	glm::vec3 position, direction;
	glm::vec4 diffuse{0.f, 0.f, 0.f, 1.f}, specular, ambient;
};

struct global_settings
{
	enum class weather_mode { scenery, manual, automatic, preset, live };
	weather_mode WeatherMode{weather_mode::scenery};
	std::vector<std::string> WeatherManual;
	std::string WeatherPreset{"random"};
	bool WeatherSceneryModel{false};
	bool weather_model() const { return WeatherSceneryModel || (WeatherMode != weather_mode::scenery); }
	float WeatherLiveInterval{300.f};
	float AirTemperature{15.f};
	float Overcast{0.1f};
	float fFogEnd{7500.f};
	float fTurbidity{3.f};
	std::string SceneryFile, asCurrentSceneryPath, Weather, Period;
	float m_skysaturationcorrection{1.65f};
	float m_skyhuecorrection{0.5f};
	float SunAngle{0.f};
	global_light DayLight;
	float gfx_moonlight{1.f};
	double fLuminance{1.0};
	glm::vec3 FogColor;
	float FrictionWeatherFactor{1.f};
	weather_physics::settings physics_weather;
};
extern global_settings Global;
inline bool EditorModeFlag{false};
