#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Builds cpp-reference: the vehicle physics of MaSzyna as it is in $RSZ_CPP_DIR, with our program around it.
#   RSZ_CPP_DIR     the C++ sources of MaSzyna, read only
#   RSZ_GLM_DIR     a copy of GLM (the folder with glm/glm.hpp); by default ref/glm of the sources, a submodule of theirs
#   RSZ_REF_OUT     where the objects, the binary and the results go, by default D:/ruszyna-target/cpp-reference
#   RSZ_REF_JOBS    compilers at once, by default and at most 3
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
command -v g++ >/dev/null || . /d/ruszyna-toolchain/env.sh
cpp=$(printf %s "${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}" | tr '\\' /)
out=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
glm=$(printf %s "${RSZ_GLM_DIR:-}" | tr '\\' /)
if [ -z "$glm" ]; then
	for glm in "$cpp/ref/glm" D:/maszyna-mp/src/ref/glm; do
		[ -f "$glm/glm/glm.hpp" ] && break
	done
fi
if [ ! -f "$glm/glm/glm.hpp" ]; then
	echo "no GLM: set RSZ_GLM_DIR to the folder which has glm/glm.hpp" >&2
	exit 1
fi
jobs=${RSZ_REF_JOBS:-3}
[ "$jobs" -le 3 ] || jobs=3
mkdir -p "$out/obj" "$out/bin" "$out/tmp"
# the temporary files of the compiler too stay off the drive C:
export TMP="$out/tmp" TEMP="$out/tmp" TMPDIR="$out/tmp"
exec make -f "$here/Makefile" -j"$jobs" HERE="$here" CPP="$cpp" GLM="$glm" OUT="$out" "$@"
