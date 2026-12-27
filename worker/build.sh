#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

# Homebrew's rustc can shadow rustup and lacks the wasm32 target.
# Pin the toolchain used for the Worker build when Rust 1.89 is installed.
if command -v rustup >/dev/null 2>&1 && rustup target list --installed --toolchain 1.89.0 2>/dev/null | grep -qx wasm32-unknown-unknown; then
  export RUSTUP_TOOLCHAIN=1.89.0
  export PATH="$(dirname "$(rustup which rustc)"):$PATH"
fi

if ! command -v worker-build >/dev/null 2>&1; then
  echo "worker-build is required: cargo install worker-build@0.9.0" >&2
  exit 1
fi

exec worker-build --release
