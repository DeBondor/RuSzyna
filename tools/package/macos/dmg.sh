#!/bin/sh
# SPDX-License-Identifier: MPL-2.0
# Makes an image to drag RuSzyna.app from, out of what `cargo xtask dist` has made on a Mac:
#   tools/package/macos/dmg.sh dist/ruszyna-...
# Signed "ad hoc" by default, which is enough for one's own Mac.
# For distribution:
#   SIGN_AS="Developer ID Application: ..." tools/package/macos/dmg.sh dist/ruszyna-...
# Optional notarisation (requires a Developer ID in SIGN_AS):
#   NOTARIZE_PROFILE="<keychain profile>"  (from `xcrun notarytool store-credentials`)
#   or APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD in the environment.
set -eu
folder=${1:?the folder which cargo xtask dist has made}
app="$folder/RuSzyna.app"
[ -d "$app" ] || { echo "$app isn't there" >&2; exit 1; }
script_dir=$(cd "$(dirname "$0")" && pwd)
entitlements=${ENTITLEMENTS:-"$script_dir/entitlements.plist"}
sign=${SIGN_AS:--}

sign_item() {
  if [ "$sign" = - ]; then
    codesign --force --timestamp=none --sign - "$1"
  else
    codesign --force --options runtime --timestamp --entitlements "$entitlements" --sign "$sign" "$1"
  fi
}

for program in "$app"/Contents/MacOS/*; do
  sign_item "$program"
done
sign_item "$app"
codesign --verify --deep --strict "$app"

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
cp -R "$app" "$stage/"
cp "$folder"/*.txt "$folder/LICENSE" "$stage/"
ln -s /Applications "$stage/Applications"
dmg="$folder.dmg"
hdiutil create -volname RuSzyna -srcfolder "$stage" -ov -format UDZO "$dmg"

if [ "$sign" != - ]; then
  codesign --force --timestamp --sign "$sign" "$dmg"
fi

if [ -n "${NOTARIZE_PROFILE:-}" ]; then
  [ "$sign" != - ] || { echo "notarisation requires a Developer ID in SIGN_AS" >&2; exit 1; }
  xcrun notarytool submit "$dmg" --keychain-profile "$NOTARIZE_PROFILE" --wait
  xcrun stapler staple "$dmg"
elif [ -n "${APPLE_ID:-}" ] && [ -n "${APPLE_TEAM_ID:-}" ] && [ -n "${APPLE_APP_PASSWORD:-}" ]; then
  [ "$sign" != - ] || { echo "notarisation requires a Developer ID in SIGN_AS" >&2; exit 1; }
  xcrun notarytool submit "$dmg" \
    --apple-id "$APPLE_ID" \
    --team-id "$APPLE_TEAM_ID" \
    --password "$APPLE_APP_PASSWORD" \
    --wait
  xcrun stapler staple "$dmg"
fi
