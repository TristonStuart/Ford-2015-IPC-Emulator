#!/bin/bash
# Build and sign a self-contained local Mac bundle. No network step.
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
if [[ "$(uname -s)" != Darwin ]]; then
    echo 'Use cargo run --release on other systems. This target needs macOS.'
    exit 1
fi
if ! command -v cargo >/dev/null || ! xcrun -f swiftc >/dev/null; then
    echo 'Install Rust and the Xcode Command Line Tools first.'
    exit 1
fi
root="$PWD"
src="$root/full_emulator/macos"
build="$root/target/mac"
export MACOSX_DEPLOYMENT_TARGET=14.0
mkdir -p "$build/modules"
cargo build --release --locked --offline -p full_emulator
name="Ford 2015 IPC Emulator"
# The test harness is compiled only for explicit window checks.
swift_args=(-swift-version 5 -parse-as-library -module-cache-path "$build/modules")
sources=("$src"/*.swift)
if [[ "${1:-}" == --test || "${1:-}" == --test-build ]]; then
    name="Window Test"
    swift_args+=(-D BENCH_TEST)
    sources+=("$src"/Tests/*.swift)
else
    swift_args+=(-O)
fi
bundle="$root/target/release/$name.app"
dest="$bundle/Contents"
mkdir -p "$dest/MacOS" "$dest/Resources"
if [[ -e "$dest/Resources/LocalProfile.json" ]]; then
    echo "Found a private profile in the build destination. Use a fresh build folder." >&2
    exit 1
fi
cp "$root/LICENSE" "$dest/Resources/LICENSE"
# Cargo is the single source for the product version. Apple requires a numeric short version.
release=$("$root/target/release/full_emulator" --version)
release=${release##* }
sed -e "s/__VERSION__/${release%%-*}/g" -e "s/__RELEASE__/$release/g" "$src/Info.plist" >"$dest/Info.plist"
plutil -lint "$dest/Info.plist" >/dev/null
cp "$root/target/release/full_emulator" "$dest/MacOS/full_emulator"
xcrun swiftc "${swift_args[@]}" "${sources[@]}" -o "$dest/MacOS/FordIPC"
if [[ "$name" != "Window Test" ]]; then
    if [[ ! -f "$build/Instrument.icns" || "$src/Tools/Icon.swift" -nt "$build/Instrument.icns" ]]; then
        xcrun swiftc -module-cache-path "$build/modules" "$src/Tools/Icon.swift" -o "$build/DrawIcon"
        "$build/DrawIcon" "$build/Instrument.icns"
    fi
    cp "$build/Instrument.icns" "$dest/Resources/Instrument.icns"
fi
codesign --force --sign - "$dest/MacOS/full_emulator"
codesign --force --sign - "$bundle"
codesign --verify --strict "$bundle"
echo "$bundle"
if [[ "${1:-}" == --test ]]; then
    output=$(mktemp -d "$build/window.XXXXXXXX")
    echo "Window samples in $output"
    "$dest/MacOS/FordIPC" "$output" "${@:2}"
elif [[ $# == 0 ]]; then
    open "$bundle"
fi
