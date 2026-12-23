#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Runs the scenarios of this folder, all of them or those named, through tools/cpp-reference (built before, see its
# README.md), and writes the values of every vehicle of the installation as it is put down, for the tests which compare with
# the original:
#   sh crates/rsz-physics/tests/reference/run.sh [<scenario>|params]...
#   RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference cargo test -p rsz-physics ... -- --ignored
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
ref=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
out=$(printf %s "${RSZ_REF_PHYSICS:-D:/ruszyna-target/rsz-physics/reference}" | tr '\\' /)
mkdir -p "$out"
if [ $# -eq 0 ]; then
	set -- $(ls "$here"/*.txt | sed 's|.*/||;s|\.txt$||;/^columns$/d') params
fi
for scenario in "$@"; do
	if [ "$scenario" = params ]; then
		RSZ_REF_RUNS="${RSZ_REF_RUNS:-4}" sh "$here/../../../../tools/cpp-reference/params-all.sh" "$out/params" --set-up > "$out/params.log" 2>&1 ||
			{ echo "params: FAILED, see $out/params.log" >&2; exit 1; }
		echo "params: $out/params"
		continue
	fi
	# what is compared of every scenario, and what the part a scenario is named after compares besides: `air_hoses.txt` has
	# the columns of `air.columns` too
	cat "$here/columns.txt" $(ls "$here/${scenario%%_*}.columns" 2>/dev/null) > "$out/$scenario.columns"
	"$ref/bin/cpp-reference.exe" run "$here/$scenario.txt" --columns "$out/$scenario.columns" --out "$out" > "$out/$scenario.log" 2>&1 ||
		{ echo "$scenario: FAILED, see $out/$scenario.log" >&2; exit 1; }
	echo "$scenario: $out/$scenario.csv"
done
