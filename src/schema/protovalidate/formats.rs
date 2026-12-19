//! Patterns for Protovalidate string formats.

use serde_json::{Value, json};

const END: &str = "(?![\\s\\S])";

pub fn schema(rule: &str) -> Option<Value> {
    Some(match rule {
        "email" => {
            let label = "[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?";
            pattern(format!(
                "[A-Za-z0-9.!#$%&'*+/=?^_`{{|}}~-]+@{label}(?:\\.{label})*"
            ))
        }
        "hostname" => {
            let label = "[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?";
            json!({"allOf":[pattern(format!("{label}(?:\\.{label})*\\.?")),
                {"not":{"pattern":format!("(?:^|\\.)[0-9]+\\.?{END}")}},
                {"anyOf":[{"maxLength":253},{"maxLength":254,"pattern":format!("\\.{END}")}]}]})
        }
        "ipv4" => pattern(ipv4()),
        "ipv6" => pattern(ipv6(true)),
        "ip" => pattern(format!("(?:{}|{})", ipv4(), ipv6(true))),
        _ => return None,
    })
}

fn pattern(body: String) -> Value {
    json!({"pattern":format!("^(?:{body}){END}")})
}

fn ipv4() -> String {
    let byte = "(?:0|[1-9][0-9]?|1[0-9]{2}|2[0-4][0-9]|25[0-5])";
    format!("{byte}(?:\\.{byte}){{3}}")
}

fn ipv6(zone: bool) -> String {
    let hex = "[0-9A-Fa-f]{1,4}";
    let parts = |count: usize| vec![hex; count].join(":");
    let mut choices = vec![parts(8), format!("{}:{}", parts(6), ipv4())];
    for left in 0..=7 {
        for right in 0..=7 - left {
            choices.push(format!("{}::{}", parts(left), parts(right)));
        }
    }
    for left in 0..=5 {
        for right in 0..=5 - left {
            let suffix = if right == 0 {
                ipv4()
            } else {
                format!("{}:{}", parts(right), ipv4())
            };
            choices.push(format!("{}::{suffix}", parts(left)));
        }
    }
    let suffix =
        if zone { "(?:%(?:[A-Za-z0-9_.~-]|%[0-9A-Fa-f]{2})+)?" } else { "" };
    format!("(?:{}){suffix}", choices.join("|"))
}
