#!/bin/sh
# Build using the remote Rust build cache (overrides the global cargo guard's target dir).
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR_OVERRIDE:-/mnt/remote-cache/rust-build-cache/gk630k-rgb}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
exec cargo build "$@"
