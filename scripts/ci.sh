#!/usr/bin/env bash
# Copyright 2026 Contextual, Inc. https://mesher.sh
# This notice may not be modified or removed.
# SPDX-License-Identifier: Apache-2.0

# The checks a change must pass: the licence notice on every source file,
# formatting, clippy on the host and on the guest targets, the tests, the
# docs as docs.rs builds them, the crates as crates.io gets them (packaged
# alone, built on their wasm target), and cargo deny (deny.toml: advisories,
# licences, bans, sources).
# .github/workflows/ci.yml and license-review.yml run the same jobs.
#
#   scripts/ci.sh              every job
#   scripts/ci.sh fmt clippy   only those (notice fmt clippy test doc package deny)
set -euo pipefail
cd "$(dirname "$0")/.."

job_notice() {
  local mark='SPDX-License-Identifier: Apache-2.0' missing
  missing=$(git ls-files -co --exclude-standard -- '*.rs' '*.sh' 'crates/mesher-sdk/wit/*.wit' ':!crates/mesher-sdk/wit/deps' |
    while read -r file; do grep -q "$mark" < <(head -n 5 "$file") || echo "$file"; done)
  if [ -n "$missing" ]; then
    printf 'missing the licence notice:\n%s\n' "$missing" >&2
    return 1
  fi
}

job_fmt() {
  cargo fmt --all --check
}

job_clippy() {
  cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
  cargo clippy --locked -p mesher-sdk --target wasm32-wasip2 -- -D warnings
  cargo clippy --locked -p mesher-intake-sdk -p mesher-hook-sdk -p mesher-hook-generic --target wasm32-wasip1 -- -D warnings
}

job_test() {
  cargo test --locked --workspace --all-features
}

# docs.rs builds on the host target ([package.metadata.docs.rs]); a broken
# intra-doc link fails here, not after a release.
job_doc() {
  RUSTDOCFLAGS='-D warnings' cargo doc --locked --workspace --all-features --no-deps
}

# What crates.io gets: each crate packaged on its own (a file outside its
# directory is not in the package) and built from the package on the target
# it is for. The connector SDK's WIT is read only on wasm32. mesher-hook-sdk
# depends on mesher-intake-sdk, so the two are packaged together: the version
# they share need not be on crates.io yet.
job_package() {
  cargo package --locked -p mesher-manifest -p mesher-sdk-macros -p mesher-sdk --target wasm32-wasip2
  cargo package --locked -p mesher-intake-sdk -p mesher-hook-sdk --target wasm32-wasip1
}

job_deny() {
  cargo deny --locked check
}

jobs=("$@")
[ ${#jobs[@]} -gt 0 ] || jobs=(notice fmt clippy test doc package deny)
for job in "${jobs[@]}"; do
  case "$job" in
  notice | fmt | clippy | test | doc | package | deny)
    echo "== $job"
    "job_$job"
    ;;
  *)
    echo "unknown job: $job (notice fmt clippy test doc package deny)" >&2
    exit 2
    ;;
  esac
done
