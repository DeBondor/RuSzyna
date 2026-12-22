#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Runs the scenarios, all of them or those named (run-all.sh eu07_passenger collision), several at once, and writes
# <scenario>.csv, <scenario>.ops.csv and <scenario>.log (the summary) to $RSZ_REF_OUT/out.
#   RSZ_MASZYNA_DIR   the installation of MaSzyna, read only
#   RSZ_REF_OUT       as for build.sh
#   RSZ_REF_CSV       another folder for the results
#   RSZ_REF_RUNS      processes at once, 8 by default
#   RSZ_REF_COLUMNS   another list of columns than columns.txt
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
ref=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
out=$(printf %s "${RSZ_REF_CSV:-$ref/out}" | tr '\\' /)
export here ref out
export RSZ_MASZYNA_DIR="${RSZ_MASZYNA_DIR:-D:/SteamLibrary/steamapps/common/MaSzyna}"
export RSZ_CPP_DIR="${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}"
export columns="${RSZ_REF_COLUMNS:-$here/columns.txt}"
mkdir -p "$out"
if [ $# -eq 0 ]; then
	set -- $(ls "$here"/scenarios/*.txt | sed 's|.*/||;s|\.txt$||')
fi
printf '%s\n' "$@" | xargs -P "${RSZ_REF_RUNS:-8}" -I{} sh -c '
	sh "$here/wait-for-memory.sh"
	if "$ref/bin/cpp-reference.exe" run "$here/scenarios/{}.txt" --columns "$columns" --out "$out" > "$out/{}.log" 2>&1; then
		echo "{}: $(sed -n "s/ rows of / rows, /p" "$out/{}.log")"
	else
		echo "{}: FAILED, see $out/{}.log" >&2
		exit 1
	fi'
