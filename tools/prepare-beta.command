#!/bin/bash
# Rehearse a local release from HEAD. This script has no upload, tag or push step.
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
if [[ $# != 1 || $(uname -s) != Darwin || $(uname -m) != arm64 ]]; then
    echo 'Use tools/prepare-beta.command NEW_OUTPUT_DIRECTORY on Apple Silicon.' >&2
    exit 2
fi
if [[ -e "$1" || -L "$1" ]]; then echo "Choose a new review directory." >&2; exit 2; fi
if [[ -n $(git status --porcelain) ]]; then echo "Review and commit local changes first." >&2; exit 2; fi
umask 022
dest="$1"
[[ "$dest" = /* ]] || dest="$PWD/$dest"
revision=$(git rev-parse HEAD)
name=Ford-2015-IPC-Emulator
work=$(mktemp -d "${TMPDIR:-/tmp}/ipc-review.XXXXXXXX")
echo "Build and synthetic test logs in $work"
git archive --format=zip --prefix="$name/" --output="$work/source.zip" "$revision"
cd "$work"
unzip -q source.zip
cd "$name"
# Only the reviewed, fixed synthetic EEPROM may be packaged as an image.
example="example_assets/2015_mustang_gt/synthetic-gt-logical.bin"
expected="91602ab287010adcef1c0d6d12ba98674f604adbc6d264858aa30646a9bb9828"
echo "$expected  $example" | shasum -a 256 --check -
if find . -type f \( -iname '*.bin' -o -iname '*.vbf' -o -iname '*.ab' -o -iname '*.abt' -o -iname '*.ipcprofile' -o -iname 'LocalProfile.json' \) ! -path "./$example" -print | grep .; then
    echo "Unexpected image or profile in the source archive." >&2
    exit 1
fi
# Isolate all compilation and tests from the developer's target and cache.
unset CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
export CARGO_HOME="$work/cargo"
mkdir "$CARGO_HOME"
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked --offline -- -D warnings
cargo test --workspace --locked --offline >"$work/rust.log" 2>&1 || { tail -25 "$work/rust.log"; exit 1; }
awk '/^test result:/{n+=$4} END{print n " tests passed"}' "$work/rust.log"
./build-mac.command --test-build
mkdir "$work/screens"
"target/release/Window Test.app/Contents/MacOS/FordIPC" "$work/screens" >"$work/desktop.log" 2>&1 ||
    { tail -20 "$work/desktop.log"; exit 1; }
./build-mac.command --build-only
app="Ford 2015 IPC Emulator.app"
worker="target/release/$app/Contents/MacOS/full_emulator"
release=$("$worker" --version)
version=${release##* }
[[ $version = "$(/usr/libexec/PlistBuddy -c 'Print :IPCRelease' "target/release/$app/Contents/Info.plist")" ]]
[[ ! -e "target/release/$app/Contents/Resources/LocalProfile.json" ]]
"$worker" --scenario example_assets/scenarios/lcd.ipc --artifacts "$work/lcd" >"$work/lcd.log"
grep '^PASS scenario' "$work/lcd.log"
stem="$name-v$version"
mac="$stem-mac-arm64"
mkdir -p "$work/$mac/Screenshots"
mkdir "$work/$mac/Examples"
cp "$example" "$work/$mac/Examples/"
ditto --norsrc "target/release/$app" "$work/$mac/$app"
cp LICENSE CHANGELOG.md "$work/$mac/"
for shot in guide power diagnostics ford-firmware; do
    cp "$work/screens/$shot.png" "$work/$mac/Screenshots/"
done
sed "s/__RELEASE__/$version/g" tools/quick-start.html.in >"$work/$mac/Quick Start.html"
cd "$work"
# Ad hoc is the default for private review. Setting this identity is a
# separate, deliberate distribution step that asks Apple for a timestamp.
if [[ -n "${IPC_DEVELOPER_ID:-}" ]]; then
    for target in "$mac/$app/Contents/MacOS/full_emulator" "$mac/$app"; do
        codesign --force --options runtime --timestamp --sign "$IPC_DEVELOPER_ID" "$target"
    done
fi
codesign --verify --strict --deep "$mac/$app"
ditto -c -k --norsrc --keepParent "$mac" "$mac.zip"
unzip -q "$mac.zip" -d expanded
codesign --verify --strict --deep "expanded/$mac/$app"
test -s "expanded/$mac/$app/Contents/Resources/LICENSE"
test -s "expanded/$mac/Quick Start.html"
echo "$expected  expanded/$mac/Examples/${example##*/}" | shasum -a 256 --check -
"expanded/$mac/$app/Contents/MacOS/full_emulator" >"$work/app.log"
grep '^PASS synthetic' "$work/app.log"
mv source.zip "$stem-source.zip"
printf "%s  %s\n" "$version" "$revision" > BUILD.txt
shasum -a 256 "$stem-source.zip" "$mac.zip" BUILD.txt > SHA256SUMS
mkdir "$dest"
cp "$stem-source.zip" "$mac.zip" BUILD.txt SHA256SUMS "$dest/"
cd "$dest"
shasum -a 256 --check SHA256SUMS
echo "Local review files in $dest"
