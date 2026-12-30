#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Makes an image to drag RuSzyna.app from, out of what `cargo xtask dist` has made on a Mac: tools/package/macos/dmg.sh dist/ruszyna-...
# Signed "ad hoc", which is enough for one's own Mac. For others: SIGN_AS="Developer ID Application: ..." and then notarytool.
set -eu
folder=${1:?the folder which cargo xtask dist has made}
app="$folder/RuSzyna.app"
[ -d "$app" ] || { echo "$app isn't there" >&2; exit 1; }
sign=${SIGN_AS:--}
# notarytool wants the hardened runtime, which also takes the microphone away from a program without an entitlement: no use of it "ad hoc"
runtime=
[ "$sign" = - ] || runtime="--options runtime"
for program in "$app"/Contents/MacOS/*; do
  codesign --force $runtime --timestamp=none --sign "$sign" "$program"
done
codesign --force $runtime --timestamp=none --sign "$sign" "$app"
codesign --verify --strict "$app"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
cp "$folder"/*.txt "$folder/LICENSE" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -volname RuSzyna -srcfolder "$stage" -ov -format UDZO "$folder.dmg"
