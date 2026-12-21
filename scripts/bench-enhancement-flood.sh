#!/usr/bin/env bash
# Compare two builds of the same enhancement_flood example. Use separate
# Cargo target directories and the same pinned toolchain for both.
# Optional third directory holds the native --features profile binary.
set -euo pipefail
export LC_ALL=C
mode=()
if [[ ${1:-} == --live ]]; then
    mode=(--live)
    shift
fi
if (( $# < 2 || $# > 3 || (${#mode[@]} > 0 && $# > 2) )); then
    echo "Usage: $0 BASE_TARGET NEW_TARGET [PROFILE_TARGET] or $0 --live BASE_TARGET NEW_TARGET" >&2
    exit 2
fi
repeat=${REPEATS:-3}
[[ $repeat =~ ^[1-9][0-9]*$ ]]
rustc --version
wasmtime --version

# Linux load averages alone cannot reveal a shared CPU quota. Record
# controller values, never host or cgroup names. Check ancestor quotas too.
record_quota() {
    [[ -r /proc/self/cgroup ]] || return 0
    local path limit count
    path="/sys/fs/cgroup$(awk -F: '$1 == "0" {print $3}' /proc/self/cgroup)"
    while [[ $path == /sys/fs/cgroup/?* ]]; do
        if [[ -r $path/cpu.max && -r $path/cpu.stat ]]; then
            limit=$(cat "$path/cpu.max")
            count=$(awk '$1 == "nr_throttled" {print $2}' "$path/cpu.stat")
            printf "QUOTA %s throttled %s\n" "$limit" "${count:-unknown}"
        fi
        path=${path%/*}
    done
}

measure_flood() {
    local target=$1 platform=$2 phase=$3 load
    shift 3
    record_quota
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
    measure_flood "$1" native before "${mode[@]}"
    measure_flood "$2" native after "${mode[@]}"
    measure_flood "$2" WASI after "${mode[@]}"
    measure_flood "$1" WASI before "${mode[@]}"
done
if (( $# == 3 )); then
    round=profile
    measure_flood "$3" native full
    measure_flood "$3" native live --live
    measure_flood "$3" WASI live --live
fi
record_quota
