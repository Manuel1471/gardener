#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="Gardener.app"
BUILD_BUNDLE="$ROOT_DIR/target/release/$APP_NAME"
ICONSET_DIR="$ROOT_DIR/target/release/AppIcon.iconset"
ICON_PNG="$ROOT_DIR/target/release/AppIcon_1024.png"

if [ ! -f "$ROOT_DIR/target/release/gardener" ]; then
    echo "Compilando binario --release..."
    (cd "$ROOT_DIR" && cargo build --release)
fi

echo "Generando ícono de macOS..."
rm -rf "$ICONSET_DIR" "$BUILD_BUNDLE"
mkdir -p "$ICONSET_DIR" "$BUILD_BUNDLE/Contents/MacOS" "$BUILD_BUNDLE/Contents/Resources"

swift -module-cache-path /tmp/gardener-swift-cache "$ROOT_DIR/scripts/make_icon.swift" "$ICON_PNG"

for sz in 16 32 128 256 512; do
    sips -z "$sz" "$sz" "$ICON_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}.png" >/dev/null
    sz2=$((sz * 2))
    sips -z "$sz2" "$sz2" "$ICON_PNG" --out "$ICONSET_DIR/icon_${sz}x${sz}@2x.png" >/dev/null
done

python3 - "$ICONSET_DIR" "$BUILD_BUNDLE/Contents/Resources/AppIcon.icns" << 'PYEOF'
import os, struct, sys

iconset_dir, out_icns = sys.argv[1], sys.argv[2]
mapping = [
    (b"icp4", "icon_16x16.png"),
    (b"ic11", "icon_16x16@2x.png"),
    (b"icp5", "icon_32x32.png"),
    (b"ic12", "icon_32x32@2x.png"),
    (b"ic07", "icon_128x128.png"),
    (b"ic13", "icon_128x128@2x.png"),
    (b"ic08", "icon_256x256.png"),
    (b"ic14", "icon_256x256@2x.png"),
    (b"ic09", "icon_512x512.png"),
    (b"ic10", "icon_512x512@2x.png"),
]
chunks = bytearray()
for ostype, filename in mapping:
    with open(os.path.join(iconset_dir, filename), "rb") as f:
        data = f.read()
    chunks += ostype + struct.pack(">I", len(data) + 8) + data

with open(out_icns, "wb") as f:
    f.write(b"icns" + struct.pack(">I", len(chunks) + 8) + chunks)
PYEOF
rm -rf "$ICONSET_DIR" "$ICON_PNG"

cp "$ROOT_DIR/target/release/gardener" "$BUILD_BUNDLE/Contents/MacOS/gardener"
chmod +x "$BUILD_BUNDLE/Contents/MacOS/gardener"

cat > "$BUILD_BUNDLE/Contents/Info.plist" << 'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>es</string>
    <key>CFBundleDisplayName</key>
    <string>Gardener</string>
    <key>CFBundleExecutable</key>
    <string>gardener</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>com.gardener.gitmanager</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>Gardener</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$BUILD_BUNDLE"
echo "Bundle creado en: $BUILD_BUNDLE"
