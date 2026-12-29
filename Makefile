.PHONY: build bridge test

build: bridge
	blood build --release -o bx

bridge:
	cargo build --manifest-path bridge/Cargo.toml --release --locked --target-dir bridge/target
	install -Dm644 bridge/target/release/libbx_bridge.a native/libbx_bridge.a

test: build
	cargo test --manifest-path bridge/Cargo.toml --release --locked --target-dir bridge/target
	blood check
	blood lint
	blood test
	python3 tests/integration.py
