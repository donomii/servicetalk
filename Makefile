.PHONY: setup demo cluster test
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
