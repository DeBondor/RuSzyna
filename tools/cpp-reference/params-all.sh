#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Writes the parsed parameters of every .fiz of the installation, a file each below the folder given:
#   params-all.sh [<folder>] [options of cpp-reference params: --set-up, --changed, --column <pattern>]
# by default to $RSZ_REF_OUT/out/params. The variables are those of run-all.sh; RSZ_REF_RUNS processes share the files.
set -eu
here=$(cd "$(dirname "$0")" && (pwd -W 2>/dev/null || pwd))
ref=$(printf %s "${RSZ_REF_OUT:-D:/ruszyna-target/cpp-reference}" | tr '\\' /)
out="$ref/out/params"
case "${1:---}" in
--*) ;;
*)
	out=$(printf %s "$1" | tr '\\' /)
	shift
	;;
esac
export RSZ_MASZYNA_DIR="${RSZ_MASZYNA_DIR:-D:/SteamLibrary/steamapps/common/MaSzyna}"
export RSZ_CPP_DIR="${RSZ_CPP_DIR:-D:/maszyna-rust-plan/research/maszyna-staging}"
n=${RSZ_REF_RUNS:-8}
mkdir -p "$out"
sh "$here/wait-for-memory.sh"
seq 0 $((n - 1)) | xargs -P "$n" -I{} "$ref/bin/cpp-reference.exe" params --part "{}/$n" --out "$out" "$@"
