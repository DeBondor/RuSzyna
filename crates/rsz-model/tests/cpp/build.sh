#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Builds the program tests/eu07m/reference.rs compares this crate with: the reading and writing of .ng3d files of MaSzyna as they
# are in $RSZ_CPP_DIR, with model.cpp around them.
#   RSZ_CPP_DIR            the C++ sources of MaSzyna, read only
#   RSZ_GLM_DIR            a copy of GLM (the folder with glm/glm.hpp), a submodule of theirs
#   RSZ_MESHOPTIMIZER_DIR  a copy of meshoptimizer (the folder with meshoptimizer.h), another one
#   RSZ_FORMATS_OUT        where the objects and model.exe go, by default D:/ruszyna-target/formats/scratch/cpp-model
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
command -v g++ >/dev/null || . /d/ruszyna-toolchain/env.sh
cpp=$(printf %s "${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}" | tr '\\' /)
glm=${RSZ_GLM_DIR:-D:/maszyna-mp/src/ref/glm}
meshoptimizer=${RSZ_MESHOPTIMIZER_DIR:-D:/maszyna-mp/src/ref/meshoptimizer/src}
out=${RSZ_FORMATS_OUT:-D:/ruszyna-target/formats/scratch/cpp-model}
shim="$here/../../../../tools/cpp-reference/shim"
mkdir -p "$out"
export TMP="$out" TEMP="$out" TMPDIR="$out"
flags="-O2 -w -pipe -ffp-contract=off"
includes="-I$shim -I$cpp -I$cpp/ref/glad/include -I$cpp/ref/zstd -I$glm -I$meshoptimizer"
objects=
compile() { # source, object, compiler with its flags
	objects="$objects $out/$2.o"
	[ "$out/$2.o" -nt "$1" ] && return
	echo "$2"
	$3 $flags $includes -c -o "$out/$2.o" "$1"
}
compile "$cpp/ref/zstd/zstd.c" zstd gcc
for name in indexcodec vertexcodec allocator; do
	compile "$meshoptimizer/$name.cpp" $name "g++ -std=c++20"
done
for name in eu07m/eu07m_io eu07m/eu07m_store eu07m/eu07m_build eu07m/eu07m_dump skinning clip; do
	compile "$cpp/model/$name.cpp" "$(basename $name)" "g++ -std=c++20"
done
compile "$cpp/utilities/wholefile.cpp" wholefile "g++ -std=c++20"
compile "$here/model.cpp" model "g++ -std=c++20"
g++ -static -s -o "$out/model.exe" $objects
echo "$out/model.exe"
