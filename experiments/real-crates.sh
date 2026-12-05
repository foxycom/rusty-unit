#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || -z "$1" ]]; then
    printf 'Usage: make real-crates CRATES_DIR=/path/to/unpacked-releases\n' >&2
    exit 2
fi

crates_dir=$(cd "$1" && pwd -P)
repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
target="$repo/compiler/driver/target"
if ! command -v jq >/dev/null; then
    printf 'The real-crate replay report requires jq.\n' >&2
    exit 2
fi
for release in quick-xml-0.42.0 time-0.3.55 humantime-2.4.0; do
    if [[ ! -f "$crates_dir/$release/Cargo.lock" ]]; then
        printf 'Expected the unpacked release with its lockfile at %s\n' "$crates_dir/$release" >&2
        exit 2
    fi
done

run_root=$(mktemp -d "$target/real-crates.XXXXXX")
printf 'Run directory: %s\n' "$run_root"

run() {
    local name=$1 version=$2 samples=$3
    shift 3
    local source="$crates_dir/$name-$version" output="$run_root/$name"

    printf '%s %s: ' "$name" "$version"
    "$target/debug/rusty-unit" search --crate "$source" --output "$output" \
        --seed 42 --samples "$samples" --algorithm dynamosa "$@"
    jq -e --arg name "$name" --arg version "$version" \
        'any(.packages[]; .name == $name and .version == $version)' \
        "$output/metadata.stdout" > /dev/null
    cmp "$source/Cargo.lock" "$output/crate/Cargo.lock"

    # The import manifest is emitted only after the archive passed replay.
    jq -en --arg package "$name" --arg version "$version" --argjson budget "$samples" \
        --slurpfile summary "$output/summary.json" --slurpfile verified "$output/archive-import.json" '
      $summary[0] as $run | $verified[0] as $archive |
      select(($run.candidates | length) == $budget and $run.passed == $budget and
             ($run.archive | length) > 0 and
             ([$archive.modules[] | (.behavior_checks + .coverage_only)[]] | sort)
                 == ([$run.archive[].id] | sort)) |
      {package: $package, version: $version, toolchain: $archive.toolchain,
       algorithm: $run.algorithm, seed: $run.seed,
       budget: $budget, exercised_targets: ([$run.candidates[].function] | unique),
       covered_blocks: $run.covered_blocks, total_blocks: $run.total_blocks,
       replayed: ($run.archive | length),
       behavior_checks: ([$archive.modules[].behavior_checks[]] | length)}
    ' > "$output/replay-report.json"
}

run quick-xml 0.42.0 48 --parser-corpus "$repo/experiments/quick-xml-expectations.json"
run time 0.3.55 48 --enum-method-checks "$repo/experiments/time-enum-method-checks.json"
run humantime 2.4.0 96 --parser-corpus "$repo/experiments/humantime-corpus.json"
jq -s '{schema_version: 1, runs: .}' \
    "$run_root"/{quick-xml,time,humantime}/replay-report.json > "$run_root/replay-report.json"
printf 'Combined report: %s/replay-report.json\n' "$run_root"
