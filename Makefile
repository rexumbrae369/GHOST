.PHONY: build test dev clean

build:
	cargo build --workspace
	mkdir -p bin
	cd services/ghost-gateway && go build -o ../../bin/ghost-gateway .

test:
	cargo test --workspace
	cd services/ghost-gateway && go test -race ./...

dev: build
	PATH="$(CURDIR)/bin:$$PATH" GHOST_CORE_BIN="$(CURDIR)/target/debug/ghost" GHOST_WORKSPACE="$(CURDIR)/workspace" target/debug/ghost serve

clean:
	cargo clean
	rm -rf bin
