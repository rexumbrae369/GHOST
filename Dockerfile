# syntax=docker/dockerfile:1.7

# Build stage. 1.88 is the workspace MSRV (see rust-toolchain.toml).
FROM rust:1.100-bookworm AS build
WORKDIR /src
ENV CARGO_TERM_COLOR=never
COPY Cargo.toml Cargo.lock rust-toolchain.toml clippy.toml rustfmt.toml ./
COPY crates crates
COPY proto proto
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p ghost-cli -p ghost-sandbox \
    && install -D -m 0755 target/release/ghost /out/ghost \
    && install -D -m 0755 target/release/ghost-sandbox-exec /out/ghost-sandbox-exec \
    && install -D -m 0755 target/release/ghost-sandbox-probe /out/ghost-sandbox-probe \
    && mkdir -p /rootfs/var/lib/ghost /rootfs/run/ghost

# Runtime stage. distroless/cc carries glibc and libgcc, nothing else: no shell, no package manager.
FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /out/ghost /usr/local/bin/ghost
COPY --from=build /out/ghost-sandbox-exec /usr/local/bin/ghost-sandbox-exec
# `ghost doctor` runs this under the sandbox to prove the escapes are blocked on the host's kernel.
COPY --from=build /out/ghost-sandbox-probe /usr/local/bin/ghost-sandbox-probe
# Empty mount points owned by 65532, so a fresh named volume inherits that owner on first use.
COPY --from=build --chown=65532:65532 /rootfs/ /
LABEL org.opencontainers.image.title="ghost" \
      org.opencontainers.image.source="https://github.com/ghost-tools/ghost" \
      org.opencontainers.image.licenses="Apache-2.0"

# 65532 is the `nonroot` user. State lives under /var/lib/ghost and the socket under /run/ghost;
# mount both as volumes when the root filesystem is read-only.
ENV GHOST_HOME=/var/lib/ghost
USER 65532:65532
EXPOSE 9464
ENTRYPOINT ["/usr/local/bin/ghost"]
CMD ["serve", "--socket", "/run/ghost/ghost.sock", "--metrics-addr", "0.0.0.0:9464"]
