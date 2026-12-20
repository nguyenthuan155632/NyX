#!/usr/bin/env bash
# Builds a release binary and assembles target/NyX.app.
#
# Usage: scripts/bundle.sh [--install]
#   --install  also copy the bundle to /Applications/NyX.app (replacing it)
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

install=false
for arg in "$@"; do
  case "$arg" in
    --install) install=true ;;
    *) echo "usage: $0 [--install]" >&2; exit 2 ;;
  esac
done

version="$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -n 1)"
if [[ -z "$version" ]]; then
  echo "could not read version from Cargo.toml" >&2
  exit 1
fi

cargo build --release

app="$root/target/NyX.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$root/target/release/nyx" "$app/Contents/MacOS/nyx"
cp "$root/assets/NyX.icns" "$app/Contents/Resources/NyX.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key>
  <string>NyX</string>
  <key>CFBundleDisplayName</key>
  <string>NyX</string>
  <key>CFBundleIdentifier</key>
  <string>dev.nyx.terminal</string>
  <key>CFBundleExecutable</key>
  <string>nyx</string>
  <key>CFBundleIconFile</key>
  <string>NyX</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${version}</string>
  <key>CFBundleVersion</key>
  <string>${version}</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSPrincipalClass</key>
  <string>NSApplication</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.developer-tools</string>
</dict>
</plist>
PLIST

plutil -lint "$app/Contents/Info.plist" >/dev/null
codesign --force --deep -s - "$app"

if [[ "$install" == true ]]; then
  rm -rf "/Applications/NyX.app"
  cp -R "$app" "/Applications/NyX.app"
  app="/Applications/NyX.app"
fi

echo "$app"
