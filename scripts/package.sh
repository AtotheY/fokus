#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
npm run build:ui
command -v cargo >/dev/null || { echo "Install stable Rust and put cargo on PATH." >&2; exit 1; }
# Rust includes source locations in panic messages, including locations in dependencies.
sep=$'\x1f'
flags="${CARGO_ENCODED_RUSTFLAGS:-}"
if [[ -z "$flags" && -n "${RUSTFLAGS:-}" ]]; then
  flags="${RUSTFLAGS// /$sep}"
fi
for mapping in "$HOME=/home/build" "$PWD=/src/fokus" "${CARGO_HOME:-$HOME/.cargo}=/cargo" "$(rustc --print sysroot)=/rust"; do
  flags="${flags:+$flags$sep}--remap-path-prefix=$mapping"
done
export CARGO_ENCODED_RUSTFLAGS="$flags"
export COPYFILE_DISABLE=1
cargo build --workspace --locked --release --features custom-protocol
app="dist/Curbox.app"
mac="$app/Contents/MacOS"
res="$app/Contents/Resources"
rm -rf "$app"
mkdir -p "$mac" "$res" target/Curbox.iconset
install -m 755 target/release/fokus "$mac/Curbox"
install -m 755 target/release/fokus-helper "$mac/fokus-helper"
/usr/bin/strip -S -x "$mac/Curbox" "$mac/fokus-helper"
cp -R public/icons "$res/"
cp -R themes "$res/"
cp scripts/{install,uninstall}-helper.sh "$res/"
mkdir -p "$res/licenses"
cp LICENSE NOTICE.md licenses/*.txt "$res/licenses/"
cp desktop/Info.plist "$app/Contents/Info.plist"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" desktop/icons/icon.png --out "target/Curbox.iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" desktop/icons/icon.png --out "target/Curbox.iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns target/Curbox.iconset -o "$res/Curbox.icns"
sign=(--force --sign "${CURBOX_SIGN_IDENTITY:--}")
if [[ -n "${CURBOX_SIGN_IDENTITY:-}" ]]; then
  sign+=(--options runtime --timestamp)
fi
codesign "${sign[@]}" "$mac/fokus-helper"
codesign "${sign[@]}" --entitlements desktop/entitlements.plist "$app"
codesign --verify --strict --deep "$app"
zip="dist/Curbox-$(uname -m).zip"
ditto --norsrc --noextattr --noqtn -c -k --keepParent "$app" "$zip"
if [[ -n "${CURBOX_NOTARY_PROFILE:-}" ]]; then
  xcrun notarytool submit "$zip" --keychain-profile "$CURBOX_NOTARY_PROFILE" --wait
  xcrun stapler staple "$app"
  xcrun stapler validate "$app"
  ditto --norsrc --noextattr --noqtn -c -k --keepParent "$app" "$zip"
fi
# Standard Installer payload. No install hooks or automatic helper activation.
staging=$(mktemp -d "$PWD/target/pkg.XXXXXX")
trap 'rm -rf "$staging"' EXIT
ditto "$app" "$staging/Curbox.app"
chmod -R u+rwX,go+rX,go-w "$staging/Curbox.app"
pkgbuild --root "$staging" --install-location /Applications --ownership recommended \
  --identifier io.github.rezayov.curbox --version "$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' desktop/Info.plist)" \
  dist/Curbox.pkg
echo "Built $app, $zip and dist/Curbox.pkg"
