.PHONY: setup demo test
setup:
	./scripts/setup

demo:
	./scripts/demo

test:
	python3 tests/verify-history.py
	python3 tests/integration.py
