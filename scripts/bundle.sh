#!/bin/sh
# Builds dist/DiskRinse.app from the release binary.
#
#   sh scripts/bundle.sh             build the app into dist/
#   sh scripts/bundle.sh --install   also copy it to /Applications
set -eu
cd "$(dirname "$0")/.."

install=no
for arg in "$@"; do
    case "$arg" in
        --install) install=yes ;;
        *) echo "unknown option: $arg" >&2; exit 2 ;;
    esac
done

version=$(plutil -extract version raw src-tauri/tauri.conf.json)
identifier=$(plutil -extract identifier raw src-tauri/tauri.conf.json)

cargo build --release -p diskrinse

app=dist/DiskRinse.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/diskrinse "$app/Contents/MacOS/diskrinse"
cp src-tauri/icons/icon.icns "$app/Contents/Resources/icon.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>DiskRinse</string>
    <key>CFBundleDisplayName</key><string>DiskRinse</string>
    <key>CFBundleIdentifier</key><string>$identifier</string>
    <key>CFBundleExecutable</key><string>diskrinse</string>
    <key>CFBundleIconFile</key><string>icon</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
    <key>CFBundleShortVersionString</key><string>$version</string>
    <key>CFBundleVersion</key><string>$version</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.utilities</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSDesktopFolderUsageDescription</key>
    <string>DiskRinse measures the files on your Desktop so it can show what is taking up space.</string>
    <key>NSDocumentsFolderUsageDescription</key>
    <string>DiskRinse measures the files in Documents so it can show what is taking up space.</string>
    <key>NSDownloadsFolderUsageDescription</key>
    <string>DiskRinse measures the files in Downloads so it can show what is taking up space.</string>
    <key>NSRemovableVolumesUsageDescription</key>
    <string>DiskRinse only reads a removable volume when you point the disk map at it.</string>
    <key>NSAppleEventsUsageDescription</key>
    <string>DiskRinse asks Finder to move an app to the Trash when it needs your password to do so.</string>
</dict>
</plist>
PLIST

# macOS remembers privacy choices for a signature. Signed with this Mac's own
# certificate, every build is the same app to it, so Full Disk Access is
# granted once and kept. See scripts/signing-identity.sh.
if keychain=$(sh scripts/signing-identity.sh); then
    codesign --force --keychain "$keychain" --sign "DiskRinse Local Signing" "$app"
else
    # Ad-hoc works too, but it is a new signature each time: macOS then
    # drops Full Disk Access with every rebuild.
    echo "warning: no signing certificate, falling back to an ad-hoc signature" >&2
    codesign --force --sign - "$app"
fi

echo "built $app ($(du -sh "$app" | cut -f1))"

if [ "$install" = yes ]; then
    rm -rf /Applications/DiskRinse.app
    cp -R "$app" /Applications/DiskRinse.app
    echo "installed /Applications/DiskRinse.app"
fi
