#!/bin/zsh
set -euo pipefail

export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
cd "$SCRIPT_DIR/src-tauri"

echo "Compiling J.A.R.V.I.S. Mark VIII (Rust + Tauri v2 Release)..."
cargo build --release

echo "Compiling native macOS on-device wake-word helper (jarvis-wake)..."
swiftc -O "$SCRIPT_DIR/src-tauri/swift/jarvis_wake.swift" -o "$SCRIPT_DIR/src-tauri/target/release/jarvis-wake"

BIN_PATH="$SCRIPT_DIR/src-tauri/target/release/jarvis-hud"
WAKE_PATH="$SCRIPT_DIR/src-tauri/target/release/jarvis-wake"
APP_DIR="$SCRIPT_DIR/J.A.R.V.I.S..app"

echo "Packaging native macOS bundle: $APP_DIR"
rm -rf "$APP_DIR"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN_PATH" "$APP_DIR/Contents/MacOS/jarvis-hud"
cp "$WAKE_PATH" "$APP_DIR/Contents/MacOS/jarvis-wake"
chmod +x "$APP_DIR/Contents/MacOS/jarvis-hud" "$APP_DIR/Contents/MacOS/jarvis-wake"
cp "$SCRIPT_DIR/src-tauri/icons/icon.icns" "$APP_DIR/Contents/Resources/icon.icns"

cat > "$APP_DIR/Contents/Info.plist" << 'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDisplayName</key>
  <string>J.A.R.V.I.S.</string>
  <key>CFBundleExecutable</key>
  <string>jarvis-hud</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>com.starkindustries.jarvis.hud</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>J.A.R.V.I.S.</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>8.0.0</string>
  <key>CFBundleVersion</key>
  <string>8.0.0</string>
  <key>LSMinimumSystemVersion</key>
  <string>12.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSMicrophoneUsageDescription</key>
  <string>J.A.R.V.I.S. uses your microphone for voice commands, wake-word detection, and Right Shift push-to-talk.</string>
  <key>NSSpeechRecognitionUsageDescription</key>
  <string>J.A.R.V.I.S. uses on-device speech recognition for the configurable wake-word listener.</string>
  <key>NSAppleEventsUsageDescription</key>
  <string>J.A.R.V.I.S. controls macOS windows, audio, media, and applications on your voice command.</string>
  <key>NSScreenCaptureUsageDescription</key>
  <string>J.A.R.V.I.S. Skydive mode captures your display when you request live screen analysis.</string>
</dict>
</plist>
PLIST

codesign --force --deep --sign - "$APP_DIR"
echo "Build complete! Double-click 'J.A.R.V.I.S..app' or 'launch_jarvis.command' to start."
