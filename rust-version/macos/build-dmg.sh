#!/bin/bash
# Builds DriftGuard-<version>.dmg: the app, the setup commands and the evaluation license.
#
#   build-dmg.sh /absolute/path/DriftGuard.dmg [evaluation_days]
#
# Signing: ad-hoc by default. Set DRIFTGUARD_SIGN_IDENTITY to a "Developer ID Application: ..."
# identity to sign with it, and DRIFTGUARD_NOTARY_PROFILE to a `notarytool store-credentials`
# profile name to notarize and staple. Without both, macOS asks the user to approve the app once.
set -euo pipefail
if [[ $# -lt 1 || $# -gt 2 ]]; then
    printf 'Usage: %s /absolute/path/DriftGuard.dmg [evaluation_days]\n' "$0" >&2
    exit 2
fi
dmg=$1
days=${2:-30}
if [[ "$dmg" != /*.dmg || ! "$days" =~ ^[0-9]+$ || "$days" -lt 1 || "$days" -gt 365 ]]; then
    printf 'Choose an absolute .dmg path and 1 to 365 evaluation days.\n' >&2
    exit 2
fi
repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
here="$repo/rust-version/macos"
export DRIFTGUARD_MAC_TARGET="${DRIFTGUARD_MAC_TARGET:-universal-apple-darwin}"
# The installer is frozen with PyInstaller. A universal build needs a universal2 Python.
if [[ "$DRIFTGUARD_MAC_TARGET" == universal-apple-darwin && -z "${DRIFTGUARD_PACKAGER_PYTHON:-}" ]]; then
    for candidate in /Library/Frameworks/Python.framework/Versions/3.1*/bin/python3; do
        if [[ -x "$candidate" ]] && [[ " $(/usr/bin/lipo -archs "$candidate" 2>/dev/null) " == *" arm64 "* ]] \
            && [[ " $(/usr/bin/lipo -archs "$candidate" 2>/dev/null) " == *" x86_64 "* ]]; then
            export DRIFTGUARD_PACKAGER_PYTHON="$candidate"
        fi
    done
fi
if [[ "${DRIFTGUARD_REQUIRE_NOTARIZATION:-0}" == "1" ]]; then
    if [[ "${DRIFTGUARD_SIGN_IDENTITY:-}" != "Developer ID Application: "* || -z "${DRIFTGUARD_NOTARY_PROFILE:-}" ]]; then
        printf 'Set a Developer ID Application identity and a notarization Keychain profile.\n' >&2
        exit 1
    fi
fi
scratch="$(mktemp -d /private/tmp/driftguard-dmg.XXXXXXXX)"
trap 'rm -rf "$scratch"' EXIT
zip="$scratch/preview.zip"
"$here/build-preview.sh" "$zip"
/usr/bin/ditto -x -k "$zip" "$scratch/unzipped"
bundle="$scratch/unzipped/DriftGuard Mac Preview"
[[ -d "$bundle" ]] || { printf 'The preview bundle was not found.\n' >&2; exit 1; }
stage="$scratch/disk"
mkdir -p "$stage"
/usr/bin/ditto "$bundle/MCP DriftGuard Rust.app" "$stage/MCP DriftGuard Rust.app"
/usr/bin/ditto "$bundle/Service" "$stage/.Service"
ln -s /Applications "$stage/Applications"
# The setup bundle lives in a hidden folder so the window shows only what a person needs.
# The command files from the preview bundle look for "Service", so point them at it.
for name in "Install DriftGuard.command" "Check Setup.command" "Turn Off Enforcement.command"; do
    sed 's#/Service/driftguard-setup#/.Service/driftguard-setup#g' "$bundle/$name" > "$stage/$name"
    chmod 755 "$stage/$name"
done
for name in "Install DriftGuard.command" "Check Setup.command" "Turn Off Enforcement.command"; do
    grep -q '/\.Service/driftguard-setup' "$stage/$name" || { printf '%s does not point at the hidden bundle.\n' "$name" >&2; exit 1; }
done
cat > "$stage/Uninstall DriftGuard.command" <<'COMMAND'
#!/bin/bash
set -euo pipefail
disk="$(cd "$(dirname "$0")" && pwd -P)"
manager=/Library/DriftGuard/manager/driftguard-setup
if [[ ! -x "$manager" ]]; then
    manager="$disk/.Service/driftguard-setup/driftguard-setup"
fi
exec "$manager" uninstall
COMMAND
chmod 755 "$stage/"*.command
cp "$here/DMG START HERE.txt" "$stage/START HERE.txt"
cp "$here/EVALUATION LICENSE.txt" "$stage/EVALUATION LICENSE.txt"
end="$(/bin/date -v+"${days}"d +%Y-%m-%d)"
printf 'This evaluation build can set up new installs until %s.\n' "$end" > "$stage/Evaluation ends.txt"
printf '{"expires": "%s"}\n' "$end" > "$stage/.Service/driftguard-setup/license.json"
printf '\nBuild architecture: %s\n' "$(/usr/bin/lipo -archs "$stage/MCP DriftGuard Rust.app/Contents/Resources/rust-engine/driftguard-rust")" >> "$stage/START HERE.txt"
identity="${DRIFTGUARD_SIGN_IDENTITY:--}"
if [[ "$identity" != "-" ]]; then
    /usr/bin/codesign --force --deep --options runtime --timestamp --sign "$identity" "$stage/MCP DriftGuard Rust.app"
else
    /usr/bin/codesign --force --deep --sign - "$stage/MCP DriftGuard Rust.app"
fi
/usr/bin/codesign --verify --deep --strict "$stage/MCP DriftGuard Rust.app"
mkdir -p "$(dirname "$dmg")"
rm -f "$scratch/out.dmg"
/usr/bin/hdiutil create -volname "MCP DriftGuard" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$scratch/out.dmg" >/dev/null
if [[ "$identity" != "-" ]]; then
    /usr/bin/codesign --force --sign "$identity" --timestamp "$scratch/out.dmg"
    if [[ -n "${DRIFTGUARD_NOTARY_PROFILE:-}" ]]; then
        /usr/bin/xcrun notarytool submit "$scratch/out.dmg" --keychain-profile "$DRIFTGUARD_NOTARY_PROFILE" --wait
        /usr/bin/xcrun stapler staple "$scratch/out.dmg"
        /usr/bin/xcrun stapler validate "$scratch/out.dmg"
    fi
fi
mv "$scratch/out.dmg" "$dmg"
( cd "$(dirname "$dmg")" && /usr/bin/shasum -a 256 "$(basename "$dmg")" > "$(basename "$dmg").sha256" )
printf 'Created %s (evaluation ends %s)\n' "$dmg" "$end"
