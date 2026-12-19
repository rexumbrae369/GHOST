use ghost_ipc::{decode, encode, CodecError, Envelope, MAX_FRAME_BYTES, PROTOCOL_VERSION};
use proptest::prelude::*;
#[test] fn rejects_oversized_header() { let bytes = ((MAX_FRAME_BYTES as u32) + 1).to_be_bytes(); assert_eq!(decode(&bytes), Err(CodecError::Oversized)); }
proptest! { #[test] fn decoder_never_panics(input: Vec<u8>) { let _ = decode(&input); } }
#[test] fn rejects_version_skew() { let e = Envelope { version: PROTOCOL_VERSION + 1, request_id: "r".into(), kind: "x".into(), payload: serde_json::json!({}) }; assert_eq!(encode(&e), Err(CodecError::Version(PROTOCOL_VERSION + 1))); }
