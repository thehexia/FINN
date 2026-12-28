#!/bin/sh
# Print a fingerprint of what the virtual driver is built from. It is the same in
# every checkout, unlike the built binary, which depends on where it was built.
set -eu
cd "$(dirname "$0")/.."
find testing/virtual-scanner scripts/build-virtual-scanner.sh -type f ! -name .DS_Store |
    LC_ALL=C sort | xargs shasum -a 256 | shasum -a 256 | cut -d ' ' -f 1
