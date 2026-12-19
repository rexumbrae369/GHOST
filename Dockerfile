FROM rust:1.78-bookworm AS rust-build
WORKDIR /src
COPY Cargo.toml ./
COPY crates ./crates
RUN cargo build --release -p ghost-cli

FROM golang:1.22.4-bookworm AS go-build
WORKDIR /src
COPY go.work ./
COPY services ./services
RUN go build -trimpath -ldflags='-s -w' -o /out/ghost-gateway ./services/ghost-gateway/cmd/ghost-gateway

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=rust-build /src/target/release/ghost-cli /usr/local/bin/ghost
COPY --from=go-build /out/ghost-gateway /usr/local/bin/ghost-gateway
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/ghost-gateway"]
