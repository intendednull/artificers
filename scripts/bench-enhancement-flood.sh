#!/usr/bin/env bash
# Compare two builds of the same enhancement_flood example. Use separate
# Cargo target directories and the same pinned toolchain for both.
# Optional third directory holds the native --features profile binary.
set -euo pipefail
export LC_ALL=C
if (( $# < 2 || $# > 3 )); then
    echo "Usage: $0 BASE_TARGET NEW_TARGET [PROFILE_TARGET]" >&2
    exit 2
fi
repeat=${REPEATS:-3}
[[ $repeat =~ ^[1-9][0-9]*$ ]]
rustc --version
wasmtime --version
measure_flood() {
    local target=$1 platform=$2 phase=$3 load
    shift 3
    load=$(uptime)
    load=${load##*average: }
    printf "LOAD %s %s %s %s\n" "$round" "$platform" "$phase" "$load"
    printf "%s %s\n" "$platform" "$phase"
    case "$platform" in
        native) "$target/debug/examples/enhancement_flood" "$@" ;;
        WASI) wasmtime run "$target/wasm32-wasip1/debug/examples/enhancement_flood.wasm" "$@" ;;
        *) exit 2 ;;
    esac
}
for (( round=1; round<=repeat; round++ )); do
    measure_flood "$1" native before
    measure_flood "$2" native after
    measure_flood "$2" WASI after
    measure_flood "$1" WASI before
done
if (( $# == 3 )); then
    round=profile
    measure_flood "$3" native full
    measure_flood "$3" native live --live
    measure_flood "$3" WASI live --live
fi
