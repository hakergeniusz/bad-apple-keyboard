#!/bin/sh
# Build and run against the remote build cache. Pass --mock for the simulated keyboard.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR_OVERRIDE:-/mnt/remote-cache/rust-build-cache/gk630k-rgb}"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"
exec cargo run -- "$@"
