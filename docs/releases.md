# Release packaging

The Rust CLI and Go services have separate archive configurations. `dist-workspace.toml` describes the CLI targets and installers. `.goreleaser.yaml` describes the gateway and admin archives.

## Local packaging

Install cargo-dist 0.28.0 and GoReleaser 2, then run the following from the repository root.

```sh
cargo dist plan
goreleaser check
goreleaser release --snapshot --clean --skip=publish
```

The snapshot command writes generated archives to `dist/`. Use a clean checkout because `--clean` removes existing output in that directory. The snapshot doesn't publish packages.

## Release notes

Update `CHANGELOG.md` with the version, release date, changes, and verification evidence. Confirm the target list and archive contents before publication. The package names and Homebrew tap are proposed distribution destinations until their ownership and publication are confirmed.

Release signing, provenance, and attestation require separate verification. Packaging configuration alone doesn't establish release acceptance.
