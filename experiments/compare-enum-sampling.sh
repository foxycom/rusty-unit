#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 || -z "$1" ]]; then
    printf 'Usage: make compare-enum-sampling CRATES_DIR=/path/to/unpacked-releases\n' >&2
    exit 2
fi

repo=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd -P)
target="$repo/compiler/driver/target"
version=0.3.55
source=$(cd "$1" && pwd -P)/time-$version
checks="$repo/experiments/time-enum-method-checks.json"
if [[ ! -f "$source/Cargo.lock" ]]; then
    printf 'Expected the unpacked time release with its lockfile at %s\n' "$source" >&2
    exit 2
fi
if ! command -v jq >/dev/null; then
    printf 'The enum sampling comparison requires jq.\n' >&2
    exit 2
fi

run_root=$(mktemp -d "$target/enum-sampling-comparison.XXXXXX")
printf 'Run directory: %s\n' "$run_root"
expected_checks=$(jq '[.[][]] | length' "$checks")
reports=()

while read -r seed budget; do
    pair="$run_root/$seed-$budget"
    mkdir "$pair"
    for policy in random distinct; do
        output="$pair/$policy"
        printf 'Seed %s, budget %s, %s: ' "$seed" "$budget" "$policy"
        "$target/debug/rusty-unit" search --crate "$source" --output "$output" \
            --seed "$seed" --samples "$budget" --algorithm dynamosa \
            --enum-sampling "$policy" --enum-method-checks "$checks"
        jq -e --arg version "$version" \
            'any(.packages[]; .name == "time" and .version == $version)' \
            "$output/metadata.stdout" > /dev/null
        cmp "$source/Cargo.lock" "$output/crate/Cargo.lock"

        jq -en --arg policy "$policy" --argjson seed "$seed" --argjson budget "$budget" \
            --argjson expected_checks "$expected_checks" \
            --slurpfile summary "$output/summary.json" \
            --slurpfile coverage "$output/coverage-by-function.json" \
            --slurpfile verified "$output/archive-import.json" --slurpfile mir "$output/mir.json" '
          $summary[0] as $run | $coverage[0] as $measured | $verified[0] as $archive |
          ($run.archive | map(select(.expected_u8 != null or .expected_variant != null)
             | {function, arguments, expected_u8, expected_variant})) as $checks |
          if $run.algorithm != "dynamosa" or $run.seed != $seed or $measured.enum_sampling != $policy
             or ($run.candidates | length) != $budget or $run.passed != $budget
             or ($checks | length) != $expected_checks
             or ([$archive.modules[].behavior_checks[]] | sort) !=
                ([$run.archive[] | select(.expected_u8 != null or .expected_variant != null) | .id] | sort)
             or ([$archive.modules[] | (.behavior_checks + .coverage_only)[]] | sort) !=
                ([$run.archive[].id] | sort)
             or ([$measured.functions[].covered_blocks] | add) != $run.covered_blocks
             or ([$measured.functions[].total_blocks] | add) != $run.total_blocks
          then error("inconsistent enum comparison results") else . end |
          ($mir[0].enum_targets + $mir[0].enum_method_targets) as $enums |
          ($run.candidates | group_by(.function) |
             map({key: .[0].function, value: .}) | from_entries) as $by_target |
          {toolchain: $archive.toolchain, covered_blocks: $run.covered_blocks,
           total_blocks: $run.total_blocks, replayed: ($run.archive | length), checks: $checks,
           functions: ($measured.functions | to_entries | map(
             .key as $name |
             ([$enums[$name].parameters // [] | to_entries[] |
                select(.value | type == "object" and has("unit_enum"))][0]) as $enum |
             .value += {visits: ($by_target[$name] | length)} |
             if $enum == null then . else
               .value += {total_variants: ($enum.value.unit_enum.variants | length),
                          distinct_variants: ([$by_target[$name][]? | .arguments[$enum.key]] | unique | length)}
             end) | from_entries)}
        ' > "$pair/$policy.json"
    done
    jq -en --argjson seed "$seed" --argjson budget "$budget" \
        --slurpfile random "$pair/random.json" --slurpfile distinct "$pair/distinct.json" '
      $random[0] as $a | $distinct[0] as $b |
      def denominators: .functions | map_values({total_blocks, visits, total_variants});
      if $a.toolchain != $b.toolchain or $a.checks != $b.checks or
         ($a | denominators) != ($b | denominators)
      then error("enum comparison requires identical checks, targets and per-target budgets") else
        {seed: $seed, budget: $budget, toolchain: $a.toolchain, explicit_checks: $a.checks,
         random: ($a | del(.checks, .toolchain)), distinct: ($b | del(.checks, .toolchain))}
      end
    ' > "$pair/comparison.json"
    reports+=("$pair/comparison.json")
done <<'PAIRS'
42 48
7 48
42 96
PAIRS

jq -s --arg version "$version" \
    '{schema_version: 1, crate: "time", version: $version, algorithm: "dynamosa", comparisons: .}' \
    "${reports[@]}" > "$run_root/comparison.json"
printf 'Comparison report: %s/comparison.json\n' "$run_root"
