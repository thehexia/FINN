#!/usr/bin/env bash
# Lints the Windows builds (32-bit and 64-bit) from any OS. Checks that the code
# compiles, not that it works. Needs rustup; see README.md.
set -euo pipefail
cd "$(dirname "$0")/.."

targets=(x86_64-pc-windows-msvc i686-pc-windows-msvc)
toolchain=1.88.0

rustup=$(command -v rustup || echo /opt/homebrew/opt/rustup/bin/rustup)
if [[ ! -x $rustup ]]; then
    echo "rustup not found; see README.md" >&2
    exit 1
fi

# Another Rust install earlier on PATH has no Windows targets.
PATH="$(dirname "$("$rustup" which rustc --toolchain "$toolchain")"):$PATH"
export PATH
export CARGO_TARGET_DIR=target/windows

for target in "${targets[@]}"; do
    cargo clippy --all-targets --target "$target" -- -D warnings
done
