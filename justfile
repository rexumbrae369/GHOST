# GHOST task runner. `just` is the only entry point; there is no Makefile.
# Run `just` with no arguments to list recipes.

set shell := ["bash", "-euo", "pipefail", "-c"]

dev_home := justfile_directory() / ".dev"
go_ready := `test -f go.work && echo yes || echo no`

default:
    @just --list

# Boot the data plane (and the gateway, once go.work exists) against the mock provider.
dev:
    cargo build --workspace
    GHOST_HOME={{dev_home}} target/debug/ghost init
    @echo "core socket : {{dev_home}}/run/ghost.sock"
    @echo "metrics     : http://127.0.0.1:9464/metrics"
    @if [ "{{go_ready}}" = yes ]; then \
        (cd services/ghost-gateway && go run ./cmd/ghost-gateway --socket {{dev_home}}/run/ghost.sock --listen 127.0.0.1:8080) & \
        echo "gateway     : http://127.0.0.1:8080"; \
    else \
        echo "gateway     : not started, no go.work in this checkout (tracking issue #231)"; \
    fi
    GHOST_HOME={{dev_home}} target/debug/ghost serve --provider mock

# Rust unit, property, snapshot and integration tests, then Go tests when the Go workspace exists.
test:
    cargo build --workspace
    cargo nextest run --workspace
    @if [ "{{go_ready}}" = yes ]; then go test -race ./...; else echo "skipping Go tests: no go.work (#231)"; fi

# The proto/ directory is the source of truth; ghost-ipc carries a copy so it builds from crates.io.
proto-sync:
    rm -rf crates/ghost-ipc/proto/ghost && cp -r proto/ghost crates/ghost-ipc/proto/ghost

proto-check:
    diff -r proto/ghost crates/ghost-ipc/proto/ghost || { echo "run 'just proto-sync'"; exit 1; }

# Boots `ghost serve` and drives it over the Unix socket. The Go e2e suite lives in tests/e2e.
test-e2e:
    cargo build --workspace
    cargo test -p ghost-cli --test cli
    @if [ "{{go_ready}}" = yes ]; then (cd tests/e2e && go test -race -count=1 ./...); else echo "skipping Go e2e: no go.work (#231)"; fi

fmt:
    cargo fmt --all

lint: proto-check
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo clippy -p ghost-observability --features otlp --all-targets -- -D warnings
    cargo clippy -p ghost-sandbox --no-default-features --all-targets -- -D warnings
    @if [ "{{go_ready}}" = yes ]; then golangci-lint run ./...; else echo "skipping golangci-lint: no go.work (#231)"; fi
    @if command -v buf >/dev/null; then buf lint && buf breaking --against '.git#branch=main'; else echo "skipping buf: not installed"; fi

# Criterion for Rust, `go test -bench` for Go. Results land in target/criterion.
bench:
    cargo bench --workspace
    @if [ "{{go_ready}}" = yes ]; then go test -run '^$' -bench . -benchmem -count 10 ./... | tee target/go-bench.txt; else echo "skipping Go benches: no go.work (#231)"; fi

# Advisories, licenses, bans, and secret scanning.
audit:
    cargo deny check
    @if command -v cargo-audit >/dev/null; then cargo audit; else echo "skipping cargo-audit: not installed"; fi
    @if [ "{{go_ready}}" = yes ]; then govulncheck ./...; fi
    @if command -v gitleaks >/dev/null; then gitleaks detect --no-banner; else echo "skipping gitleaks: not installed"; fi

# Fuzz one target for 60 seconds. Stable toolchain; RUSTC_BOOTSTRAP is what lets cargo-fuzz pass sanitizer flags.
fuzz target="planner_json" crate="ghost-core":
    cd crates/{{crate}}/fuzz && RUSTC_BOOTSTRAP=1 cargo fuzz run {{target}} -- -max_total_time=60

# Software bill of materials for the release binary, SPDX JSON.
sbom:
    mkdir -p target/sbom
    syft dir:. -o spdx-json=target/sbom/ghost.spdx.json

# Kubernetes manifests, rendered and schema-checked.
k8s:
    helm lint deploy/helm/ghost
    helm template ghost deploy/helm/ghost | kubeconform -strict -summary -ignore-missing-schemas
    kubectl kustomize deploy/k8s/overlays/dev | kubeconform -strict -summary -ignore-missing-schemas

# Tags and pushes vX.Y.Z; the release workflow builds, signs and attests.
release version: proto-check
    @[[ "{{version}}" =~ ^v[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version must look like v0.4.2"; exit 2; }
    @test -z "$(git status --porcelain)" || { echo "working tree is dirty"; exit 1; }
    @grep -q "^## \[{{trim_start_match(version, "v")}}\]" CHANGELOG.md || { echo "CHANGELOG.md has no entry for {{version}}"; exit 1; }
    git tag -s {{version}} -m "ghost {{version}}"
    git push origin {{version}}

# Check the Markdown docs for forbidden phrases and dead relative links.
docs:
    python3 scripts/check-docs.py
