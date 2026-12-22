//! wasmtime host for WASM tools.
//!
//! The WIT world (`wit/ghost-tool.wit`) has no imports, and the linker here is empty, so a
//! component that imports anything (wasi:filesystem, wasi:sockets, wasi:clocks) fails to
//! instantiate. Fuel bounds CPU, the epoch deadline bounds wall clock, `StoreLimits`
//! bounds memory and table growth.

use std::sync::Arc;
use std::time::Duration;

use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder, Trap};

#[derive(Debug, thiserror::Error)]
pub enum WasmError {
    #[error("component failed to compile: {0}")]
    Compile(String),
    #[error("component imports {0}; WASM tools get no host capabilities")]
    ForbiddenImport(String),
    #[error("component failed to instantiate: {0}")]
    Instantiate(String),
    #[error("component doesn't export `run: func(string) -> result<string, string>`: {0}")]
    BadExport(String),
    #[error("tool ran out of fuel")]
    OutOfFuel,
    #[error("tool exceeded the {0:?} deadline")]
    Deadline(Duration),
    #[error("tool exceeded its memory limit")]
    Memory,
    #[error("tool trapped: {0}")]
    Trap(String),
    #[error("input is {size} bytes, limit is {limit}")]
    InputTooLarge { size: usize, limit: usize },
    #[error("output is {size} bytes, limit is {limit}")]
    OutputTooLarge { size: usize, limit: usize },
    #[error("tool returned an error: {0}")]
    Tool(String),
    #[error("internal: {0}")]
    Internal(String),
}

#[derive(Debug, Clone, Copy)]
pub struct WasmLimits {
    pub fuel: u64,
    pub memory_bytes: usize,
    pub deadline: Duration,
    pub max_input_bytes: usize,
    pub max_output_bytes: usize,
}

impl Default for WasmLimits {
    fn default() -> Self {
        Self {
            fuel: 500_000_000,
            memory_bytes: 64 << 20,
            deadline: Duration::from_secs(5),
            max_input_bytes: 1 << 20,
            max_output_bytes: 1 << 20,
        }
    }
}

struct HostState {
    limits: StoreLimits,
    memory_denied: bool,
}

impl wasmtime::ResourceLimiter for HostState {
    fn memory_growing(&mut self, current: usize, desired: usize, max: Option<usize>) -> anyhow_free::Result<bool> {
        let ok = self.limits.memory_growing(current, desired, max)?;
        if !ok {
            self.memory_denied = true;
        }
        Ok(ok)
    }
    fn table_growing(&mut self, current: usize, desired: usize, max: Option<usize>) -> anyhow_free::Result<bool> {
        self.limits.table_growing(current, desired, max)
    }
}

// wasmtime re-exports its error type; this alias keeps the signature readable.
mod anyhow_free {
    pub use wasmtime::Result;
}

/// Shared engine. Compiling components is the expensive part; reuse one `WasmHost`.
#[derive(Clone)]
pub struct WasmHost {
    engine: Engine,
    limits: WasmLimits,
}

impl std::fmt::Debug for WasmHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmHost").field("limits", &self.limits).finish_non_exhaustive()
    }
}

/// A compiled, import-free component.
#[derive(Clone)]
pub struct WasmModule {
    component: Component,
}

impl std::fmt::Debug for WasmModule {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmModule").finish_non_exhaustive()
    }
}

impl WasmHost {
    pub fn new(limits: WasmLimits) -> Result<Arc<Self>, WasmError> {
        let mut cfg = Config::new();
        cfg.wasm_component_model(true);
        cfg.consume_fuel(true);
        cfg.epoch_interruption(true);
        let engine = Engine::new(&cfg).map_err(|e| WasmError::Internal(e.to_string()))?;

        // One ticker per host: bumps the epoch every 10 ms so deadlines are enforced
        // without a thread per call. It exits when the engine is dropped.
        let weak = engine.weak();
        std::thread::Builder::new()
            .name("ghost-wasm-epoch".into())
            .spawn(move || {
                while let Some(e) = weak.upgrade() {
                    e.increment_epoch();
                    drop(e);
                    std::thread::sleep(TICK);
                }
            })
            .map_err(|e| WasmError::Internal(e.to_string()))?;

        Ok(Arc::new(Self { engine, limits }))
    }

    /// Compiles a component from binary or (in builds with the `wat` feature) text.
    pub fn compile(&self, bytes: &[u8]) -> Result<WasmModule, WasmError> {
        let component = Component::new(&self.engine, bytes).map_err(|e| WasmError::Compile(format!("{e:#}")))?;
        Ok(WasmModule { component })
    }

    /// Runs `run(input)` once, in a fresh store.
    pub fn run(&self, module: &WasmModule, input: &str) -> Result<String, WasmError> {
        if input.len() > self.limits.max_input_bytes {
            return Err(WasmError::InputTooLarge { size: input.len(), limit: self.limits.max_input_bytes });
        }
        let state = HostState {
            limits: StoreLimitsBuilder::new()
                .memory_size(self.limits.memory_bytes)
                .table_elements(100_000)
                .instances(4)
                .memories(4)
                .tables(8)
                .build(),
            memory_denied: false,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| s);
        store.set_fuel(self.limits.fuel).map_err(|e| WasmError::Internal(e.to_string()))?;
        let ticks = (self.limits.deadline.as_millis() / TICK.as_millis()).max(1);
        store.set_epoch_deadline(u64::try_from(ticks).unwrap_or(u64::MAX));
        store.epoch_deadline_trap();

        // Empty linker: any import in the component is a link error.
        let linker: Linker<HostState> = Linker::new(&self.engine);
        let instance = linker.instantiate(&mut store, &module.component).map_err(|e| {
            let msg = format!("{e:#}");
            if msg.contains("matching implementation was not found") || msg.contains("unknown import") {
                WasmError::ForbiddenImport(msg)
            } else {
                self.classify(&store, &e).unwrap_or(WasmError::Instantiate(msg))
            }
        })?;

        let run = instance
            .get_typed_func::<(String,), (Result<String, String>,)>(&mut store, "run")
            .map_err(|e| WasmError::BadExport(format!("{e:#}")))?;

        let out = run
            .call(&mut store, (input.to_owned(),))
            .map_err(|e| self.classify(&store, &e).unwrap_or_else(|| WasmError::Trap(format!("{e:#}"))))?;
        match out.0 {
            Ok(s) if s.len() > self.limits.max_output_bytes => {
                Err(WasmError::OutputTooLarge { size: s.len(), limit: self.limits.max_output_bytes })
            }
            Ok(s) => Ok(s),
            Err(e) => Err(WasmError::Tool(e)),
        }
    }

    fn classify(&self, store: &Store<HostState>, e: &wasmtime::Error) -> Option<WasmError> {
        match e.downcast_ref::<Trap>() {
            Some(Trap::OutOfFuel) => Some(WasmError::OutOfFuel),
            Some(Trap::Interrupt) => Some(WasmError::Deadline(self.limits.deadline)),
            _ if store.data().memory_denied => Some(WasmError::Memory),
            _ => None,
        }
    }
}

const TICK: Duration = Duration::from_millis(10);
