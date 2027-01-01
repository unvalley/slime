#!/usr/bin/env bash
set -euo pipefail

workspace_dir="$(cd "$(dirname "$0")/.." && pwd)"
bundle_dir="$workspace_dir/target/macos/Slime.app"
executable="$bundle_dir/Contents/MacOS/Slime"

test -x "$executable"
test -f "$bundle_dir/Contents/Frameworks/libslime_ffi.dylib"
test -s "$bundle_dir/Contents/Resources/InputMethodIcon.tiff"
test "$(plutil -extract CFBundleIconFile raw "$bundle_dir/Contents/Info.plist")" = Slime.icns
test -s "$bundle_dir/Contents/Resources/Slime.icns"
test -f "$bundle_dir/Contents/Resources/MOZC_DICTIONARY_LICENSE.txt"
test -f "$bundle_dir/Contents/Resources/LICENSE.txt"
test -f "$bundle_dir/Contents/Resources/English.lproj/InfoPlist.strings"
test -f "$bundle_dir/Contents/Resources/Japanese.lproj/InfoPlist.strings"
test "$(wc -c < "$bundle_dir/Contents/PkgInfo" | tr -d ' ')" = "8"
test "$(< "$bundle_dir/Contents/PkgInfo")" = "APPL????"
plutil -lint "$bundle_dir/Contents/Info.plist"
codesign --verify --deep --strict "$bundle_dir"

live_resource="$bundle_dir/Contents/Resources/SlimeNeuralModel.live"
if [[ -n "${SLIME_LIVE_MODEL:-}" ]]; then
  cmp "$SLIME_LIVE_MODEL" "$live_resource"
  test -s "$bundle_dir/Contents/Resources/SlimeLiveModel-NOTICE.txt"
else
  test ! -e "$live_resource"
fi

neural_model="${SLIME_NEURAL_MODEL:-}"
if [[ -n "$neural_model" ]]; then
  neural_profile="${SLIME_NEURAL_PROFILE:-balanced}"
  test -s "$bundle_dir/Contents/Resources/SlimeNeuralModel.gguf"
  test -s "$bundle_dir/Contents/Resources/SlimeNeuralModel-LICENSE.txt"
  test "$(/usr/libexec/PlistBuddy -c 'Print :SlimeNeuralProfile' "$bundle_dir/Contents/Info.plist")" = "$neural_profile"
else
  test ! -e "$bundle_dir/Contents/Resources/SlimeNeuralModel.gguf"
  test ! -e "$bundle_dir/Contents/Resources/SlimeNeuralModel-LICENSE.txt"
  if /usr/libexec/PlistBuddy -c 'Print :SlimeNeuralProfile' "$bundle_dir/Contents/Info.plist" >/dev/null 2>&1; then
    echo "model-free bundle must not declare SlimeNeuralProfile" >&2
    exit 1
  fi
fi

entitlements="$(codesign -d --entitlements - "$bundle_dir" 2>/dev/null)"
if [[ "${SLIME_DISTRIBUTION:-0}" == 1 ]]; then
  test -s "$bundle_dir/Contents/Resources/ThirdPartyNotices.txt"
  test "$(/usr/libexec/PlistBuddy -c 'Print :SlimeBillingEnvironment' "$bundle_dir/Contents/Info.plist")" = "$SLIME_BILLING_ENVIRONMENT"
  for item in "$bundle_dir" "$bundle_dir/Contents/Frameworks/libslime_ffi.dylib"; do
    signature="$(codesign -dv --verbose=4 "$item" 2>&1)"
    [[ "$signature" == *"Authority=$SLIME_CODESIGN_IDENTITY"* ]]
    [[ "$signature" == *"(runtime)"* && "$signature" == *"Timestamp="* ]]
    [[ "$(codesign -d --entitlements - "$item" 2>/dev/null)" != *get-task-allow* ]]
  done
  for binary in "$executable" "$bundle_dir/Contents/Frameworks/libslime_ffi.dylib"; do
    test "$(lipo -archs "$binary")" = arm64
    test "$(vtool -show-build "$binary" | awk '/minos/ {print $2}')" = 13.0
  done
elif [[ "$entitlements" != *"com.apple.security.get-task-allow"* ]]; then
  echo "development input method entitlement is missing" >&2
  exit 1
fi

if ! otool -L "$executable" | grep -q '@rpath/libslime_ffi.dylib'; then
  echo "embedded Rust dylib is not linked through @rpath" >&2
  exit 1
fi

echo "macOS input method bundle verification passed"
