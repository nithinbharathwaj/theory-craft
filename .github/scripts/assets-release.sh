#!/usr/bin/env bash
# Publishes the asset package that apps/web/assets.lock.json pins as the GitHub Release
# `assets-pob-<sha8>-<sha12>`, or, when that release exists, checks it holds the same bytes. The
# archive must be in $1, where the assets-release workflow downloads it, with the pinned sha256.
#
# Usage, from the repository root: .github/scripts/assets-release.sh <package directory>
set -euo pipefail
name=$(jq -r '.files[0].path' apps/web/assets.lock.json)
want=$(jq -r '.files[0].sha256' apps/web/assets.lock.json)
package="$1/$name"
if [ ! -f "$package" ]; then
  echo "::error::the build made $(ls "$1"), not $name, which apps/web/assets.lock.json pins"
  exit 1
fi
built=$(sha256sum "$package" | cut -d' ' -f1)
if [ "$built" != "$want" ]; then
  echo "::error::$name has sha256 $built; apps/web/assets.lock.json pins $want"
  exit 1
fi
tag="assets-${name#theory-craft-assets-}"
tag="${tag%.tar.zst}"
if gh release view "$tag" > /dev/null 2>&1; then
  published=$(mktemp -d)
  gh release download "$tag" --pattern "$name" --dir "$published"
  got=$(sha256sum "$published/$name" | cut -d' ' -f1)
  if [ "$got" != "$want" ]; then
    echo "::error::release $tag holds $name with sha256 $got, not $want"
    exit 1
  fi
  echo "release $tag already holds $name"
else
  gh release create "$tag" "$package" --target "$GITHUB_SHA" \
    --title "Asset package $tag" \
    --notes "Game art built by \`cargo xtask assets\` from Path of Building. Art © Grinding Gear Games; see NOTICE-ASSETS.md inside the archive. theory-craft is a fan-made tool, not affiliated with or endorsed by Grinding Gear Games. These images are not covered by theory-craft's MIT licence. sha256: $want"
fi
