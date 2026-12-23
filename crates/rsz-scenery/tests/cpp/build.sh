#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Builds the program tests/world/reference.rs compares this crate with: the packages of MaSzyna by its own code, as it is in
# $RSZ_CPP_DIR, with world.cpp around it.
#   RSZ_CPP_DIR       the C++ sources of MaSzyna, read only
#   RSZ_GLM_DIR       a copy of GLM (the folder with glm/glm.hpp), a submodule of theirs
#   RSZ_SCENERY_OUT   where the objects and world.exe go, by default D:/ruszyna-target/formats/scratch/cpp-world
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
command -v g++ >/dev/null || . /d/ruszyna-toolchain/env.sh
cpp=$(printf %s "${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}" | tr '\\' /)
glm=${RSZ_GLM_DIR:-D:/maszyna-mp/src/ref/glm}
out=${RSZ_SCENERY_OUT:-D:/ruszyna-target/formats/scratch/cpp-world}
shim="$here/../../../../tools/cpp-reference/shim"
mkdir -p "$out"
export TMP="$out" TEMP="$out" TMPDIR="$out"
flags="-O1 -w -pipe -ffp-contract=off -ffunction-sections -fdata-sections"
includes="-I$shim -I$cpp -I$cpp/global_include -I$cpp/ref/glad/include -I$cpp/ref/zstd -I$glm"
objects=
compile() { # source, object, compiler with its flags
	objects="$objects $out/$2.o"
	[ "$out/$2.o" -nt "$1" ] && return
	echo "$2"
	$3 $flags $includes -c -o "$out/$2.o" "$1"
}
compile "$cpp/ref/zstd/zstd.c" zstd gcc
for name in utilities/parser utilities/parsertape utilities/workerpool utilities/wholefile world/worldsource \
	world/worldsourcebinary world/worldsourceprefab world/worldlogiccache world/scenarioindex world/worldtiles \
	world/worldgeometry world/worldcache scene/regionfile utilities/utilities utilities/crashdump_format scene/sn_utils; do
	compile "$cpp/$name.cpp" "$(basename $name)" "g++ -std=c++20"
done
# stdafx.h of MaSzyna has the Windows headers, ours has not
compile "$cpp/utilities/mappedfile.cpp" mappedfile "g++ -std=c++20 -DNOMINMAX -DWIN32_LEAN_AND_MEAN -include windows.h"
compile "$here/stubs.cpp" stubs "g++ -std=c++20"
compile "$here/world.cpp" world "g++ -std=c++20"
g++ -static -s -Wl,--gc-sections -o "$out/world.exe" $objects
echo "$out/world.exe"
