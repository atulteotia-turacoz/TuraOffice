#!/usr/bin/env bash
# Stage the TuraWord Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -R "$source_tree" "$stage"
mkdir "$stage/bin/.turaword-nightly"
mv "$stage/bin/turaword" "$stage/bin/.turaword-nightly/turaword"
cp "$here/nightly-launcher.sh" "$stage/bin/turaword"
chmod 755 "$stage/bin/turaword"
tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
