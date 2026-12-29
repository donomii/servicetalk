.PHONY: setup demo cluster test test-rust test-rust-server test-rust-acceptance
CARGO ?= cargo
RUST_ACCEPTANCE_TARGET ?= smalltalk-rs/target
setup:
	./scripts/setup

demo:
	./scripts/demo

cluster:
	./scripts/cluster

test:
	python3 tests/verify-history.py
	python3 tests/integration.py
	python3 tests/cluster.py
	python3 tests/inventory.py
	python3 tests/orders.py
	python3 tests/persistence.py
	python3 tests/admission.py
	python3 tests/queue_deadlines.py
	python3 tests/inspection.py
	python3 tests/diagnostics.py

test-rust:
	$(CARGO) test --offline --locked --manifest-path smalltalk-rs/Cargo.toml
	python3 tests/rust_lex.py
	python3 tests/rust_parse.py
	python3 tests/rust_exec.py
	python3 tests/rust_json.py
	python3 tests/rust_http.py
	python3 tests/rust_dispatch.py
	python3 tests/rust_processes.py
	python3 tests/rust_files.py
	python3 tests/rust_config.py

test-rust-server:
	$(CARGO) build --offline --locked --manifest-path smalltalk-rs/Cargo.toml
	python3 tests/rust_server.py
	python3 tests/rust_persistence.py
	python3 tests/rust_cluster.py
	ST_BACKEND=rust python3 tests/integration.py
	ST_BACKEND=rust python3 tests/cluster.py
	ST_BACKEND=rust python3 tests/inventory.py
	ST_BACKEND=rust python3 tests/orders.py
	ST_BACKEND=rust python3 tests/persistence.py
	ST_BACKEND=rust python3 tests/admission.py
	ST_BACKEND=rust python3 tests/queue_deadlines.py
	ST_BACKEND=rust python3 tests/inspection.py
	ST_BACKEND=rust python3 tests/diagnostics.py

test-rust-acceptance:
	$(CARGO) build --release --offline --locked --manifest-path smalltalk-rs/Cargo.toml --target-dir "$(RUST_ACCEPTANCE_TARGET)"
	ST_NATIVE_BINARY="$(abspath $(RUST_ACCEPTANCE_TARGET))/release/smalltalk-rs" python3 tests/rust_acceptance.py
