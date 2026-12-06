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
for release in quick-xml-0.42.0 time-0.3.55 humantime-2.4.0 gamie-0.14.0; do
    if [[ ! -f "$crates_dir/$release/Cargo.lock" ]]; then
        printf 'Expected the unpacked release with its lockfile at %s\n' "$crates_dir/$release" >&2
        exit 2
    fi
done

run_root=$(mktemp -d "$target/real-crates.XXXXXX")
printf 'Run directory: %s\n' "$run_root"

run() {
    local name=$1 version=$2 samples=$3 expected_checks=$4
    shift 4
    run_release "$crates_dir/$name-$version" "$name" "$name" "$version" "$samples" "$expected_checks" "$@"
}

run_release() {
    local source=$1 label=$2 name=$3 version=$4 samples=$5 expected_checks=$6
    shift 6
    local output="$run_root/$label"

    printf '%s %s: ' "$name" "$version"
    "$target/debug/rusty-unit" search --crate "$source" --output "$output" \
        --seed 42 --samples "$samples" --algorithm dynamosa "$@"
    jq -e --arg name "$name" --arg version "$version" \
        'any(.packages[]; .name == $name and .version == $version)' \
        "$output/metadata.stdout" > /dev/null
    cmp "$source/Cargo.lock" "$output/crate/Cargo.lock"

    # The import manifest is emitted only after the archive passed replay.
    jq -en --arg package "$name" --arg version "$version" --argjson budget "$samples" \
        --arg label "$label" --argjson expected_checks "$expected_checks" \
        --slurpfile summary "$output/summary.json" --slurpfile verified "$output/archive-import.json" \
        --slurpfile coverage "$output/coverage-by-function.json" '
      $summary[0] as $run | $verified[0] as $archive | $coverage[0] as $measured |
      ([$archive.modules[].behavior_checks[]] | length) as $checks |
      select(($run.candidates | length) == $budget and $run.passed == $budget and
             ($run.archive | length) > 0 and $checks == $expected_checks and
             ([$measured.functions[].covered_blocks] | add) == $run.covered_blocks and
             ([$measured.functions[].total_blocks] | add) == $run.total_blocks and
             ([$archive.modules[] | (.behavior_checks + .coverage_only)[]] | sort)
                 == ([$run.archive[].id] | sort)) |
      {run: $label, package: $package, version: $version, toolchain: $archive.toolchain,
       algorithm: $run.algorithm, enum_sampling: $measured.enum_sampling, seed: $run.seed,
       budget: $budget, exercised_targets: ([$run.candidates[].function] | unique),
       covered_blocks: $run.covered_blocks, total_blocks: $run.total_blocks,
       coverage_by_function: $measured.functions,
       replayed: ($run.archive | length),
       behavior_checks: $checks}
    ' > "$output/replay-report.json"
}

verify_import() (
    local label=$1 original=$2 report=$3
    local archive="$run_root/$label" scratch workspace
    local destination argument
    local replay=()
    scratch=$(mktemp -d "${TMPDIR:-/tmp}/rusty-unit-import.XXXXXX")
    trap 'rm -rf -- "$scratch"' EXIT
    workspace="$scratch/workspace"
    cp -R "$original" "$workspace"
    workspace=$(cd "$workspace" && pwd -P)
    "$target/debug/rusty-unit" import-preview --archive "$archive" --crate "$workspace" > "$scratch/preview.json"
    jq -e '(.modules | length > 0) and all(.modules[]; .existing_test_module == false)' \
        "$scratch/preview.json" > /dev/null
    if [[ "$label" == gamie-sequences || "$label" == gamie-turn-cycle ]]; then
        jq -e --arg member "$workspace/gamie/" '
          (.replay | index(["--package", "gamie"]) != null and index(["--features", "tictactoe"]) != null)
          and all(.modules[]; .destination | startswith($member))
        ' "$scratch/preview.json" > /dev/null
    fi
    "$target/debug/rusty-unit" import-patch --archive "$archive" --crate "$workspace" > "$archive/import.patch"
    git -C "$workspace" apply --check "$archive/import.patch"
    git -C "$workspace" apply "$archive/import.patch"
    jq -j '.modules[] | .destination, "\u0000"' \
        "$scratch/preview.json" > "$scratch/mappings"
    while IFS= read -r -d '' destination; do
        cmp "$destination" "$archive/crate/${destination#"$workspace/"}"
    done < "$scratch/mappings"
    jq -j '.replay[] | ., "\u0000"' "$scratch/preview.json" > "$scratch/replay"
    while IFS= read -r -d '' argument; do
        replay+=("$argument")
    done < "$scratch/replay"
    if ! (
        cd "$workspace"
        RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= CARGO_TARGET_DIR="$scratch/target" "${replay[@]}"
    ) > "$archive/import-replay.stdout" 2> "$archive/import-replay.stderr"; then
        printf 'Imported tests failed; inspect %s/import-replay.stderr and .stdout\n' "$archive" >&2
        return 1
    fi
    awk '/^test .*rusty_tests::case_[0-9]+ \.\.\. ok$/ {
        sub(/^.*rusty_tests::case_/, ""); sub(/ .*/, ""); print
    }' "$archive/import-replay.stdout" | sort -n > "$scratch/replayed"
    jq -r '.archive[].id' "$archive/summary.json" | sort -n > "$scratch/expected"
    cmp "$scratch/expected" "$scratch/replayed"
    cmp "$original/Cargo.lock" "$workspace/Cargo.lock"
    jq '{package, version, replayed}' "$archive/replay-report.json" > "$run_root/$report"
)

run quick-xml 0.42.0 48 4 --parser-corpus "$repo/experiments/quick-xml-expectations.json"
run time 0.3.55 48 6 --enum-method-checks "$repo/experiments/time-enum-method-checks.json"
run humantime 2.4.0 96 0 --parser-corpus "$repo/experiments/humantime-corpus.json"
run gamie 0.14.0 2 2 --features tictactoe --repeated-move-checks "$repo/experiments/gamie-repeated-move-checks.json"

gamie_workspace="$run_root/gamie-workspace"
mkdir "$gamie_workspace"
cp -R "$crates_dir/gamie-0.14.0" "$gamie_workspace/gamie"
cp "$crates_dir/gamie-0.14.0/Cargo.lock" "$gamie_workspace/Cargo.lock"
printf '[workspace]\nmembers = ["gamie"]\nresolver = "3"\n' > "$gamie_workspace/Cargo.toml"
run_release "$gamie_workspace" gamie-sequences gamie 0.14.0 9 9 --package gamie \
    --features tictactoe --board-sequences "$repo/experiments/gamie-board-sequences.json"
turn_cycle="$repo/experiments/gamie-turn-cycle.json"
run_release "$gamie_workspace" gamie-turn-cycle gamie 0.14.0 9 9 --package gamie \
    --features tictactoe --board-sequences "$turn_cycle"

jq '.expect.turn_cycle.next_after_two = "second"' "$turn_cycle" > "$run_root/wrong-turn.json"
if "$target/debug/rusty-unit" search --crate "$gamie_workspace" --output "$run_root/wrong-turn" \
    --package gamie --features tictactoe --seed 42 --samples 1 --algorithm dynamosa \
    --board-sequences "$run_root/wrong-turn.json" 2> "$run_root/wrong-turn.stderr"; then
    printf 'An incorrect turn expectation unexpectedly passed.\n' >&2
    exit 1
fi
jq -e '.cases[0].outcome == "failed"' "$run_root/wrong-turn/evaluations.json" > /dev/null
test ! -e "$run_root/wrong-turn/archive-import.json"

verify_import quick-xml "$crates_dir/quick-xml-0.42.0" import-replay.json
verify_import gamie-sequences "$gamie_workspace" workspace-import-replay.json
verify_import gamie-turn-cycle "$gamie_workspace" turn-cycle-import-replay.json
jq -s --slurpfile imported "$run_root/import-replay.json" \
    --slurpfile workspace_imported "$run_root/workspace-import-replay.json" \
    --slurpfile turn_cycle_imported "$run_root/turn-cycle-import-replay.json" \
    '{schema_version: 2, runs: ., import_replay: $imported[0], workspace_import_replay: $workspace_imported[0], turn_cycle_import_replay: $turn_cycle_imported[0], wrong_turn_rejected: true}' \
    "$run_root"/{quick-xml,time,humantime,gamie,gamie-sequences,gamie-turn-cycle}/replay-report.json > "$run_root/replay-report.json"
printf 'Combined report: %s/replay-report.json\n' "$run_root"
