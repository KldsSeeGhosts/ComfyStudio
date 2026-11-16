use serde_json::Value;
use sha2::{Digest, Sha256};

pub const MAX_WORKFLOW_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_JSON_DEPTH: usize = 128;
pub const MAX_JSON_VALUES: usize = 250_000;
pub const SIGNATURE_PREFIX: &str = "sha256:v1:";

enum Work<'a> {
    Value(&'a Value, usize),
    Text(&'static str),
    Key(String),
}

/// Canonical JSON with sorted object keys and compact separators, built iteratively so deep nesting
/// cannot overflow the stack. Byte-compatible with `src/savedState.ts` and `docs/ios-api-contract.md`.
pub fn canonical_json(value: &Value) -> Result<String, String> {
    let mut out = String::new();
    let mut pending = vec![Work::Value(value, 0)];
    let mut values = 1usize;

    let mut append = |piece: &str| -> Result<(), String> {
        if piece.len() > MAX_WORKFLOW_BYTES.saturating_sub(out.len()) {
            return Err("This workflow is too large (8 MiB maximum).".into());
        }
        out.push_str(piece);
        Ok(())
    };

    while let Some(work) = pending.pop() {
        match work {
            Work::Text(text) => append(text)?,
            Work::Key(key) => {
                let encoded = serde_json::to_string(&key).map_err(|e| e.to_string())?;
                append(&encoded)?;
                append(":")?;
            }
            Work::Value(item, depth) => match item {
                Value::Null | Value::Bool(_) | Value::String(_) => {
                    let encoded = serde_json::to_string(item).map_err(|e| e.to_string())?;
                    append(&encoded)?;
                }
                Value::Number(num) => {
                    if let Some(f) = num.as_f64() {
                        if !f.is_finite() {
                            return Err("Workflow data must contain only finite JSON numbers.".into());
                        }
                        if f.fract() == 0.0 && f >= (i64::MIN as f64) && f <= (i64::MAX as f64) && num.as_i64().is_none() && num.as_u64().is_none() {
                            append(&format!("{}", f as i64))?;
                            continue;
                        }
                    }
                    let encoded = serde_json::to_string(item).map_err(|e| e.to_string())?;
                    append(&encoded)?;
                }
                Value::Array(items) => {
                    if depth > MAX_JSON_DEPTH {
                        return Err("This workflow is nested too deeply (128 levels maximum).".into());
                    }
                    values = values.saturating_add(items.len());
                    if values > MAX_JSON_VALUES {
                        return Err("This workflow contains too many values (250,000 maximum).".into());
                    }
                    append("[")?;
                    pending.push(Work::Text("]"));
                    for (index, child) in items.iter().enumerate().rev() {
                        pending.push(Work::Value(child, depth + 1));
                        if index > 0 {
                            pending.push(Work::Text(","));
                        }
                    }
                }
                Value::Object(map) => {
                    if depth > MAX_JSON_DEPTH {
                        return Err("This workflow is nested too deeply (128 levels maximum).".into());
                    }
                    values = values.saturating_add(map.len());
                    if values > MAX_JSON_VALUES {
                        return Err("This workflow contains too many values (250,000 maximum).".into());
                    }
                    let mut keys: Vec<&String> = map.keys().collect();
                    keys.sort();
                    append("{")?;
                    pending.push(Work::Text("}"));
                    for (index, key) in keys.iter().enumerate().rev() {
                        let child = &map[*key];
                        pending.push(Work::Value(child, depth + 1));
                        pending.push(Work::Key((*key).clone()));
                        if index > 0 {
                            pending.push(Work::Text(","));
                        }
                    }
                }
            },
        }
    }
    Ok(out)
}

pub fn saved_state_signature(value: &Value) -> Result<String, String> {
    let canonical = canonical_json(value)?;
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(SIGNATURE_PREFIX.len() + 64);
    hex.push_str(SIGNATURE_PREFIX);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    Ok(hex)
}

pub fn is_saved_state_signature(value: Option<&str>) -> bool {
    let Some(value) = value else {
        return false;
    };
    let Some(hex) = value.strip_prefix(SIGNATURE_PREFIX) else {
        return false;
    };
    hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_json_sorts_keys_and_matches_signature_format() {
        let a = json!({ "b": 1, "a": { "z": true, "m": [3, 2, 1] } });
        let b = json!({ "a": { "m": [3, 2, 1], "z": true }, "b": 1 });
        assert_eq!(canonical_json(&a).unwrap(), r#"{"a":{"m":[3,2,1],"z":true},"b":1}"#);
        let sig_a = saved_state_signature(&a).unwrap();
        let sig_b = saved_state_signature(&b).unwrap();
        assert_eq!(sig_a, sig_b);
        assert!(is_saved_state_signature(Some(&sig_a)));
        assert!(!is_saved_state_signature(Some("sha256:v1:XYZ")));
        assert!(!is_saved_state_signature(None));
    }

    #[test]
    fn canonical_json_rejects_excessive_nesting() {
        let mut deep = json!(1);
        for _ in 0..135 {
            deep = json!([deep]);
        }
        assert!(canonical_json(&deep).is_err());
    }
}
