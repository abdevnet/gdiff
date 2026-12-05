#!/bin/sh
# Builds target/release/gdiff.app. With --install, also copies it to ~/Applications.
set -eu
cd "$(dirname "$0")/.."

[ "$(uname -s)" = Darwin ] || { echo "bundle-macos.sh runs on macOS only." >&2; exit 1; }

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
APP=target/release/gdiff.app
ICONSET=target/release/gdiff.iconset

cargo build --release

mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$ICONSET"
cp -f target/release/gdiff "$APP/Contents/MacOS/gdiff"

for size in 16 32 128 256 512; do
  sips -z "$size" "$size" icon.png --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
  sips -z "$((size * 2))" "$((size * 2))" icon.png --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/gdiff.icns"

cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>gdiff</string>
    <key>CFBundleDisplayName</key><string>gdiff</string>
    <key>CFBundleIdentifier</key><string>com.github.abdevnet.gdiff</string>
    <key>CFBundleExecutable</key><string>gdiff</string>
    <key>CFBundleIconFile</key><string>gdiff</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
EOF

# Ad-hoc signature: seals Info.plist and the icon so macOS treats the bundle as one app.
codesign --force --sign - "$APP"
echo "Built $APP ($VERSION)"

if [ "${1:-}" = "--install" ]; then
  mkdir -p "$HOME/Applications"
  ditto "$APP" "$HOME/Applications/gdiff.app"
  echo "Installed $HOME/Applications/gdiff.app"
fi
