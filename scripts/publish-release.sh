#!/bin/bash
# Builds the DMG on this Mac and attaches it to the GitHub release of the current version's tag, because the GitHub runners
# cannot build the app. Creates the release (notes from CHANGELOG.md) if the tag has none yet; replaces an existing DMG of
# the same name. The Homebrew tap (Ragin-LundF/homebrew-tap) picks a new release up within an hour.
#
# Usage:  scripts/publish-release.sh
# Needs:  gh (logged in), the tag v<version> pushed, the "MediaManager Local Signing" certificate
#         (scripts/make-signing-cert.sh): a release is never signed ad hoc.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
tag="v$version"

# All checks first: the build takes minutes.
notes="$(awk -v v="$version" '/^## /{on = $2 == v; next} on' CHANGELOG.md)"
[ -n "$notes" ] || { echo "CHANGELOG.md has no section \"## $version - <date>\"." >&2; exit 1; }
git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "Tag $tag does not exist; commit, tag and push first." >&2; exit 1; }
remote="$(git ls-remote --tags origin "refs/tags/$tag" | cut -f1)"
[ "$remote" = "$(git rev-parse "refs/tags/$tag")" ] || { echo "Tag $tag is missing or different on GitHub; run: git push origin $tag" >&2; exit 1; }
# Files, not commits: main may already be a commit further.
git diff --quiet "$tag" -- || { echo "Your files differ from $tag; check out the tag first." >&2; exit 1; }
gh auth status --hostname github.com >/dev/null || { echo "Run: gh auth login" >&2; exit 1; }

MEDIAMANAGER_REQUIRE_SIGNING=1 scripts/package-app.sh --dmg
dmg="target/release/MediaManager_${version}_aarch64.dmg"

# A new release is published with its DMG in one step, so the tap never sees one without it.
if gh release view "$tag" >/dev/null 2>&1; then
  gh release upload "$tag" "$dmg" --clobber
else
  gh release create "$tag" "$dmg" --title "MediaManager $version" --notes "$notes" --verify-tag
fi
echo "Uploaded $dmg to $tag"
