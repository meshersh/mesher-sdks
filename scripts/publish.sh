#!/usr/bin/env bash
# Copyright 2026 Contextual, Inc. https://mesher.sh
# This notice may not be modified or removed.
# SPDX-License-Identifier: Apache-2.0

# Publishes every crate of the workspace that is not `publish = false` and
# whose version is not on crates.io yet, in dependency order (cargo publish
# --workspace works the order out). A crate already published at its version
# is skipped, so a release that failed part-way can simply be run again.
#
#   scripts/publish.sh                 publish (needs CARGO_REGISTRY_TOKEN or
#                                      cargo login)
#   scripts/publish.sh --dry-run       package and verify, upload nothing
#   RELEASE_TAG=v0.7.0 scripts/publish.sh
#                                      first check that the tag names the
#                                      crates' version (.github/workflows/release.yml)
set -euo pipefail
cd "$(dirname "$0")/.."

index=${CRATES_INDEX:-https://index.crates.io}

body=$(mktemp)
trap 'rm -f "$body"' EXIT

# The sparse index path of a crate name: 1/a, 2/ab, 3/a/abc, ab/cd/abcd...
index_path() {
  local name
  name=$(tr '[:upper:]' '[:lower:]' <<<"$1")
  case ${#name} in
  1 | 2) echo "${#name}/$name" ;;
  3) echo "3/${name:0:1}/$name" ;;
  *) echo "${name:0:2}/${name:2:2}/$name" ;;
  esac
}

# Whether crates.io has `name` at `version` (yanked or not: either way the
# version cannot be uploaded again).
published() {
  local name=$1 version=$2 code
  code=$(curl -sS -o "$body" -w '%{http_code}' "$index/$(index_path "$name")")
  case "$code" in
  200) jq -e --arg v "$version" 'select(.vers == $v)' "$body" >/dev/null ;;
  404) return 1 ;;
  *)
    echo "crates.io index answered $code for $name" >&2
    exit 1
    ;;
  esac
}

crates=$(cargo metadata --locked --no-deps --format-version 1 |
  jq -r '.packages[] | select(.publish != []) | "\(.name) \(.version)"' | sort)

if [ -n "${RELEASE_TAG:-}" ]; then
  want=${RELEASE_TAG#v}
  wrong=$(awk -v want="$want" '$2 != want' <<<"$crates")
  if [ -n "$wrong" ]; then
    printf 'tag %s does not match these crates (bump workspace.package.version and the\nworkspace.dependencies versions in Cargo.toml first):\n%s\n' "$RELEASE_TAG" "$wrong" >&2
    exit 1
  fi
fi

args=()
while read -r name version; do
  if published "$name" "$version"; then
    echo "skip $name $version: already on crates.io"
  else
    echo "publish $name $version"
    args+=(-p "$name")
  fi
done <<<"$crates"

if [ ${#args[@]} -eq 0 ]; then
  echo "nothing to publish"
  exit 0
fi
cargo publish --locked "${args[@]}" "$@"
