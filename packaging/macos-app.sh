#!/bin/bash
# Run on a Mac from the project folder: builds dist/rclipboard.app for this Mac's processor.
# UNIVERSAL=1 builds for both Apple silicon and Intel (needs both Rust targets).
# The app bundle lets macOS show the Local Network permission request.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo=${CARGO:-$(command -v cargo || echo "$HOME/.cargo/bin/cargo")}
if [ -n "${UNIVERSAL:-}" ]; then
  bins=()
  for t in aarch64-apple-darwin x86_64-apple-darwin; do
    "$cargo" build --release --locked --target "$t"
    bins+=("target/$t/release/rclipboard")
  done
  mkdir -p target/release
  lipo -create "${bins[@]}" -output target/release/rclipboard
else
  "$cargo" build --release --locked ${JOBS:+-j$JOBS}
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/rclipboard.app
rm -rf "$app"; mkdir -p "$app/Contents/MacOS"
cp target/release/rclipboard "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<X
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.rclipboard.agent</string>
<key>CFBundleName</key><string>rclipboard</string>
<key>CFBundleExecutable</key><string>rclipboard</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
<key>NSLocalNetworkUsageDescription</key><string>rclipboard finds and connects to your paired computers to share the clipboard.</string>
<key>NSBonjourServices</key><array><string>_rclipboard._tcp</string></array>
</dict></plist>
X
codesign --force --sign "${SIGN_IDENTITY:--}" "$app"
codesign --verify "$app" && echo "built $app"
