#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Waits, ten minutes at most, while less than 3 GB of memory is free: others build on the same machine.
n=0
while [ $n -lt 120 ]; do
	free=$(awk '/^MemFree/{print int($2/1024)}' /proc/meminfo 2>/dev/null)
	[ "${free:-9999}" -ge 3000 ] && exit 0
	sleep 5
	n=$((n + 1))
done
