#!/bin/sh
# Installs newo on this Mac, or updates it: the app in /Applications and the `newo` command.
# They share one database, so they are always updated together.
set -eu
cd "$(dirname "$0")"

# Rune's own bundler, at the revision the app is built with.
rev=$(sed -n 's/^rune = .*rev = "\([0-9a-f]*\)".*/\1/p' Cargo.toml)
cargo install --quiet --locked --git https://github.com/anomalyco/rune --rev "$rev" --root target/rune-cli rune-cli 2>/dev/null ||
    { echo "Couldn't build Rune's bundler at $rev." >&2; exit 1; }

target/rune-cli/bin/rune bundle --package newo-desktop
cargo install --quiet --locked --path crates/cli

# Moved, not copied, so Spotlight finds only one.
app=/Applications/newo.app
rm -rf "$app"
mv target/bundle/newo.app "$app"

echo "Installed $app and the newo command."
if pgrep -qf "^$app/"; then
    echo "newo is open: quit it and open it again to use this version."
fi
