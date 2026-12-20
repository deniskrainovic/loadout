#!/bin/bash
# Build the app for this Mac using the Apple command line tools.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ "$(uname -s)" != Darwin ]]; then
    echo "Packaging the app requires macOS." >&2
    exit 1
fi

# Keep the build machine's home directory out of Rust source locations.
cargo build --locked --release --bin loadout \
    --config "build.rustflags=[\"--remap-path-prefix=$HOME=~\"]"
mkdir -p dist
stage="$(mktemp -d "$PWD/dist/.loadout-build.XXXXXXXX")"
trap 'rm -rf "$stage"' EXIT
app="$stage/Loadout.app"
icons="$stage/Loadout.iconset"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$icons"
cp packaging/Info.plist "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
binary="${CARGO_TARGET_DIR:-target}/release/loadout"
version="$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")"
if [[ "$("$binary" --version)" != "Loadout $version" ]]; then
    echo "The binary version and macOS bundle version must match." >&2
    exit 1
fi
install -m 755 "$binary" "$app/Contents/MacOS/loadout"

# Use a simpler pack at 16 and 32 physical pixels. For builds outside the
# app bundle, refresh the embedded icon with:
# rsvg-convert -w 256 -h 256 assets/icon.svg --output assets/icon.png
for pts in 16 32 128 256 512; do
    for scale in 1 2; do
        px=$((pts * scale))
        suffix=""
        if [[ "$scale" == 2 ]]; then suffix="@2x"; fi
        mark=assets/icon.svg
        if [[ "$px" -le 32 ]]; then mark=assets/icon-small.svg; fi
        sips -s format png -z "$px" "$px" "$mark" \
            --out "$icons/icon_${pts}x${pts}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Loadout.icns"
python3 scripts/bundle-notices.py >"$app/Contents/Resources/ThirdPartyNotices.txt"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict --verbose=2 "$app"
archive="Loadout-$(uname -m).zip"
ditto -c -k --norsrc --noextattr --keepParent "$app" "$stage/$archive"
(cd "$stage" && shasum -a 256 "$archive" > "$archive.sha256")
# Replace only a previous local build of this specific app.
dest="dist/Loadout.app"
if [[ -e "$dest" ]]; then
    if [[ -L "$dest" || "$(plutil -extract CFBundleIdentifier raw "$dest/Contents/Info.plist")" != "local.loadout.desktop" ]]; then
        echo "A different app occupies $dest. Leaving it unchanged." >&2
        exit 1
    fi
    mv "$dest" "$stage/previous.app"
fi
mv "$app" "$dest"
mv "$stage/$archive" "dist/$archive"
mv "$stage/$archive.sha256" "dist/$archive.sha256"
printf 'Built %s\n' "$dest" "dist/$archive" "dist/$archive.sha256"
