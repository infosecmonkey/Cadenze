#!/usr/bin/env bash
# Builds a signed, notarized Cadenze .dmg for macOS (Apple Silicon).
#
# One-time setup (stores your Apple credentials in the Keychain; nothing is
# written to the repo):
#   xcrun notarytool store-credentials cadenze \
#     --apple-id <your Apple ID> --team-id <team id> --password <app-specific password>
#
# Usage: scripts/release-macos.sh            # sign + notarize
#        NOTARY_PROFILE=other scripts/release-macos.sh   # another stored profile
#        SKIP_NOTARIZE=1 scripts/release-macos.sh   # sign only (local testing)
set -euo pipefail
cd "$(dirname "$0")/.."

PROFILE="${NOTARY_PROFILE:-cadenze}"
# The Developer ID certificate in your login keychain (first match).
IDENTITY="${APPLE_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning \
  | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)}"
if [[ -z "$IDENTITY" ]]; then
  echo "No 'Developer ID Application' certificate found in the Keychain." >&2
  exit 1
fi
echo "Signing as: $IDENTITY"

APPLE_SIGNING_IDENTITY="$IDENTITY" npm run tauri -- build --bundles app

VERSION=$(node -p "require('./src-tauri/tauri.conf.json').version")
APP=src-tauri/target/release/bundle/macos/Cadenze.app

codesign --verify --deep --strict "$APP"
codesign -d --entitlements - "$APP" 2>/dev/null | grep -q audio-input \
  || { echo "Microphone entitlement missing from the signed app" >&2; exit 1; }

# A plain drag-to-Applications DMG made directly with hdiutil. Tauri's DMG
# step lays out the window through Finder, which can leave the image busy
# and fail ("Resource busy").
OUT=src-tauri/target/release/bundle/dmg
DMG="$OUT/Cadenze_${VERSION}_aarch64.dmg"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
ditto "$APP" "$STAGE/Cadenze.app"
ln -s /Applications "$STAGE/Applications"
mkdir -p "$OUT"
rm -f "$DMG"
hdiutil create -volname Cadenze -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null
codesign --sign "$IDENTITY" --timestamp "$DMG"
codesign --verify "$DMG"

if [[ "${SKIP_NOTARIZE:-}" == "1" ]]; then
  echo "Signed (not notarized): $DMG"
  exit 0
fi

echo "Notarizing $DMG (usually a few minutes)…"
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature -v "$DMG"
echo "Ready to share: $DMG"
