//! Framing and version negotiation shared by the Rust core and Go gateway.
//! The generated gRPC service binds these messages to a Unix domain socket.

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 1_048_576;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Envelope { pub version: u16, pub request_id: String, pub kind: String, pub payload: serde_json::Value }

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CodecError { #[error("frame exceeds {MAX_FRAME_BYTES} bytes")]
    Oversized, #[error("frame is truncated")]
    Truncated, #[error("unsupported protocol version {0}")] Version(u16), #[error("invalid JSON payload: {0}")] Json(String) }

pub fn encode(envelope: &Envelope) -> Result<Vec<u8>, CodecError> {
    if envelope.version != PROTOCOL_VERSION { return Err(CodecError::Version(envelope.version)); }
    let payload = serde_json::to_vec(envelope).map_err(|error| CodecError::Json(error.to_string()))?;
    if payload.len() > MAX_FRAME_BYTES { return Err(CodecError::Oversized); }
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes()); frame.extend_from_slice(&payload); Ok(frame)
}

pub fn decode(frame: &[u8]) -> Result<Envelope, CodecError> {
    if frame.len() < 4 { return Err(CodecError::Truncated); }
    let length = u32::from_be_bytes(frame[..4].try_into().expect("length is four bytes")) as usize;
    if length > MAX_FRAME_BYTES { return Err(CodecError::Oversized); }
    if frame.len() != length + 4 { return Err(CodecError::Truncated); }
    let envelope: Envelope = serde_json::from_slice(&frame[4..]).map_err(|error| CodecError::Json(error.to_string()))?;
    if envelope.version != PROTOCOL_VERSION { return Err(CodecError::Version(envelope.version)); }
    Ok(envelope)
}

#[cfg(test)]
mod tests { use super::*; #[test] fn round_trip() { let value = Envelope { version: 1, request_id: "r1".into(), kind: "health".into(), payload: serde_json::json!({}) }; assert_eq!(decode(&encode(&value).unwrap()).unwrap(), value); } }
