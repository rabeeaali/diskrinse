#!/bin/sh
# Builds dist/DiskRinse-<version>.dmg: the disk image people download. Opening
# it shows the app beside a shortcut to Applications, ready to be dragged
# across.
#
#   sh scripts/make-dmg.sh
#
# The window is laid out by dmgbuild (Python), installed on first use into
# target/dmg/venv, so nothing is added to the system and Finder is not scripted.
set -eu
cd "$(dirname "$0")/.."

sh scripts/bundle.sh

version=$(plutil -extract version raw src-tauri/tauri.conf.json)
work=target/dmg
dmg=dist/DiskRinse-$version.dmg

if [ ! -x "$work/venv/bin/dmgbuild" ]; then
    mkdir -p "$work"
    python3 -m venv "$work/venv"
    "$work/venv/bin/pip" install --quiet --disable-pip-version-check dmgbuild
fi

# background.png and background@2x.png; dmgbuild joins the pair into one
# picture that is sharp on Retina displays.
swift scripts/make-dmg-background.swift "$work"

rm -f "$dmg"
"$work/venv/bin/dmgbuild" \
    -s scripts/dmg-settings.py \
    -D app=dist/DiskRinse.app \
    -D icon=src-tauri/icons/icon.icns \
    -D background="$work/background.png" \
    DiskRinse "$dmg"

echo "built $dmg ($(du -sh "$dmg" | cut -f1))"
