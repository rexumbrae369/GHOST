use std::sync::{Arc, Mutex};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Event { pub run_id: String, pub kind: String, pub data: serde_json::Value }
pub trait EventBus: Send + Sync { fn publish(&self, event: Event); fn events(&self) -> Vec<Event>; }
#[derive(Clone, Default)] pub struct InMemoryEventBus(Arc<Mutex<Vec<Event>>>);
impl EventBus for InMemoryEventBus { fn publish(&self, event: Event) { self.0.lock().expect("event bus lock").push(event) } fn events(&self) -> Vec<Event> { self.0.lock().expect("event bus lock").clone() } }
