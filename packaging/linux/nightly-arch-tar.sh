#!/usr/bin/env bash
# Stage the TuraPPT Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -R "$source_tree" "$stage"
mkdir "$stage/bin/.turappt-nightly"
mv "$stage/bin/turappt" "$stage/bin/.turappt-nightly/turappt-bin"
cp "$here/nightly-package-launch.sh" "$stage/bin/turappt"
chmod 755 "$stage/bin/turappt"
tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
