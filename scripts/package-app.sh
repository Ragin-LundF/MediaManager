#!/bin/bash
# Builds target/release/MediaManager.app: release binary, Info.plist, icon, licences. Not notarized, so Gatekeeper asks on
# the first launch (right-click > Open). Signed with the certificate of scripts/make-signing-cert.sh, so macOS keeps the
# permissions across builds. Without it signed ad hoc, and macOS asks for them after every build.
# With --dmg also target/release/MediaManager_<version>_aarch64.dmg, the name the Homebrew tap looks for.
# Needs cargo-about: cargo install --locked cargo-about
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH" # rustup proxy, so rust-toolchain.toml applies

export PATH="$PATH:$HOME/.cargo/bin" # cargo-about

command -v cargo-about >/dev/null || { echo "missing: cargo install --locked cargo-about" >&2; exit 1; }
cargo build --release --locked -p mediamanager
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"

app="target/release/MediaManager.app"
rm -rf "$app"
licenses="$app/Contents/Resources/Licenses"
mkdir -p "$app/Contents/MacOS" "$licenses"
cp target/release/MediaManager "$app/Contents/MacOS/"
cp crates/mediamanager/assets/icon/AppIcon.icns "$app/Contents/Resources/"
cp crates/mediamanager/assets/fonts/licenses/*.txt crates/mediamanager/assets/icons/LICENSE-LUCIDE.txt "$licenses/"
cargo about generate --locked --fail -m crates/mediamanager/Cargo.toml -c scripts/licenses/about.toml \
  -o "$licenses/THIRD-PARTY-NOTICES.txt" scripts/licenses/about.hbs

cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>MediaManager</string>
  <key>CFBundleDisplayName</key><string>MediaManager</string>
  <key>CFBundleIdentifier</key><string>dev.ragin.mediamanager</string>
  <key>CFBundleExecutable</key><string>MediaManager</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.entertainment</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>CFBundleLocalizations</key><array><string>en</string><string>de</string></array>
  <!-- malloc keeps freed image buffers cached until memory pressure; this app frees many. -->
  <key>LSEnvironment</key><dict><key>MallocLargeCache</key><string>0</string></dict>
  <key>NSDesktopFolderUsageDescription</key><string>MediaManager manages the movies and TV shows in the folders you add.</string>
  <key>NSDocumentsFolderUsageDescription</key><string>MediaManager manages the movies and TV shows in the folders you add.</string>
  <key>NSDownloadsFolderUsageDescription</key><string>MediaManager manages the movies and TV shows in the folders you add.</string>
  <key>NSRemovableVolumesUsageDescription</key><string>MediaManager manages the movies and TV shows on drives you add.</string>
  <key>NSNetworkVolumesUsageDescription</key><string>MediaManager manages the movies and TV shows on network volumes you add.</string>
</dict>
</plist>
EOF

plutil -lint "$app/Contents/Info.plist" >/dev/null
identity="MediaManager Local Signing"
ids="$(security find-identity -v -p codesigning)"
if ! grep -qF "\"$identity\"" <<<"$ids"; then
  [ -z "${MEDIAMANAGER_REQUIRE_SIGNING:-}" ] || { echo "error: no certificate \"$identity\" (run scripts/make-signing-cert.sh)" >&2; exit 1; }
  echo "warning: no certificate \"$identity\" (run scripts/make-signing-cert.sh), signing ad hoc" >&2
  identity=-
fi
codesign --force --sign "$identity" "$app"
echo "Built $app ($version)"

if [ "${1:-}" = "--dmg" ]; then
  stage="$(mktemp -d)"
  trap 'rm -rf "$stage"' EXIT
  cp -R "$app" "$stage/"
  ln -s /Applications "$stage/Applications"
  dmg="target/release/MediaManager_${version}_aarch64.dmg"
  rm -f "$dmg"
  # `diskutil image` replaces hdiutil from macOS 27 on.
  if diskutil image create from --help >/dev/null 2>&1; then
    diskutil image create from --format UDZO --volumeName MediaManager "$stage" "$dmg" >/dev/null
  else
    hdiutil create -volname MediaManager -srcfolder "$stage" -format UDZO "$dmg" >/dev/null
  fi
  echo "Built $dmg"
fi
