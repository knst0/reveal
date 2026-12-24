#!/usr/bin/env bash
# Assemble Reveal.app and the .dmg release artifact.
#   macos-bundle.sh <version> <downloaded-tarball-dir> <dest-dir>
set -euo pipefail

version="${1:?version}"
src="${2:?tarball dir}"
dest="${3:?dest dir}"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

tar -xzf "${src}/reveal-aarch64-apple-darwin.tar.gz" -C "$work"

app="${work}/Reveal.app/Contents"
mkdir -p "${app}/MacOS" "${app}/Resources"

mv "${work}/reveal" "${app}/MacOS/reveal"
chmod +x "${app}/MacOS/reveal"
file "${app}/MacOS/reveal"

cp "${root}/assets/icons/app/reveal.icns" "${app}/Resources/reveal.icns"
cp "${root}/LICENSE" "${app}/Resources/LICENSE"
cargo run --quiet --locked -p xtask --no-default-features -- info-plist "$version" > "${app}/Info.plist"
plutil -lint "${app}/Info.plist"

codesign --force --sign - --timestamp=none "${work}/Reveal.app"
codesign --verify --strict --verbose=2 "${work}/Reveal.app"

staging="${work}/staging"
mkdir -p "$staging" "$dest"
cp -R "${work}/Reveal.app" "$staging/"
ln -s /Applications "${staging}/Applications"

hdiutil create \
  -volname Reveal \
  -srcfolder "$staging" \
  -size "$(( $(du -ms "$staging" | cut -f1) + 64 ))m" \
  -ov -format UDZO \
  "${dest}/reveal-${version}-macos.dmg"

ls -l "$dest"
