#!/usr/bin/env bash
# Run after a distribution build with the same environment. Never publish here.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${SLIME_NOTARY_PROFILE:?Set a notarytool keychain profile}"
export SLIME_DISTRIBUTION=1
scripts/verify-macos-bundle.sh

app="$PWD/target/macos/Slime.app"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
output="$(mktemp -d "$PWD/target/macos/notary.XXXXXXXX")"
echo "Notary records: $output"
ditto -c -k --sequesterRsrc --keepParent "$app" "$output/submission.zip"
xcrun notarytool submit "$output/submission.zip" --keychain-profile "$SLIME_NOTARY_PROFILE" \
  --wait --output-format json > "$output/submission.json"
id="$(plutil -extract id raw "$output/submission.json")"
xcrun notarytool log "$id" --keychain-profile "$SLIME_NOTARY_PROFILE" "$output/log.json"
if [[ "$(plutil -extract status raw "$output/submission.json")" != Accepted ]]; then
  echo "Notarization failed. See $output/log.json" >&2
  exit 1
fi
xcrun stapler staple "$app"
xcrun stapler validate "$app"
codesign --verify --deep --strict "$app"
spctl --assess --type execute --verbose=2 "$app"
archive="$output/Slime-$version-arm64.zip"
ditto -c -k --sequesterRsrc --keepParent "$app" "$archive"
shasum -a 256 "$archive"
