//! Redaction for values that end up in logs, traces or the audit log.

use serde_json::Value;

pub const REDACTED: &str = "[redacted]";

const SENSITIVE_KEYS: &[&str] = &[
    "authorization",
    "proxy-authorization",
    "cookie",
    "set-cookie",
    "token",
    "access_token",
    "refresh_token",
    "secret",
    "password",
    "passwd",
    "api_key",
    "apikey",
    "x-api-key",
    "private_key",
    "env",
];

/// True when a map key names something that must not be logged.
#[must_use]
pub fn is_sensitive_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    SENSITIVE_KEYS.iter().any(|s| k == *s || k.ends_with(&format!("_{s}")) || k.ends_with(&format!("-{s}")))
}

/// Returns a copy of `v` with every value under a sensitive key replaced.
#[must_use]
pub fn redact_value(v: &Value) -> Value {
    match v {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, val)| {
                    if is_sensitive_key(k) {
                        (k.clone(), Value::String(REDACTED.into()))
                    } else {
                        (k.clone(), redact_value(val))
                    }
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(redact_value).collect()),
        other => other.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_nested_and_suffixed_keys() {
        let v = json!({
            "path": "a.txt",
            "headers": { "Authorization": "Bearer abc", "accept": "*/*" },
            "list": [{ "db_password": "hunter2" }],
            "env": { "HOME": "/root" }
        });
        let r = redact_value(&v);
        assert_eq!(r["path"], "a.txt");
        assert_eq!(r["headers"]["Authorization"], REDACTED);
        assert_eq!(r["headers"]["accept"], "*/*");
        assert_eq!(r["list"][0]["db_password"], REDACTED);
        assert_eq!(r["env"], REDACTED);
    }
}
