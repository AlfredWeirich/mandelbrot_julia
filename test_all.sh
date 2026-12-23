#!/usr/bin/env bash
set -euo pipefail

# Runs clippy (-D warnings) and all unit tests across all 3 numeric backends
# (use_rug, use_f64, use_f32). Pass `--bench` to also run the release benchmark.

RUN_BENCH=false
for arg in "$@"; do
    case "$arg" in
        --bench) RUN_BENCH=true ;;
        -h|--help)
            echo "Usage: $0 [--bench]"
            echo "  --bench   Also run the release render performance benchmark"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            echo "Usage: $0 [--bench]" >&2
            exit 1
            ;;
    esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

step() {
    printf "\n==> %s\n" "$1"
}

step "[1/3] Default backend (use_rug): clippy & tests"
cargo clippy --all-targets -- -D warnings
cargo test

step "[2/3] Native f64 backend (use_f64): clippy & tests"
cargo clippy --all-targets --no-default-features --features use_f64 -- -D warnings
cargo test --no-default-features --features use_f64

step "[3/3] Native f32 backend (use_f32): clippy & tests"
cargo clippy --all-targets --no-default-features --features use_f32 -- -D warnings
cargo test --no-default-features --features use_f32

if [ "$RUN_BENCH" = true ]; then
    step "[Bench] Release render performance benchmark (use_rug)"
    cargo test --release --lib bench_render_performance -- --ignored --nocapture
fi

printf "\nAll checks and tests passed!\n"
