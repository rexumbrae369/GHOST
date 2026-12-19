use crate::policy::Risk;
use std::future::Future;
use std::pin::Pin;

pub type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;
pub trait ModelProvider: Send + Sync { fn complete(&self, prompt: String, seed: Option<u64>) -> BoxFuture<Result<String, String>>; }
pub trait Tool: Send + Sync { fn name(&self) -> &str; fn risk(&self) -> Risk; fn schema(&self) -> serde_json::Value; fn execute(&self, arguments: serde_json::Value) -> BoxFuture<Result<serde_json::Value, String>>; }
pub trait Executor: Send + Sync { fn run(&self, plan: crate::planner::Plan) -> BoxFuture<Result<serde_json::Value, String>>; }
