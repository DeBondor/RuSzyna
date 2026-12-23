#!/bin/env bash
# SPDX-License-Identifier: MPL-2.0
# Compiles the weather of MaSzyna with our program around it and runs it; see README.md here.
#   RSZ_CPP_DIR             the C++ sources of MaSzyna, read only
#   RSZ_GLM_DIR             the folder with glm/glm.hpp
#   RSZ_JSON_DIR            the folder with nlohmann/json.hpp
#   RSZ_WEATHER_REFERENCE   where the objects, the program and the results go
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
command -v g++ >/dev/null || . /d/ruszyna-toolchain/env.sh
cpp=$(printf %s "${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}" | tr '\\' /)
glm=$(printf %s "${RSZ_GLM_DIR:-D:/maszyna-mp/src/ref/glm}" | tr '\\' /)
json=$(printf %s "${RSZ_JSON_DIR:-D:/maszyna-mp/src/ref/json/include}" | tr '\\' /)
out=$(printf %s "${RSZ_WEATHER_REFERENCE:-D:/ruszyna-target/rsz-weather/reference}" | tr '\\' /)
mkdir -p "$out/obj" "$out/tmp"
# the temporary files of the compiler too stay off the drive C:
export TMP="$out/tmp" TEMP="$out/tmp" TMPDIR="$out/tmp"

# what stands in files which need the whole game is cut out of them
environment=$out/obj/environment_part.cpp
tr -d '\r' <"$cpp/simulation/simulationenvironment.cpp" >"$out/obj/simulationenvironment.txt"
cut() { sed -n "$1" "$out/obj/simulationenvironment.txt"; }
{
	echo '#include "stdafx.h"'
	for header in simulation/simulationenvironment utilities/Globals utilities/utilities utilities/color environment/psychrometry; do
		echo "#include \"$header.h\""
	done
	echo 'namespace {'
	cut '/^\/\/ turbidity of the sky under/,/^} \/\/ namespace/p'
	echo 'void'
	cut '/^world_environment::compute_weather() const {/,/^}/p'
	echo 'void world_environment::light() {'
	cut '/^    float twilightfactor = std::clamp/,/^    Global.Period = /p'
	echo '}'
	echo 'void'
	cut '/^world_environment::update_wind(/,/^}/p'
	echo 'void'
	cut '/^world_environment::update_described_wind(/,/^}/p'
} >"$environment"
map=$out/obj/map_part.cpp
{
	echo '#include "stdafx.h"'
	echo '#include "editor/editorGeoMap.hpp"'
	tr -d '\r' <"$cpp/editor/editorGeoMap.cpp" |
		sed -n '/^double constexpr k\(Semi\|Flat\|Scale\|False\|Central\)/p'
	echo 'namespace editor_geo {'
	tr -d '\r' <"$cpp/editor/editorGeoMap.cpp" | sed -n '/^glm::dvec2 to_degrees(/,/^}/p'
	echo '}'
} >"$map"

# the flags which decide the results: SSE2, nothing fused, nothing reordered
flags="-std=c++20 -O2 -msse2 -mfpmath=sse -ffp-contract=off -fno-fast-math -w -fno-access-control"
objects=
for source in "$cpp"/environment/{weather,climate,climatestations,snowcover,railsurface,sun,moon,skydome,liveweatherreport}.cpp \
	"$cpp/physics/weatherphysics.cpp" "$environment" "$map" "$here/main.cpp"; do
	object=$out/obj/$(basename "$source" .cpp).o
	objects="$objects $object"
	echo "$source"
	g++ $flags -I"$here/shim" -I"$cpp" -I"$glm" -I"$json" -c -o "$object" "$source"
done
g++ -static -o "$out/reference.exe" $objects

cd "$out"
./reference.exe tables
index=0
while read -r latitude longitude; do
	./reference.exe year "$index" "$latitude" "$longitude"
	index=$((index + 1))
done <<PLACES
0 0
52.2 21
49.3 19.95
54.4 18.6
51.1 17
54.1 22.9
PLACES

# the part of a year kept in ../reference/year.txt: every thirtieth hour of the first thirty days in the mountains
width=$(($(wc -c <year2.bin) / 8760))
od -An -v -tf8 -w$width -N $((width * 720)) year2.bin |
	awk 'NR % 30 == 0 { for (i = 1; i <= NF; i++) printf "%.9g%s", $i, i < NF ? " " : "\n" }' >year.txt
