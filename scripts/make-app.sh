#!/bin/sh
# Builds MacElk.app in .build/app.
#
#   scripts/make-app.sh            ad-hoc signed, this Mac's architecture
#   UNIVERSAL=1 SIGN_IDENTITY="Developer ID Application: ..." scripts/make-app.sh
#
# With a signing identity, everything is signed for notarisation: hardened
# runtime and secure timestamps, inside out (scripts/release.sh does this).
# VERSION, BUILD_NUMBER and SPARKLE_PUBLIC_KEY go into the Info.plist.
# (As MacBeeb's.)
set -e
cd "$(dirname "$0")/.."

if [ -n "$UNIVERSAL" ]; then
    ARCHS="--arch arm64 --arch x86_64"
fi
scripts/build-core.sh
swift build -c release $ARCHS --product MacElk
swift build -c release $ARCHS --product macelk-mcp
BIN=$(swift build -c release $ARCHS --show-bin-path)

APP=.build/app/MacElk.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$APP/Contents/Frameworks"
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
# Sparkle's licence, beside ours.
cp .build/artifacts/sparkle/Sparkle/LICENSE "$APP/Contents/Resources/Sparkle-LICENSE.txt"
# The licences of the crates the core uses.
cp "Licences/Rust crates.txt" "$APP/Contents/Resources/Rust-crates-LICENSES.txt"
# The release notes, for Help > What's New.
cp WHATSNEW.md "$APP/Contents/Resources/WhatsNew.md"
# ditto keeps the framework's symlinks.
ditto "$BIN/Sparkle.framework" "$APP/Contents/Frameworks/Sparkle.framework"

if [ -n "$SPARKLE_PUBLIC_KEY" ]; then
    plutil -replace SUPublicEDKey -string "$SPARKLE_PUBLIC_KEY" "$APP/Contents/Info.plist"
fi

if [ -n "$VERSION" ]; then
    plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Contents/Info.plist"
fi
if [ -n "$BUILD_NUMBER" ]; then
    plutil -replace CFBundleVersion -string "$BUILD_NUMBER" "$APP/Contents/Info.plist"
fi

IDENTITY="${SIGN_IDENTITY:--}"
if [ "$IDENTITY" = "-" ]; then
    # Ad hoc: no hardened runtime, whose library validation would reject
    # the (also ad hoc, so "different team") Sparkle framework.
    OPTIONS="--timestamp=none"
else
    OPTIONS="--options runtime --timestamp"
fi
sign() {
    codesign --force $OPTIONS --sign "$IDENTITY" "$@"
}

# Sparkle's helpers first (as Sparkle's documentation describes), then the
# framework, the MCP server and the app.
SPARKLE="$APP/Contents/Frameworks/Sparkle.framework/Versions/B"
sign "$SPARKLE/XPCServices/Installer.xpc"
sign --preserve-metadata=entitlements "$SPARKLE/XPCServices/Downloader.xpc"
sign "$SPARKLE/Autoupdate"
sign "$SPARKLE/Updater.app"
sign "$APP/Contents/Frameworks/Sparkle.framework"
sign "$APP/Contents/MacOS/macelk-mcp"
sign "$APP"
codesign --verify --deep --strict "$APP"
echo "Built $APP"
