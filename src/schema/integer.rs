use serde_json::{Value, json};

/// Match canonical decimal strings within an inclusive integer range.
pub fn schema(minimum: i128, maximum: i128) -> Value {
    match pattern(minimum, maximum) {
        Some(pattern) => {
            json!({"type":"string", "pattern": format!("^{pattern}(?![\\s\\S])")})
        }
        None => Value::Bool(false),
    }
}

/// Build an unanchored decimal pattern, or return `None` for an empty range.
pub(super) fn pattern(minimum: i128, maximum: i128) -> Option<String> {
    if minimum > maximum {
        return None;
    }
    let mut parts = Vec::new();
    if minimum < 0 {
        let low = (-maximum.min(-1)).to_string();
        let high = (-minimum).to_string();
        parts.push(format!("-(?:{})", unsigned(&low, &high)));
    }
    if maximum >= 0 {
        parts.push(unsigned(&minimum.max(0).to_string(), &maximum.to_string()));
    }
    Some(format!("(?:{})", parts.join("|")))
}

fn unsigned(low: &str, high: &str) -> String {
    let mut parts = Vec::new();
    for length in low.len()..=high.len() {
        let lower = if length == low.len() {
            low.to_owned()
        } else {
            format!("1{}", "0".repeat(length - 1))
        };
        let upper = if length == high.len() {
            high.to_owned()
        } else {
            "9".repeat(length)
        };
        parts.extend(same_length(lower.as_bytes(), upper.as_bytes()));
    }
    parts.join("|")
}

fn same_length(low: &[u8], high: &[u8]) -> Vec<String> {
    if low.is_empty() {
        return vec![String::new()];
    }
    if low == high {
        return vec![low.iter().copied().map(char::from).collect()];
    }
    if low.iter().all(|&b| b == b'0') && high.iter().all(|&b| b == b'9') {
        return vec![format!("[0-9]{{{}}}", low.len())];
    }
    if low[0] == high[0] {
        return same_length(&low[1..], &high[1..])
            .into_iter()
            .map(|rest| format!("{}{rest}", low[0] as char))
            .collect();
    }
    let mut parts = Vec::new();
    let rest = low.len() - 1;
    for digit in low[0]..=high[0] {
        let lower =
            if digit == low[0] { low[1..].to_vec() } else { vec![b'0'; rest] };
        let upper = if digit == high[0] {
            high[1..].to_vec()
        } else {
            vec![b'9'; rest]
        };
        for suffix in same_length(&lower, &upper) {
            parts.push(format!("{}{suffix}", digit as char));
        }
    }
    parts
}
