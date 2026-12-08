#!/bin/sh
# Builds target/release/CrustaceanCAD.app from the release binary, with the app icon.
set -eu
cd "$(dirname "$0")/../../.."
cargo build --release -p mcad-mac
APP=target/release/CrustaceanCAD.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp target/release/mcad-mac "$APP/Contents/MacOS/mcad-mac"
cp apps/mcad-mac/assets/Info.plist "$APP/Contents/Info.plist"
cp apps/mcad-mac/assets/AppIcon.icns "$APP/Contents/Resources/AppIcon.icns"
echo "Built $APP"
