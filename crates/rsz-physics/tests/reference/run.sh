#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Runs the scenarios of this folder and those of tools/cpp-reference, all of them or the ones named, through that program
# (built before, see its README.md), and writes the values of every vehicle of the installation as it is put down (`params`),
# for tests/reference.rs and examples/compare.rs:
#   sh crates/rsz-physics/tests/reference/run.sh [<scenario>|params|<folder>]...
#   RSZ_REF_PHYSICS=D:/ruszyna-target/rsz-physics/reference cargo test -p rsz-physics --test reference -- --ignored
#
# A folder has scenarios of its own, such as `compare --write-random` writes; their results go to `results` in it.
#
#   RSZ_REF_PHYSICS   where the results go, D:/ruszyna-target/rsz-physics/reference by default
#   RSZ_REF_OUT       where the program is, as for tools/cpp-reference/build.sh
#   RSZ_REF_RUNS      processes at once, 8 by default
#   RSZ_REF_EVERY     the frames between two rows, else as each scenario says; 1 finds where two runs part
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
tool="$here/../../../../tools/cpp-reference"
ref=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
out=$(printf %s "${RSZ_REF_PHYSICS:-D:/ruszyna-target/rsz-physics/reference}" | tr '\\' /)
export here tool ref out
mkdir -p "$out"
if [ $# -eq 0 ]; then
	# without the steam locomotive, which runs without a vehicle
	set -- $(ls "$here"/*.txt "$tool"/scenarios/*.txt | sed 's|.*/||;s|\.txt$||' | grep -v '^columns$\|^steam_pt31$') params
fi
for name in "$@"; do
	# the scenarios of a folder by their paths, which have a slash in them
	if [ -d "$name" ] && [ ! -f "$here/$name.txt" ]; then
		mkdir -p "$name/results"
		ls "$name"/*.txt
	else
		echo "$name"
	fi
done | xargs -P "${RSZ_REF_RUNS:-8}" -I{} sh -c '
	set -eu
	if [ {} = params ]; then
		RSZ_REF_RUNS=4 sh "$tool/params-all.sh" "$out/params" --set-up > "$out/params.log" 2>&1 ||
			{ echo "params: FAILED, see $out/params.log" >&2; exit 1; }
		echo "params: $out/params"
		exit
	fi
	name={}
	case $name in
	*/*.txt)
		scenario=$name
		out=$(dirname "$name")/results
		name=$(basename "$name" .txt) ;;
	esac
	if [ -n "${scenario:-}" ]; then
		cat "$tool/columns.txt" "$here/whole.columns" > "$out/$name.columns"
	elif [ -f "$here/$name.txt" ]; then
		# what is compared of every scenario here, and what the part one is named after compares besides: air_steps.txt has the
		# columns of air.columns too
		scenario="$here/$name.txt"
		cat "$here/columns.txt" $(ls "$here/${name%%_*}.columns" 2>/dev/null) > "$out/$name.columns"
	else
		scenario="$tool/scenarios/$name.txt"
		cat "$tool/columns.txt" "$here/whole.columns" > "$out/$name.columns"
	fi
	every=
	[ -z "${RSZ_REF_EVERY:-}" ] || every="--every $RSZ_REF_EVERY"
	"$ref/bin/cpp-reference.exe" run "$scenario" --columns "$out/$name.columns" --out "$out" $every > "$out/$name.log" 2>&1 ||
		{ echo "$name: FAILED, see $out/$name.log" >&2; exit 1; }
	echo "$name: $out/$name.csv"'
