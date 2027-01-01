#!/usr/bin/env python3
# SPDX-License-Identifier: MPL-2.0
# Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tools/macos/install_gog.py
"""Unpacks a MaSzyna GOG offline installer on macOS (or Linux) for RuSzyna.

Takes `setup_maszyna_*.exe` (with its `.bin` parts beside it), unpacks the game
content with `innoextract`, merges any `app/` subdirectory into the target
folder, and removes Windows-only executables, DLLs, and bundled Windows Python
(~700 MiB). RuSzyna itself runs from `RuSzyna.app` and points at the unpacked
content folder; it does not need anything copied into that folder.

  python3 tools/package/macos/install_gog.py \
      --installer ~/Downloads/setup_maszyna_<version>.exe \
      --target ~/Games/MaSzyna

The target folder must be new or empty so an existing installation is never
touched. On macOS, install `innoextract` via Homebrew: `brew install innoextract`.
"""

import argparse
import shutil
import subprocess
import sys
from pathlib import Path

# Entries in the game folder that only Windows runs: whole folders, and files at its top.
WINDOWS_FOLDERS = {"python64", "__redist", "commonappdata", "programy_na_potrzeby_symulatora", "tmp"}
WINDOWS_FILES = {"bin_win_x64.zip", "bin_linux_x64.zip"}
WINDOWS_SUFFIXES = {".exe", ".dll", ".pdb", ".map", ".bat"}


def windows_only(relative: Path) -> bool:
    """Whether the entry of the game folder at this relative path is Windows-only."""
    if not relative.parts:
        return False
    top = relative.parts[0].lower()
    if top in WINDOWS_FOLDERS:
        return True
    return len(relative.parts) == 1 and (top in WINDOWS_FILES or relative.suffix.lower() in WINDOWS_SUFFIXES)


def merge(source: Path, target: Path) -> None:
    """Moves entries that `source` has and `target` lacks into `target`, folder by folder."""
    for entry in source.iterdir():
        there = target / entry.name
        if not there.exists():
            shutil.move(str(entry), str(there))
        elif entry.is_dir() and there.is_dir():
            merge(entry, there)


def size_of(path: Path) -> int:
    if path.is_file() or path.is_symlink():
        return path.lstat().st_size
    return sum(p.lstat().st_size for p in path.rglob("*") if p.is_file())


def leave_out_windows_only(target: Path) -> int:
    removed = 0
    for entry in sorted(target.iterdir()):
        if not windows_only(entry.relative_to(target)):
            continue
        removed += size_of(entry)
        if entry.is_dir() and not entry.is_symlink():
            shutil.rmtree(entry)
        else:
            entry.unlink()
    return removed


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--installer", required=True, type=Path, help="setup_maszyna_*.exe from GOG")
    parser.add_argument("--target", required=True, type=Path, help="new or empty folder for the MaSzyna content")
    args = parser.parse_args()

    target = args.target.expanduser().resolve()
    installer = args.installer.expanduser().resolve()
    if not installer.is_file():
        sys.exit(f"no installer {installer}")
    if target.exists() and (not target.is_dir() or any(target.iterdir())):
        sys.exit(f"{target} is not an empty folder: choose a new one")
    innoextract = shutil.which("innoextract")
    if innoextract is None:
        sys.exit("no innoextract: on macOS run `brew install innoextract`")

    print(f"Unpacking {installer.name} into {target} (a few minutes)...", flush=True)
    target.mkdir(parents=True, exist_ok=True)
    subprocess.run(
        [innoextract, "--gog", "--exclude-temp", "--quiet", "--output-dir", str(target), "--", str(installer)],
        check=True,
    )

    if (target / "app").is_dir():
        merge(target / "app", target)
        shutil.rmtree(target / "app")

    removed = leave_out_windows_only(target)
    print(f"Left out Windows-only files: {removed / 2**20:.0f} MiB")
    print(f"MaSzyna content is ready in {target}. Open RuSzyna and select this folder if it is not found automatically.")


if __name__ == "__main__":
    main()
