#!/bin/sh
# Regenerates src-tauri/icons from scripts/make-icon.swift.
set -eu
cd "$(dirname "$0")/.."

icons=src-tauri/icons
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

swift scripts/make-icon.swift "$work/icon.png"

set_dir="$work/icon.iconset"
mkdir -p "$set_dir" "$icons"
for size in 16 32 128 256 512; do
    double=$((size * 2))
    sips -z "$size" "$size" "$work/icon.png" --out "$set_dir/icon_${size}x${size}.png" >/dev/null
    sips -z "$double" "$double" "$work/icon.png" --out "$set_dir/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$set_dir" -o "$icons/icon.icns"

cp "$work/icon.png" "$icons/icon.png"
cp "$set_dir/icon_32x32.png" "$icons/32x32.png"
cp "$set_dir/icon_128x128.png" "$icons/128x128.png"
cp "$set_dir/icon_128x128@2x.png" "$icons/128x128@2x.png"
echo "icons written to $icons"
