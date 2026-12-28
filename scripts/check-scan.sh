#!/bin/sh
# Scan through the real app, helper and TWAIN with FINN's virtual driver,
# unattended. Fails if the driver is missing or out of date. Never scans a real scanner.
set -eu

cd "$(dirname "$0")/.."

[ "$(uname -s)" = Darwin ] || { echo "the scan check runs only on macOS" >&2; exit 1; }
driver="/Library/Image Capture/TWAIN Data Sources/FinnVirtualScanner.ds"
if [ ! -d "$driver" ]; then
    echo "the virtual driver is not installed: ./scripts/build-virtual-scanner.sh install" >&2
    exit 1
fi

# An out-of-date driver would test old code.
installed=$(cat "$driver/Contents/Resources/source.sha256" 2>/dev/null || true)
if [ "$installed" != "$(./scripts/virtual-scanner-fingerprint.sh)" ]; then
    echo "the installed driver is out of date: ./scripts/build-virtual-scanner.sh install" >&2
    exit 1
fi

cargo build --bin finn-scanner-helper
cargo test -p finn --test scan -- --ignored
