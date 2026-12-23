#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Runs the scenarios of this folder, all of them or those named, through tools/cpp-reference (built before, see its
# README.md), for the tests which compare with the original:
#   sh crates/rsz-physics/tests/reference/run.sh
#   RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference cargo test -p rsz-physics ... -- --ignored
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
ref=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
out=$(printf %s "${RSZ_REF_PHYSICS:-D:/ruszyna-target/rsz-physics/reference}" | tr '\\' /)
mkdir -p "$out"
if [ $# -eq 0 ]; then
	set -- $(ls "$here"/*.txt | sed 's|.*/||;s|\.txt$||;/^columns$/d')
fi
for scenario in "$@"; do
	"$ref/bin/cpp-reference.exe" run "$here/$scenario.txt" --columns "$here/columns.txt" --out "$out" > "$out/$scenario.log" 2>&1 ||
		{ echo "$scenario: FAILED, see $out/$scenario.log" >&2; exit 1; }
	echo "$scenario: $out/$scenario.csv"
done
