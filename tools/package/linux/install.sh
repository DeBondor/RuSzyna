#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Installs RuSzyna for this user, into ~/.local/opt/ruszyna, with an entry in the menu and the ruszyna:// links.
# Another folder: ./install.sh --to FOLDER. On the desktop, too: ./install.sh --desktop. Removing it: ruszyna program remove
set -eu
cd "$(dirname "$0")"
# unpackers without the rights of files leave the programs without theirs
chmod +x ruszyna ruszyna-launcher ruszyna-game rsz-server rsz-pyhost rsz-check
exec ./ruszyna program install "$@"
