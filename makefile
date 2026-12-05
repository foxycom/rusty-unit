SHELL:=/bin/bash

build:
	cargo build --locked --workspace

.PHONY: build engine driver test-driver test-core analyze-example feedback-example distance-example search-example struct-example method-example borrow-example generic-example generic-struct-example generic-method-example mutation-example seeding-example callable-seeding-example crossover-example selection-example dynamosa-example real-crates compare-enum-sampling

engine: driver
	cargo build --locked -p rusty-unit-engine

real-crates: engine
	bash experiments/real-crates.sh "$(CRATES_DIR)"

compare-enum-sampling: export CARGO_NET_OFFLINE = true
compare-enum-sampling: engine
	bash experiments/compare-enum-sampling.sh "$(CRATES_DIR)"

search-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/search-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/toy --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

mutation-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/mutation-example.XXXXXX") && \
	for algorithm in random-search scalar-mutation structural-mutation; do \
		printf '%s (seed 42, 64 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/toy --output "$$run_root/$$algorithm" --seed 42 --samples 64 || exit $$?; \
	done && \
	printf 'Summaries: %s/{random-search,scalar-mutation,structural-mutation}/summary.json\n' "$$run_root"

seeding-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/seeding-example.XXXXXX") && \
	for algorithm in random-search constant-seeding; do \
		printf '%s (seed 42, 12 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/constant-seeding --output "$$run_root/$$algorithm" --seed 42 --samples 12 || exit $$?; \
	done && \
	printf 'Summaries: %s/{random-search,constant-seeding}/summary.json\n' "$$run_root"

callable-seeding-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/callable-seeding-example.XXXXXX") && \
	for algorithm in random-search constant-seeding callable-seeding; do \
		printf '%s (seed 42, 12 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/callable-seeding --output "$$run_root/$$algorithm" --seed 42 --samples 12 || exit $$?; \
	done && \
	printf 'Summaries: %s/{random-search,constant-seeding,callable-seeding}/summary.json\n' "$$run_root"

crossover-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/crossover-example.XXXXXX") && \
	for algorithm in constant-seeding crossover; do \
		printf '%s (seed 42, 24 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/crossover --output "$$run_root/$$algorithm" --seed 42 --samples 24 || exit $$?; \
	done && \
	printf 'Summaries: %s/{constant-seeding,crossover}/summary.json\n' "$$run_root"

selection-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/selection-example.XXXXXX") && \
	for algorithm in constant-seeding fixed-target-selection; do \
		printf '%s (seed 42, 32 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/fixed-target-selection --output "$$run_root/$$algorithm" --seed 42 --samples 32 || exit $$?; \
	done && \
	printf 'Summaries: %s/{constant-seeding,fixed-target-selection}/summary.json\n' "$$run_root"

dynamosa-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/dynamosa-example.XXXXXX") && \
	for algorithm in constant-seeding fixed-target-selection dynamosa; do \
		printf '%s (seed 42, 32 candidates): ' "$$algorithm"; \
		./compiler/driver/target/debug/rusty-unit search --algorithm "$$algorithm" \
			--crate crates/engine/examples/fixed-target-selection --output "$$run_root/$$algorithm" --seed 42 --samples 32 || exit $$?; \
	done && \
	printf 'Summaries: %s/{constant-seeding,fixed-target-selection,dynamosa}/summary.json\n' "$$run_root"

driver:
	cargo build --locked -p rusty-unit-driver

struct-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/struct-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/structs --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

method-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/method-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/methods --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

borrow-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/borrow-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/borrows --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

generic-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/generic-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/generics --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

generic-struct-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/generic-struct-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/generic-structs --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

generic-method-example: engine
	@run_root=$$(mktemp -d "$(CURDIR)/compiler/driver/target/generic-method-example.XXXXXX") && \
	./compiler/driver/target/debug/rusty-unit search \
		--crate crates/engine/examples/generic-methods --output "$$run_root/result" --seed 42 --samples 64 && \
	printf 'Result: %s\n' "$$run_root/result/summary.json"

test-driver: driver
	cargo test --locked --workspace

test-core:
	cargo test --locked -p rusty-unit-core

analyze-example: driver
	RU_CRATE_NAME=hir_fixture \
	RU_HIR_OUTPUT="$(CURDIR)/compiler/driver/target/hir-example.json" \
	RU_HIR_REPORT="$(CURDIR)/compiler/driver/target/hir-example.txt" \
	RU_MIR_OUTPUT="$(CURDIR)/compiler/driver/target/mir-example.json" \
	./compiler/driver/target/debug/rusty-unit-driver \
		--crate-name=hir_fixture --crate-type=lib --edition=2024 --emit=metadata \
		--out-dir compiler/driver/target compiler/driver/tests/fixtures/hir/src/lib.rs

feedback-example: driver
	cargo test --locked -p rusty-unit-driver --test smoke generated_smoke_tests_receive_real_mir_coverage_feedback -- --nocapture

distance-example: driver
	cargo test --locked -p rusty-unit-driver --test smoke branch_distances_and_fitness_follow_actual_instrumented_execution -- --nocapture
