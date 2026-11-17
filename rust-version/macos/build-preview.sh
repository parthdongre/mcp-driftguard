#!/bin/bash
set -euo pipefail

if [[ $# -ne 1 ]]; then
    printf 'Usage: %s /absolute/path/DriftGuard-Mac-Preview.zip\n' "$0" >&2
    exit 2
fi
archive=$1
if [[ "$archive" != /*.zip ]]; then
    printf 'Choose an absolute ZIP output path.\n' >&2
    exit 2
fi

repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
desktop="$repo/desktop"
python="${DRIFTGUARD_PACKAGER_PYTHON:-$repo/.venv/bin/python}"
target="${DRIFTGUARD_MAC_TARGET:-aarch64-apple-darwin}"
case "$target" in
    aarch64-apple-darwin) pyarch=arm64 ;;
    universal-apple-darwin) pyarch=universal2 ;;
    *) printf 'Choose aarch64-apple-darwin or universal-apple-darwin.\n' >&2; exit 2 ;;
esac

scratch="$(mktemp -d /private/tmp/driftguard-release.XXXXXXXX)"
trap 'rm -rf "$scratch"' EXIT
bundle="$scratch/DriftGuard Mac Preview"
mkdir -p "$bundle/Service" "$desktop/build/rust-engine"

PYINSTALLER_CONFIG_DIR="$scratch/pyinstaller-cache" "$python" -m PyInstaller --clean --noconfirm --onedir --name driftguard-setup \
    --target-architecture "$pyarch" --distpath "$bundle/Service" \
    --workpath "$scratch/pyinstaller" --specpath "$scratch" \
    "$repo/rust-version/macos/pilot_bundle.py"

engine="$desktop/build/rust-engine/driftguard-rust"
if [[ "$target" == universal-apple-darwin ]]; then
    for arch in aarch64-apple-darwin x86_64-apple-darwin; do
        cargo build --locked --release --target "$arch" --manifest-path "$repo/rust-version/Cargo.toml"
    done
    /usr/bin/lipo -create \
        "$repo/rust-version/target/aarch64-apple-darwin/release/driftguard-rust" \
        "$repo/rust-version/target/x86_64-apple-darwin/release/driftguard-rust" \
        -output "$scratch/driftguard-rust"
    /usr/bin/codesign --force --sign - "$scratch/driftguard-rust"
    if ! cmp -s "$scratch/driftguard-rust" "$engine"; then
        cp "$scratch/driftguard-rust" "$engine"
    fi
else
    node "$desktop/scripts/stage-rust-engine.mjs"
fi
(
    cd "$desktop"
    npm run tauri -- build --target "$target" --config src-tauri/tauri.rust.conf.json --bundles app
)
app="$desktop/src-tauri/target/$target/release/bundle/macos/MCP DriftGuard Rust.app"
if [[ ! -d "$app" ]]; then
    app="$desktop/src-tauri/target/release/bundle/macos/MCP DriftGuard Rust.app"
fi
/usr/bin/ditto "$app" "$bundle/MCP DriftGuard Rust.app"

cat > "$bundle/Install DriftGuard.command" <<'COMMAND'
#!/bin/bash
set -euo pipefail
bundle="$(cd "$(dirname "$0")" && pwd -P)"
engine="$bundle/MCP DriftGuard Rust.app/Contents/Resources/rust-engine/driftguard-rust"
if [[ ! -x "$engine" ]]; then
    engine="/Applications/MCP DriftGuard Rust.app/Contents/Resources/rust-engine/driftguard-rust"
fi
if [[ ! -x "$engine" ]]; then
    printf 'Keep the app next to this installer or move it to Applications.\n' >&2
    exit 1
fi
exec "$bundle/Service/driftguard-setup/driftguard-setup" install \
    --engine "$engine" "$@"
COMMAND
cat > "$bundle/Check Setup.command" <<'COMMAND'
#!/bin/bash
set -euo pipefail
manager=/Library/DriftGuard/manager/driftguard-setup
if [[ ! -x "$manager" ]]; then
    bundle="$(cd "$(dirname "$0")" && pwd -P)"
    manager="$bundle/Service/driftguard-setup/driftguard-setup"
    printf 'Checking the earlier managed gateway installation.\n'
    /usr/bin/sudo -- "$manager" status
    /usr/bin/sudo -- "$manager" routes
    exit
fi
"$manager" check
/usr/bin/sudo -- "$manager" routes
/usr/bin/sudo -- "$manager" quarantine-status
COMMAND
cat > "$bundle/Turn Off Enforcement.command" <<'COMMAND'
#!/bin/bash
set -euo pipefail
manager=/Library/DriftGuard/manager/driftguard-setup
if [[ ! -x "$manager" ]]; then
    bundle="$(cd "$(dirname "$0")" && pwd -P)"
    manager="$bundle/Service/driftguard-setup/driftguard-setup"
fi
exec /usr/bin/sudo -- "$manager" disable
COMMAND
chmod 755 "$bundle/"*.command
cp "$repo/rust-version/macos/START HERE.txt" "$bundle/START HERE.txt"

if [[ "$target" == universal-apple-darwin ]]; then
    printf '\nBuild architecture — Apple silicon and Intel.\n' >> "$bundle/START HERE.txt"
else
    printf '\nBuild architecture — Apple silicon (M-series).\n' >> "$bundle/START HERE.txt"
fi

packaged_app="$bundle/MCP DriftGuard Rust.app"
packaged_manager="$bundle/Service/driftguard-setup/driftguard-setup"
app_executable="$(/usr/libexec/PlistBuddy -c 'Print :CFBundleExecutable' "$packaged_app/Contents/Info.plist")"
if [[ "$target" == universal-apple-darwin ]]; then
    for binary in "$packaged_app/Contents/MacOS/$app_executable" \
        "$packaged_app/Contents/Resources/rust-engine/driftguard-rust" "$packaged_manager"; do
        slices="$(/usr/bin/lipo -archs "$binary")"
        if [[ " $slices " != *" arm64 "* || " $slices " != *" x86_64 "* ]]; then
            printf 'Missing a macOS architecture in %s\n' "$binary" >&2
            exit 1
        fi
    done
fi
/usr/bin/codesign --force --sign - "$packaged_app"
/usr/bin/codesign --verify --deep --strict "$packaged_app"
"$packaged_manager" --help >/dev/null
mkdir -p "$(dirname "$archive")"
/usr/bin/ditto -c -k --keepParent "$bundle" "$scratch/preview.zip"
mv "$scratch/preview.zip" "$archive"
(
    cd "$(dirname "$archive")"
    /usr/bin/shasum -a 256 "$(basename "$archive")" > "$(basename "$archive").sha256"
)
printf 'Created %s\n' "$archive"
