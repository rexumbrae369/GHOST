set shell := ["bash", "-cu"]

dev:
    make dev
test:
    make test
test-e2e:
    make test-e2e
lint:
    make lint
bench:
    make bench
audit:
    make audit
sbom:
    make sbom
release version:
    VERSION={{version}} make release
docs:
    make docs
