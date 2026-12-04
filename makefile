SHELL:=/bin/bash

bin/analysis :
	@export RUSTFLAGS="-A dead_code -A unused_variables -A unused_imports -A unused_mut" && \
	cd compiler && \
	cargo build \
	--release \
	--bin analysis  \
	--features "analysis instrumentation file_writer" && \
	cd .. && \
	mkdir -p ./bin && \
	mv -v ./compiler/target/release/analysis ./bin/analysis

bin/instrumentation :
	@export RUSTFLAGS="-A dead_code -A unused_variables -A unused_imports -A unused_mut" && \
	cd compiler && \
	cargo build \
	--release \
	--bin instrumentation  \
	--features "instrumentation" && \
	cd .. && \
	mkdir -p ./bin && \
	mv -v ./compiler/target/release/instrumentation ./bin/instrumentation

bin/rusty-unit.jar :
	pushd rusty-unit && \
	gradle shadowJar && \
	popd && \
	mv -v ./rusty-unit/build/libs/rusty-unit.jar ./bin/rusty-unit.jar

build : bin/analysis bin/instrumentation bin/rusty-unit.jar

.PHONY: driver test-driver test-core analyze-example feedback-example distance-example

driver:
	cargo build --locked -p rusty-unit-driver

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
