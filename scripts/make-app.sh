#!/bin/sh
# Builds MacElk.app in .build/app.
#
#   scripts/make-app.sh            ad-hoc signed, this Mac's architecture
#   UNIVERSAL=1 SIGN_IDENTITY="Developer ID Application: ..." scripts/make-app.sh
#
# With a signing identity, the app is signed for notarisation: hardened
# runtime and a secure timestamp. (As MacBeeb's.)
set -e
cd "$(dirname "$0")/.."

if [ -n "$UNIVERSAL" ]; then
    ARCHS="--arch arm64 --arch x86_64"
fi
swift build -c release $ARCHS --product MacElk
swift build -c release $ARCHS --product macelk-mcp
BIN=$(swift build -c release $ARCHS --show-bin-path)

APP=.build/app/MacElk.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN/MacElk" "$APP/Contents/MacOS/"
# The MCP server, for agents: claude mcp add macelk -- .../MacElk.app/Contents/MacOS/macelk-mcp --attach
cp "$BIN/macelk-mcp" "$APP/Contents/MacOS/"
cp Resources/Info.plist "$APP/Contents/"
cp -R "$BIN/macelk_ElkROMs.bundle" "$APP/Contents/Resources/"
# The Game Library's catalogue, tapes and covers.
cp -R "$BIN/macelk_ElkLibrary.bundle" "$APP/Contents/Resources/"
# The icon: Icon Composer's AppIcon.icon (drawn by Tools/icon/draw.py),
# compiled to Assets.car for macOS 26 and AppIcon.icns.
xcrun actool Resources/AppIcon.icon --compile "$APP/Contents/Resources" --platform macosx \
    --minimum-deployment-target 26.0 --app-icon AppIcon \
    --output-partial-info-plist .build/app/AppIcon-partial.plist > /dev/null
rm .build/app/AppIcon-partial.plist
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"

if [ -n "$VERSION" ]; then
    plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Contents/Info.plist"
fi
if [ -n "$BUILD_NUMBER" ]; then
    plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$APP/Contents/Info.plist"
fi

IDENTITY="${SIGN_IDENTITY:--}"
if [ "$IDENTITY" = "-" ]; then
    OPTIONS="--timestamp=none"
else
    OPTIONS="--options runtime --timestamp"
fi
codesign --force $OPTIONS --sign "$IDENTITY" "$APP/Contents/MacOS/macelk-mcp"
codesign --force $OPTIONS --sign "$IDENTITY" "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP"
