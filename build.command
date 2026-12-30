#!/bin/sh
set -eu
cd "$(dirname "$0")"
if [ -d "$HOME/.cargo/bin" ]; then export PATH="$HOME/.cargo/bin:$PATH"; fi
if ! command -v cargo >/dev/null 2>&1; then
    echo "Install Rust from https://rust-lang.org/tools/install/ and reopen this file."
    exit 1
fi
cargo build --locked --offline --release
if [ "$#" -gt 0 ]; then
    exec target/release/full_emulator "$@"
fi
mkdir -p .local
out=$(mktemp -d "$PWD/.local/self-test.XXXXXXXX")
target/release/full_emulator --frame "$out/test.bmp"
echo "LCD capture: $out/test.bmp"
open -a Preview "$out/test.bmp"
