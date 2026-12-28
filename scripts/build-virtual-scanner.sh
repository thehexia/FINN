#!/bin/sh
# Build FINN's virtual TWAIN driver (macOS). With `install`, also copy it to
# where TWAIN looks for drivers, which asks for an administrator password.
#
# Needs Xcode and Qt 6 (`brew install qt`).
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
build="$root/target/virtual-scanner"
bundle="$build/FinnVirtualScanner.ds"
installed="/Library/Image Capture/TWAIN Data Sources"

[ "$(uname -s)" = Darwin ] || { echo "only macOS is supported" >&2; exit 1; }
qmake="$(brew --prefix qt)/bin/qmake"
[ -x "$qmake" ] || { echo "Qt 6 is missing: brew install qt" >&2; exit 1; }

mkdir -p "$build/obj"
cd "$build/obj"
"$qmake" "$root/testing/virtual-scanner/virtual-scanner.pro" \
    QMAKE_APPLE_DEVICE_ARCHS="$(uname -m)"
make -j"$(sysctl -n hw.ncpu)"

rm -rf "$bundle"
mkdir -p "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp libFinnVirtualScanner.dylib "$bundle/Contents/MacOS/FinnVirtualScanner"
cp "$root/testing/virtual-scanner/Info.plist" "$bundle/Contents/"
cp "$root/testing/virtual-scanner/resources/TWAIN_logo.png" "$bundle/Contents/Resources/"
# check-scan.sh compares this with the sources to spot an out-of-date install.
"$root/scripts/virtual-scanner-fingerprint.sh" > "$bundle/Contents/Resources/source.sha256"
codesign --force --sign - "$bundle"
echo "built $bundle"

if [ "${1:-}" = install ]; then
    sudo rm -rf "$installed/FinnVirtualScanner.ds"
    sudo cp -R "$bundle" "$installed/"
    echo "installed to $installed"
fi
