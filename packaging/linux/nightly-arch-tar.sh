#!/usr/bin/env bash
# Stage the AniCraft Nightly-only handoff for the Arch packager.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
source_tree="$1"
work="$2"
destination="$3"
basename="$4"
stage="$work/$basename"

mkdir -p "$work"
cp -R "$source_tree" "$stage"
mkdir "$stage/bin/.anicraft-nightly"
mv "$stage/bin/anicraft" "$stage/bin/.anicraft-nightly/anicraft"
# The launcher every Nightly format installs: it starts the real program with
# --launch-profile nightly-v1 --profile-root <its own profile> -- <arguments>
# (packaging/linux/nightly-package-launch.sh).
# Leave share/ at the canonical ai.storyteller.anicraft IDs so arch-package.sh
# derives pkgname=ai.storyteller.anicraft.nightly and performs the nightly renames.
cp "$here/nightly-package-launch.sh" "$stage/bin/anicraft"
chmod 755 "$stage/bin/anicraft"

tar -C "$work" -czf "$destination/$basename.tar.gz" "$basename"
echo "wrote $destination/$basename.tar.gz"
