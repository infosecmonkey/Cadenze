#!/usr/bin/env bash
# Builds a signed, notarized, universal (Apple Silicon + Intel) Cadenze for
# macOS, with the signed update package installed copies download, and puts
# them on a draft GitHub release. Run it after pushing the version tag: it
# waits for the Windows and Linux builds and merges their latest.json entries.
#
# One-time setup (nothing is written to the repo):
#   xcrun notarytool store-credentials cadenze \
#     --apple-id <your Apple ID> --team-id <team id> --password <app-specific password>
#   npx tauri signer generate -w ~/.tauri/cadenze-updater.key
#     (its .pub goes in src-tauri/tauri.conf.json → plugins.updater.pubkey)
#
# Usage: scripts/release-macos.sh                 # build, notarize, upload to a draft release
#        NOTARY_PROFILE=other scripts/release-macos.sh  # another stored notary profile
#        UPDATER_KEY=~/.tauri/other.key scripts/release-macos.sh  # another updater key
#        NO_UPLOAD=1 scripts/release-macos.sh     # build everything, upload nothing
#        SKIP_NOTARIZE=1 scripts/release-macos.sh # signed DMG only (local testing)
#        REPACK=1 scripts/release-macos.sh        # re-pack and re-sign the update package of the
#                                                   app already built, and replace it on the release
#
# The updater key's password is asked for here (or read from
# TAURI_SIGNING_PRIVATE_KEY_PASSWORD); it is never stored.
set -euo pipefail
cd "$(dirname "$0")/.."

REPO=infosecmonkey/Cadenze
PROFILE="${NOTARY_PROFILE:-cadenze}"
KEY="${UPDATER_KEY:-$HOME/.tauri/cadenze-updater.key}"
VERSION=$(node -p "require('./src-tauri/tauri.conf.json').version")
TAG="v$VERSION"
NOTES="docs/releases/$TAG.md"

# The Developer ID certificate in your login keychain (first match).
IDENTITY="${APPLE_SIGNING_IDENTITY:-$(security find-identity -v -p codesigning \
  | sed -n 's/.*"\(Developer ID Application: .*\)"/\1/p' | head -1)}"
if [[ -z "$IDENTITY" ]]; then
  echo "No 'Developer ID Application' certificate found in the Keychain." >&2
  exit 1
fi

UPDATES=1
[[ "${SKIP_NOTARIZE:-}" == "1" ]] && UPDATES=0
if [[ "$UPDATES" == "1" ]]; then
  [[ -f "$KEY" ]] || { echo "Updater key not found: $KEY (set UPDATER_KEY)" >&2; exit 1; }
  [[ -f "$NOTES" ]] || { echo "Release notes missing: $NOTES" >&2; exit 1; }
  if [[ -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD+x}" ]]; then
    read -rsp "Password for $(basename "$KEY"): " TAURI_SIGNING_PRIVATE_KEY_PASSWORD
    echo
  fi
  export TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi

APP=src-tauri/target/universal-apple-darwin/release/bundle/macos/Cadenze.app
OUT=src-tauri/target/release-files
DMG="$OUT/Cadenze_${VERSION}_universal.dmg"
REPACK="${REPACK:-}"
if [[ "$REPACK" == "1" ]]; then
  BUILT=$(defaults read "$PWD/$APP/Contents/Info.plist" CFBundleShortVersionString 2>/dev/null || true)
  [[ "$BUILT" == "$VERSION" ]] || { echo "The built app is ${BUILT:-missing}, not $VERSION" >&2; exit 1; }
  xcrun stapler validate "$APP" >/dev/null || { echo "The built app isn't notarized" >&2; exit 1; }
  echo "Re-packing the update package of the built Cadenze $VERSION"
  mkdir -p "$OUT"
else
echo "Cadenze $VERSION, signing as: $IDENTITY"
APPLE_SIGNING_IDENTITY="$IDENTITY" npm run tauri -- build --target universal-apple-darwin --bundles app

codesign --verify --deep --strict "$APP"
codesign -d --entitlements - "$APP" 2>/dev/null | grep -q audio-input \
  || { echo "Microphone entitlement missing from the signed app" >&2; exit 1; }
lipo -archs "$APP/Contents/MacOS/cadenze" | grep -q x86_64 \
  || { echo "The app is not universal" >&2; exit 1; }

# A plain drag-to-Applications DMG made directly with hdiutil. Tauri's DMG
# step lays out the window through Finder, which can leave the image busy
# and fail ("Resource busy").
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
rm -rf "$OUT" && mkdir -p "$OUT"
ditto "$APP" "$STAGE/Cadenze.app"
ln -s /Applications "$STAGE/Applications"
hdiutil create -volname Cadenze -srcfolder "$STAGE" -fs HFS+ -format UDZO -ov "$DMG" >/dev/null
codesign --sign "$IDENTITY" --timestamp "$DMG"
codesign --verify "$DMG"

if [[ "$UPDATES" == "0" ]]; then
  echo "Signed (not notarized): $DMG"
  exit 0
fi

echo "Notarizing $DMG (usually a few minutes)…"
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
xcrun stapler staple "$DMG"
spctl --assess --type open --context context:primary-signature -v "$DMG"

# The update package: the same app (notarized with the DMG, ticket stapled),
# compressed and signed with the updater key that installed copies trust.
xcrun stapler staple "$APP"
fi
PKG="$OUT/Cadenze_${VERSION}_universal.app.tar.gz"
# Without macOS metadata: bsdtar otherwise adds AppleDouble "._" entries for
# extended attributes (e.g. com.apple.provenance), and the updater refuses
# to unpack them.
COPYFILE_DISABLE=1 tar --no-mac-metadata --no-xattrs -czf "$PKG" -C "$(dirname "$APP")" Cadenze.app
if python3 -I -c 'import sys, tarfile
sys.exit(any(m.name.rsplit("/", 1)[-1].startswith("._") for m in tarfile.open(sys.argv[1])))' "$PKG"; then :; else
  echo "The update package still holds macOS metadata" >&2
  exit 1
fi
npx tauri signer sign -f "$KEY" "$PKG" >/dev/null
[[ -s "$PKG.sig" ]] || { echo "Update package was not signed" >&2; exit 1; }

URL="https://github.com/$REPO/releases/download/$TAG/$(basename "$PKG")"
node -e '
  const fs = require("fs");
  const [ver, notes, sig, url, out] = process.argv.slice(1);
  const entry = { signature: fs.readFileSync(sig, "utf8").trim(), url };
  fs.writeFileSync(out, JSON.stringify({
    version: ver,
    notes: fs.readFileSync(notes, "utf8").trim(),
    pub_date: new Date().toISOString(),
    platforms: { "darwin-aarch64": entry, "darwin-x86_64": entry },
  }, null, 2) + "\n");
' "$VERSION" "$NOTES" "$PKG.sig" "$URL" "$OUT/latest.json"

echo "Built in $OUT:"
ls -1 "$OUT"
if [[ "${NO_UPLOAD:-}" == "1" ]]; then exit 0; fi

# The release workflow adds the Windows and Linux entries to latest.json on
# the same draft. Wait for it, so neither side overwrites the other's.
RUN=$(gh run list -R "$REPO" --workflow release.yml --branch "$TAG" --limit 1 \
  --json databaseId,status -q '.[] | select(.status != "completed") | .databaseId')
if [[ -n "$RUN" ]]; then
  echo "Waiting for the Windows and Linux builds (run $RUN)…"
  gh run watch "$RUN" -R "$REPO" >/dev/null || echo "The Windows/Linux build failed; uploading the Mac files anyway." >&2
fi

# Upload to the draft release for this version (made here if CI hasn't yet).
# Installed copies only see it once you publish it on GitHub.
if gh release view "$TAG" -R "$REPO" >/dev/null 2>&1; then
  # Keep the other platforms' entries; ours replace only the darwin ones.
  if gh release download "$TAG" -R "$REPO" -p latest.json -O "$OUT/theirs.json" 2>/dev/null; then
    node -e '
      const fs = require("fs");
      const [ours, theirs] = process.argv.slice(1).map((f) => JSON.parse(fs.readFileSync(f, "utf8")));
      if (theirs.version === ours.version) ours.platforms = { ...theirs.platforms, ...ours.platforms };
      fs.writeFileSync(process.argv[1], JSON.stringify(ours, null, 2) + "\n");
    ' "$OUT/latest.json" "$OUT/theirs.json"
    rm -f "$OUT/theirs.json"
  fi
else
  gh release create "$TAG" -R "$REPO" --draft --title "Cadenze $TAG" --notes-file "$NOTES" --target main
fi
echo "latest.json covers: $(node -p "Object.keys(require('./$OUT/latest.json').platforms).join(', ')")"
FILES=("$PKG" "$PKG.sig" "$OUT/latest.json")
[[ "$REPACK" == "1" ]] || FILES=("$DMG" "${FILES[@]}")
gh release upload "$TAG" -R "$REPO" --clobber "${FILES[@]}"
echo "Uploaded to the $TAG release. If it's still a draft, check it, then publish it on GitHub:"
echo "  https://github.com/$REPO/releases"
