// SPDX-License-Identifier: MPL-2.0
// Runs the weather of MaSzyna and writes what it gives: rows of numbers in double precision, read by ../reference.rs, which goes
// through the same.
#include "stdafx.h"
#include "editor/editorGeoMap.hpp"
#include "environment/climate.h"
#include "environment/georeference.h"
#include "environment/liveweather.h"
#include "simulation/simulation.h"
#include "simulation/simulationenvironment.h"
#include "simulation/simulationtime.h"
#include "utilities/Globals.h"
#include "utilities/parser.h"
#include "utilities/utilities.h"
#include "world/windgust.h"

global_settings Global;
SplitMix *Draws;
scenario_time simulation::Time;
TTrain *simulation::Train{nullptr};
world_environment simulation::Environment;

void scenario_time::set(long long const Days, double const Seconds, double const Zone)
{
	using namespace std::chrono;
	sys_days const day{days{Days}};
	year_month_day const date{day};
	auto const second{static_cast<int>(std::floor(Seconds))};
	time = {};
	time.wYear = static_cast<std::uint16_t>(static_cast<int>(date.year()));
	time.wMonth = static_cast<std::uint16_t>(static_cast<unsigned>(date.month()));
	time.wDay = static_cast<std::uint16_t>(static_cast<unsigned>(date.day()));
	time.wHour = static_cast<std::uint16_t>(second / 3600);
	time.wMinute = static_cast<std::uint16_t>(second / 60 % 60);
	time.wSecond = static_cast<std::uint16_t>(second % 60);
	yearday = static_cast<int>((day - sys_days{date.year() / 1 / 1}).count()) + 1;
	bias = -Zone;
}

// no network here
live_weather::~live_weather() = default;
bool live_weather::available() { return false; }
bool live_weather::active() { return false; }
void live_weather::request(glm::dvec2 const &) {}
bool live_weather::busy() const { return false; }
std::optional<live_weather::report> live_weather::take() { return std::nullopt; }
void live_weather::reset() {}
double live_weather::wall_clock() { return 0.0; }
std::optional<glm::dvec2> georeference::scenery_origin() { return std::nullopt; }
glm::dvec2 georeference::to_degrees(glm::dvec2 const &Origin, glm::dvec3 const &) { return Origin; }

namespace
{

// a generator of rsz_core::Rng::named()
SplitMix named(std::uint64_t const Seed, std::string const &Name)
{
	std::uint64_t hash{0xcbf29ce484222325ull};
	for (unsigned char const letter : Name)
		hash = (hash ^ letter) * 0x100000001b3ull;
	return {Seed ^ hash};
}

class table
{
  public:
	explicit table(std::string const &Name) : m_file{Name, std::ios::binary} {}
	template <typename... Values> void put(Values const... Numbers)
	{
		for (double const number : {static_cast<double>(Numbers)...})
			m_file.write(reinterpret_cast<char const *>(&number), sizeof(number));
	}
	void put(glm::vec2 const &Vector) { put(Vector.x, Vector.y); }
	void put(glm::vec3 const &Vector) { put(Vector.x, Vector.y, Vector.z); }
	void put(std::optional<float> const &Value) { put(Value.value_or(-999.f)); }
	void put(weather_conditions const &Weather)
	{
		for (std::size_t i = 0; i < 4; ++i)
		{
			if (i < Weather.clouds.size())
			{
				auto const &layer{Weather.clouds[i]};
				put(1 + static_cast<int>(layer.type), layer.coverage, layer.base, layer.top, layer.density);
			}
			else
				put(0, 0, 0, 0, 0);
		}
		put(Weather.visibility, Weather.haze_height, Weather.groundfog_thickness, Weather.groundfog_visibility, Weather.fog_noise);
		put(static_cast<int>(Weather.precipitation), Weather.precipitation_intensity);
		put(Weather.cloud_wind_direction, Weather.cloud_wind_speed);
		put(Weather.wind_direction, Weather.wind_speed, Weather.wind_gust);
		for (auto const &value : {Weather.temperature, Weather.temperature_min, Weather.temperature_max, Weather.dew_point, Weather.snow_depth})
			put(value);
		put(Weather.snow_drift, Weather.snow_fresh, Weather.snow_tracks, Weather.seed);
	}

  private:
	std::ofstream m_file;
};

// all of the state, in the order of row_of() of ../reference.rs
void write_hour(table &Out, glm::vec2 const &Felt, glm::dvec2 const &Scroll)
{
	auto &environment{simulation::Environment};
	auto const &weather{environment.m_weather};
	Out.put(Global.AirTemperature, Global.Overcast, Global.fFogEnd, weather.conditions().visibility);
	Out.put(weather.humidity(), weather.wet_bulb(), weather.dew_point(), static_cast<int>(weather.falling()));
	Out.put(Felt);
	Out.put(environment.m_wind.vector.x, environment.m_wind.vector.z, Scroll.x, Scroll.y);
	Out.put(wind::Gust(glm::vec2{glm::dvec2{33.0, 71.0} - Scroll}));
	Out.put(weather.cloud_offset().x, weather.cloud_offset().y);
	auto const &snow{weather.snow()};
	Out.put(snow.depth(), snow.density(), snow.brought(), snow.fresh(), snow.wetness(), snow.drift());
	Out.put(snow.drift_wind());
	Out.put(snow.blowing(), snow.falling(), snow.plaster());
	Out.put(snow.plaster_wind());
	using enum snow_cover::ice_kind;
	for (auto const kind : {glaze, rime_hard, rime_soft, wet_snow})
		Out.put(snow.wire_ice(kind));
	auto const &rails{weather.rails().state()};
	Out.put(rails.water, rails.dirt, rails.ice, rails.leaves);
	auto &sun{environment.m_sun};
	Out.put(sun.getAngle());
	Out.put(sun.getDirection());
	Out.put(sun.getIntensity(), sun.getSiderealTime());
	auto &moon{environment.m_moon};
	Out.put(moon.getAngle());
	Out.put(moon.getDirection());
	Out.put(moon.getIntensity(), moon.getBrightness(), moon.getIllumination(), moon.getPhaseAngle(), moon.getPhase(), moon.getAngularRadius());
	Out.put(environment.m_skydome.GetAverageColor());
	Out.put(environment.m_skydome.GetAverageHorizonColor());
	Out.put(Global.DayLight.position);
	Out.put(glm::vec3{Global.DayLight.diffuse});
	Out.put(glm::vec3{Global.DayLight.ambient});
	Out.put(Global.FogColor);
	Out.put(Global.fLuminance, Global.FrictionWeatherFactor);
	Out.put(weather.conditions());
}

// another weather of the climate every six hours, coming within an hour; every fourth time the old overcast set by hand
void change_weather(long long const Change, SplitMix &Generator)
{
	auto &environment{simulation::Environment};
	if (Change % 4 == 3)
	{
		Global.Overcast = static_cast<float>(std::fmod(static_cast<double>(Change) * 0.37, 2.0));
		environment.compute_weather();
		return;
	}
	// as the panel does (widgets/weatherpanel.cpp)
	Draws = &Generator;
	auto const seed{static_cast<std::uint32_t>(Random(1, 1000000))};
	auto const place{environment.m_weather.location()};
	auto const &station{place ? climate::stations().nearest(place->x, place->y) : climate::default_station()};
	auto const month{simulation::Time.data().wMonth - 1};
	auto conditions{climate::make(station, month, climate::pick(station, month, static_cast<float>(seed % 9973u) / 9973.f), seed)};
	conditions.location = environment.m_weather.target().location;
	environment.m_weather.apply(conditions, 3600.f, true);
}

void year(int const Index, std::string const &Latitude, std::string const &Longitude)
{
	int constexpr step{60};
	long long constexpr first{19358}; // 1 January 2023; the time zone is kept from the start
	double constexpr zone{1.0};
	auto &environment{simulation::Environment};
	auto weather_draws{named(7 + Index, "weather")};
	auto wind_draws{named(7 + Index, "weather.wind")};
	Global.WeatherSceneryModel = true;
	Global.physics_weather.enabled = true;
	simulation::Time.set(first, 0.0, zone);
	environment.m_sun.init();
	environment.m_moon.init();
	environment.m_sun.set_observer(19.0, 52.0);
	environment.m_moon.set_observer(19.0, 52.0);
	environment.m_sun.update();

	auto const place{Latitude == "0" ? std::string{} : "location " + Latitude + " " + Longitude + " "};
	cParser section{place + "climate random elevation 100 endweather"};
	Draws = &weather_draws;
	environment.m_weather.reset();
	environment.m_weather.deserialize(section);
	environment.m_weather.init();
	Draws = &wind_draws;
	environment.m_wind = basic_wind{static_cast<float>(Random(0, 360)), static_cast<float>(Random(-5, 5)), static_cast<float>(Random(-2, 4)),
	                                static_cast<float>(Random(-1, 1)), static_cast<float>(Random(5, 20)), {}};

	table out{"year" + std::to_string(Index) + ".bin"};
	glm::dvec2 scroll{0.0};
	for (long long n = 1; n <= 365 * 86400 / step; ++n)
	{
		if (n % (6 * 3600 / step) == 0)
			change_weather(n / (6 * 3600 / step), weather_draws);
		auto const time{n * step};
		simulation::Time.set(first + time / 86400, static_cast<double>(time % 86400), zone);
		environment.m_sun.update();
		environment.m_weather.update(step, glm::dvec3{0.0});
		auto const felt{environment.m_weather.surface_wind()};
		Draws = &wind_draws;
		environment.update_wind(static_cast<float>(step));
		scroll = wind::Carried(scroll, environment.m_wind.vector, step);
		if (n % (3600 / step) == 0)
		{
			environment.m_sun.update();
			environment.m_moon.update(true);
			environment.light();
			write_hour(out, felt, scroll);
		}
	}
}

void write_station(table &Out, climate::station const &Station)
{
	for (int month = 0; month < 12; ++month)
	{
		for (int kind = 0; kind < static_cast<int>(climate::preset::count); ++kind)
		{
			auto const preset{static_cast<climate::preset>(kind)};
			Out.put(climate::weight(Station, month, preset));
			for (auto const seed : {1u, 77u, 123456u})
				Out.put(climate::make(Station, month, preset, seed));
		}
		for (int twentieth = 0; twentieth <= 20; ++twentieth)
			Out.put(static_cast<int>(climate::pick(Station, month, static_cast<float>(twentieth) / 20.f)));
	}
}

// an answer with some of the numbers missing, null or far from sense
std::string made_up_answer()
{
	std::ostringstream answer;
	answer << std::setprecision(6) << "{\"current\":{\"interval\":900";
	auto const number = [&](char const *Name, double const Low, double const High, int const Digits) {
		auto const chance{Random()};
		if (chance < 0.05)
			return;
		answer << ",\"" << Name << "\":";
		if (chance < 0.08)
			answer << "null";
		else if (chance < 0.11)
			answer << Random(-1e6, 1e6);
		else
		{
			auto const scale{std::pow(10.0, Digits)};
			answer << std::round(Random(Low, High) * scale) / scale;
		}
	};
	number("temperature_2m", -25, 35, 1);
	number("dew_point_2m", -28, 22, 1);
	number("relative_humidity_2m", 20, 100, 0);
	int constexpr codes[]{0, 1, 2, 3, 45, 48, 51, 53, 55, 56, 57, 61, 63, 65, 66, 67, 71, 73, 75, 77, 80, 81, 82, 85, 86, 95, 96, 99, 42};
	answer << ",\"weather_code\":" << codes[static_cast<int>(Random(0.0, 28.999))];
	for (auto const *name : {"cloud_cover", "cloud_cover_low", "cloud_cover_mid", "cloud_cover_high"})
		number(name, -30, 100, 0);
	number("wind_speed_10m", 0, 25, 2);
	number("wind_direction_10m", 0, 360, 0);
	number("wind_gusts_10m", 0, 40, 1);
	number("visibility", 0, 24000, 0);
	number("snow_depth", 0, 1, 2);
	answer << "}}";
	return answer.str();
}

void tables()
{
	table map{"map.bin"};
	for (double east = 150000.0; east < 890000.0; east += 7300.0)
		for (double north = 125000.0; north < 800000.0; north += 6700.0)
		{
			auto const place{editor_geo::to_degrees({east, north})};
			map.put(east, north, place.x, place.y);
		}
	table climates{"climate.bin"};
	write_station(climates, climate::default_station());
	for (auto const &station : climate::stations().stations())
		write_station(climates, station);

	std::ofstream answers{"answers.txt", std::ios::binary};
	std::ofstream reports{"reports.txt", std::ios::binary};
	auto generator{named(1, "answers")};
	Draws = &generator;
	for (int round = 0; round < 20000; ++round)
	{
		auto const answer{made_up_answer()};
		auto const report{live_weather::read(answer, {52.0, 21.0})};
		answers << answer << "\n";
		if (report.error.empty())
			reports << report.metar << "|" << (report.snow_depth ? std::format("{:.4f}", *report.snow_depth) : "-");
		else
			reports << "refused";
		reports << "\n";
	}
}

} // namespace

int main(int const Count, char const *const *const Words)
{
	std::string const mode{Count > 1 ? Words[1] : ""};
	if (mode == "tables" && Count == 2)
		tables();
	else if (mode == "year" && Count == 5)
		year(std::atoi(Words[2]), Words[3], Words[4]);
	else
	{
		std::cerr << "expected: tables, or year <index> <latitude> <longitude>\n";
		return 1;
	}
	return 0;
}
