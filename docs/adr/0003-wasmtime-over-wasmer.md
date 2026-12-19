# ADR 0003: Wasmtime over Wasmer

Status: accepted, 2025-11-08.

WASM tools use wasmtime and WIT. Filesystem and network capabilities are absent unless policy grants them.

We rejected Wasmer because the component-model path and embedding requirements align more closely with wasmtime's maintained interfaces and Rust integration. This decision does not claim WASM eliminates tool risk. Host functions are still capability boundaries, memory limits remain necessary, and fuel limits are set per invocation. Native tools remain available for cases that cannot use a WIT ABI.
