//! Global event emitter for write-channel progress/log events.
//! Set once at startup; events fan out as `ipc-event` multiplexer messages,
//! the same transport the window-state events already use.
use serde_json::Value;
use std::sync::OnceLock;

static EMIT: OnceLock<Box<dyn Fn(&str, Value) + Send + Sync>> = OnceLock::new();

pub fn set_emitter(f: Box<dyn Fn(&str, Value) + Send + Sync>) {
    let _ = EMIT.set(f);
}

pub fn emit(channel: &str, payload: Value) {
    if let Some(f) = EMIT.get() {
        f(channel, payload);
    }
}
