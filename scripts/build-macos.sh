#!/usr/bin/env bash
set -euo pipefail

workspace_dir="$(cd "$(dirname "$0")/.." && pwd)"
bundle_dir="$workspace_dir/target/macos/Slime.app"
contents_dir="$bundle_dir/Contents"
macos_dir="$contents_dir/MacOS"
frameworks_dir="$contents_dir/Frameworks"
resources_dir="$contents_dir/Resources"
executable="$macos_dir/Slime"
codesign_identity="${SLIME_CODESIGN_IDENTITY:-}"
neural_model="${SLIME_NEURAL_MODEL:-}"
neural_model_license="${SLIME_NEURAL_MODEL_LICENSE:-}"
neural_profile="${SLIME_NEURAL_PROFILE:-}"
live_model="${SLIME_LIVE_MODEL:-}"
production_polar_organization_id="6a332eb2-129e-4a1b-92fe-8ec7777780df"
production_polar_benefit_id="e014726e-23a8-4a99-a212-e44adc349c1e"
production_polar_checkout_url="https://buy.polar.sh/polar_cl_asAsYJgLTkAhiius7JmEbgTIPRpEb4r4H8Unz2x9us2"

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "macOS bundle can only be built on macOS" >&2
  exit 1
fi

case "$bundle_dir" in
  "$workspace_dir/target/macos/Slime.app") ;;
  *) echo "refusing to replace unexpected path: $bundle_dir" >&2; exit 1 ;;
esac

distribution="${SLIME_DISTRIBUTION:-0}"
billing_environment="${SLIME_BILLING_ENVIRONMENT:-development}"
if [[ "$distribution" == 1 ]]; then
  [[ "$codesign_identity" == "Developer ID Application: "* && "$(uname -m)" == arm64 ]] || {
    echo "Distribution requires Apple silicon and a Developer ID Application identity" >&2
    exit 1
  }
  [[ "$billing_environment" == community || "$billing_environment" == production ]] || {
    echo "Set SLIME_BILLING_ENVIRONMENT to community or production for distribution" >&2
    exit 1
  }
  export MACOSX_DEPLOYMENT_TARGET=13.0
elif [[ "$distribution" != 0 ]]; then
  echo "Expected SLIME_DISTRIBUTION=0 or 1" >&2
  exit 1
fi

if [[ -z "$codesign_identity" ]]; then
  codesign_identity="$(security find-identity -v -p codesigning \
    | sed -n 's/.*"\(Apple Development:.*\)"/\1/p' \
    | head -n 1)"
fi
if [[ -z "$codesign_identity" ]]; then
  codesign_identity="-"
  echo "No trusted code-signing identity found; building with an ad-hoc signature."
else
  echo "Signing with: $codesign_identity"
fi

if [[ -n "$live_model" ]]; then
  if [[ -z "$neural_model" || "$neural_profile" != high-accuracy || ! -f "$live_model" ]]; then
    echo "SLIME_LIVE_MODEL requires the high-accuracy neural profile and a valid sentence model" >&2
    exit 1
  fi
  case "$(head -c 8 "$live_model")-$(stat -f %z "$live_model")" in
    SLIMEL01-134217736) ;;
    SLIMEL02-134260636)
      if [[ -z "${SLIME_COMPLETION_VECTORS:-}" || -z "${SLIME_COMPLETION_FREQUENCIES:-}" ]]; then
        echo "The ranked sentence model requires completion vectors and frequencies" >&2
        exit 1
      fi ;;
    *) echo "Invalid SLIME_LIVE_MODEL header or size" >&2; exit 1 ;;
  esac
fi

neural_enabled=false
if [[ -n "$neural_model" ]]; then
  if [[ ! -f "$neural_model" ]]; then
    echo "Neural model not found: $neural_model" >&2
    exit 1
  fi
  if [[ -z "$neural_model_license" || ! -f "$neural_model_license" ]]; then
    echo "SLIME_NEURAL_MODEL_LICENSE must name the model's redistributable license" >&2
    exit 1
  fi
  if [[ -z "$neural_profile" ]]; then
    neural_profile="balanced"
  fi
  case "$neural_profile" in
    balanced|high-accuracy) ;;
    *) echo "SLIME_NEURAL_PROFILE must be balanced or high-accuracy" >&2; exit 1 ;;
  esac
  neural_enabled=true
elif [[ -n "$neural_model_license" ]]; then
  echo "SLIME_NEURAL_MODEL_LICENSE requires SLIME_NEURAL_MODEL" >&2
  exit 1
elif [[ -n "$neural_profile" ]]; then
  echo "SLIME_NEURAL_PROFILE requires SLIME_NEURAL_MODEL" >&2
  exit 1
fi

build_slime_ffi() {
  MACOSX_DEPLOYMENT_TARGET=13.0 cargo build \
    --manifest-path "$workspace_dir/Cargo.toml" \
    --locked --release \
    -p slime-ffi \
    "$@"
}

if [[ "$neural_enabled" == true ]]; then
  build_slime_ffi --features neural
else
  build_slime_ffi
fi

rm -rf "$bundle_dir"
mkdir -p "$macos_dir" "$frameworks_dir" "$resources_dir"

billing_sources=(
  "$workspace_dir/platforms/macos/Sources/Licensing.swift"
  "$workspace_dir/platforms/macos/Sources/LicenseSettingsView.swift"
)
if [[ "$billing_environment" == community ]]; then
  billing_sources=(-D SLIME_COMMUNITY)
fi

swiftc \
  -target "$(uname -m)-apple-macosx13.0" \
  -O -whole-module-optimization -swift-version 5 \
  -module-name Slime \
  -import-objc-header "$workspace_dir/crates/slime-ffi/include/slime_ffi.h" \
  -framework AppKit \
  -framework InputMethodKit \
  -framework Security \
  -framework SwiftUI \
  -L "$workspace_dir/target/release" \
  -lslime_ffi \
  -Xlinker -rpath \
  -Xlinker @executable_path/../Frameworks \
  "$workspace_dir/platforms/macos/Sources/RustEngine.swift" \
  "$workspace_dir/platforms/macos/Sources/UserDataStore.swift" \
  "$workspace_dir/platforms/macos/Sources/DictionaryImporter.swift" \
  "$workspace_dir/platforms/macos/Sources/InputPrivacy.swift" \
  "$workspace_dir/platforms/macos/Sources/InputContextBoundary.swift" \
  "$workspace_dir/platforms/macos/Sources/KeyEventMapping.swift" \
  "$workspace_dir/platforms/macos/Sources/TextClientActions.swift" \
  "$workspace_dir/platforms/macos/Sources/CandidatePanel.swift" \
  "${billing_sources[@]}" \
  "$workspace_dir/platforms/macos/Sources/SettingsWindow.swift" \
  "$workspace_dir/platforms/macos/Sources/InputController.swift" \
  "$workspace_dir/platforms/macos/Sources/main.swift" \
  -o "$executable"

cp "$workspace_dir/target/release/libslime_ffi.dylib" "$frameworks_dir/"
cp "$workspace_dir/platforms/macos/Resources/Info.plist" "$contents_dir/Info.plist"
/usr/libexec/PlistBuddy -c "Add :SlimeBillingEnvironment string $billing_environment" "$contents_dir/Info.plist"
case "$billing_environment" in
  development|community)
    ;;
  production)
    billing_organization_id="${SLIME_POLAR_ORGANIZATION_ID:-$production_polar_organization_id}"
    billing_benefit_id="${SLIME_POLAR_BENEFIT_ID:-$production_polar_benefit_id}"
    billing_checkout_url="${SLIME_POLAR_CHECKOUT_URL:-$production_polar_checkout_url}"
    ;;
  sandbox)
    billing_organization_id="${SLIME_POLAR_ORGANIZATION_ID:-}"
    billing_benefit_id="${SLIME_POLAR_BENEFIT_ID:-}"
    billing_checkout_url="${SLIME_POLAR_CHECKOUT_URL:-}"
    ;;
  *)
    echo "Unsupported billing environment: $billing_environment" >&2
    exit 1
    ;;
esac
if [[ "$billing_environment" == production || "$billing_environment" == sandbox ]]; then
  if [[ -z "$billing_organization_id" || -z "$billing_benefit_id" || -z "$billing_checkout_url" ]]; then
    echo "Missing Polar configuration for $billing_environment billing" >&2
    exit 1
  fi
  /usr/libexec/PlistBuddy -c "Add :SlimePolarOrganizationID string $billing_organization_id" "$contents_dir/Info.plist"
  /usr/libexec/PlistBuddy -c "Add :SlimePolarBenefitID string $billing_benefit_id" "$contents_dir/Info.plist"
  /usr/libexec/PlistBuddy -c "Add :SlimePolarCheckoutURL string $billing_checkout_url" "$contents_dir/Info.plist"
fi
if [[ "$neural_enabled" == true ]]; then
  /usr/libexec/PlistBuddy -c "Add :SlimeNeuralProfile string $neural_profile" "$contents_dir/Info.plist"
fi
cp "$workspace_dir/platforms/macos/Resources/PkgInfo" "$contents_dir/PkgInfo"
# The Mozc-derived dictionary notices must accompany binary redistributions.
cp "$workspace_dir/crates/slime-converter/data/MOZC_DICTIONARY_LICENSE.txt" "$resources_dir/"
cp "$workspace_dir/LICENSE" "$resources_dir/LICENSE.txt"
if [[ -n "${SLIME_COMPLETION_FREQUENCIES:-}" || -n "${SLIME_COMPLETION_VECTORS:-}" ]]; then
  cp "$workspace_dir/scripts/ime-comparison/completion-notices.txt" "$resources_dir/"
  if [[ -n "${SLIME_COMPLETION_FREQUENCIES:-}" ]]; then
    rank_dir="$(dirname "$SLIME_COMPLETION_FREQUENCIES")"
    cp "$rank_dir/NOTICE.md" "$resources_dir/wordfreq-NOTICE.md"
    cp "$rank_dir/CC-BY-SA-4.0.txt" "$resources_dir/"
  fi
  if [[ -n "${SLIME_COMPLETION_VECTORS:-}" ]]; then
    cp "$(dirname "$SLIME_COMPLETION_VECTORS")/chiVe-LICENSE.txt" "$resources_dir/"
  fi
fi
if [[ -n "$neural_model" ]]; then
  cp "$neural_model" "$resources_dir/SlimeNeuralModel.gguf"
  cp "$neural_model_license" "$resources_dir/SlimeNeuralModel-LICENSE.txt"
  if [[ -n "$live_model" ]]; then
    cp "$live_model" "$resources_dir/SlimeNeuralModel.live"
    cp "$workspace_dir/scripts/ime-comparison/live-model/NOTICE.txt" "$resources_dir/SlimeLiveModel-NOTICE.txt"
  fi
fi
iconset="$workspace_dir/target/macos/Slime.iconset"
swift "$workspace_dir/platforms/macos/GenerateIcon.swift" \
  "$workspace_dir/assets" "$resources_dir/InputMethodIcon.tiff" "$iconset"
iconutil -c icns "$iconset" -o "$resources_dir/Slime.icns"
for localization_dir in "$workspace_dir"/platforms/macos/Resources/*.lproj; do
  cp -R "$localization_dir" "$resources_dir/"
done

original_dylib_id="$(otool -D "$frameworks_dir/libslime_ffi.dylib" | tail -n 1)"
install_name_tool \
  -id @rpath/libslime_ffi.dylib \
  "$frameworks_dir/libslime_ffi.dylib"
install_name_tool \
  -change "$original_dylib_id" @rpath/libslime_ffi.dylib \
  "$executable"

cc \
  -framework Carbon \
  "$workspace_dir/platforms/macos/RegisterInputSource.c" \
  -o "$workspace_dir/target/macos/register-input-source"

if [[ "$distribution" == 1 ]]; then
  python3 "$workspace_dir/scripts/macos-notices.py" "$neural_enabled" > "$resources_dir/ThirdPartyNotices.txt"
  chmod -R a+rX,go-w "$bundle_dir"
  signing=(--force --timestamp --options runtime --sign "$codesign_identity")
  codesign "${signing[@]}" "$frameworks_dir/libslime_ffi.dylib"
  codesign "${signing[@]}" "$bundle_dir"
else
  codesign --force --sign "$codesign_identity" "$frameworks_dir/libslime_ffi.dylib"
  codesign --force --sign "$codesign_identity" \
    --entitlements "$workspace_dir/platforms/macos/Slime.entitlements" "$bundle_dir"
fi

echo "Built $bundle_dir"
