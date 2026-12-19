.DEFAULT_GOAL := help

.PHONY: help dev test test-e2e lint bench audit sbom release docs
help:
	@grep -E '^[a-z-]+:' $(MAKEFILE_LIST)
dev:
	docker compose up --build
test:
	cargo test --workspace
	go test -race ./services/ghost-gateway/... ./services/ghost-providers/... ./services/ghost-admin/... ./services/ghost-operator/...
test-e2e:
	go test -race ./services/ghost-gateway/...
lint:
	cargo fmt --check
	cargo clippy --workspace --all-targets -- -D warnings
	golangci-lint run
	buf lint
bench:
	cargo bench
	go test -bench=. -benchmem ./services/ghost-gateway/bench
audit:
	cargo deny check
	cargo audit
	govulncheck ./...
	safety check
sbom:
	syft dir:. -o spdx-json=sbom.spdx.json
release:
	@test -n "$(VERSION)" || (echo "VERSION is required" && exit 2)
	git tag "v$(VERSION)"
docs:
	@echo "Documentation is maintained in Markdown under docs/."
