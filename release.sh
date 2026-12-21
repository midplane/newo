#!/bin/sh
# Starts a release: tags the version in Cargo.toml and pushes the tag. GitHub Actions
# (.github/workflows/release.yml) then builds the app and the command, publishes the release
# and updates the Homebrew cask.
set -eu
cd "$(dirname "$0")"

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
tag="v$version"

[ -z "$(git status --porcelain)" ] || { echo "Commit or stash the changes first." >&2; exit 1; }
git fetch --quiet origin main
[ "$(git rev-parse HEAD)" = "$(git rev-parse origin/main)" ] || { echo "Release what is on origin/main: push or pull first." >&2; exit 1; }
! git rev-parse -q --verify "refs/tags/$tag" >/dev/null || { echo "$tag exists: raise the version in Cargo.toml." >&2; exit 1; }
grep -qx "## $version" CHANGELOG.md || { echo "Add a \"## $version\" section to CHANGELOG.md first." >&2; exit 1; }

git tag -a "$tag" -m "newo $version"
git push --quiet origin "$tag"
echo "Pushed $tag. Follow the build with: gh run watch \$(gh run list --workflow release.yml --limit 1 --json databaseId -q '.[0].databaseId')"
