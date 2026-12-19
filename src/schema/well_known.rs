use serde_json::{Value, json};

use super::integer;

pub fn schema(name: &str) -> Option<Value> {
    Some(match name.strip_prefix("google.protobuf.")? {
        "DoubleValue" | "FloatValue" => float(),
        "Int64Value" => integer::schema(i64::MIN as i128, i64::MAX as i128),
        "UInt64Value" => integer::schema(0, u64::MAX as i128),
        "Int32Value" => {
            json!({"type":"integer", "minimum":i32::MIN, "maximum":i32::MAX})
        }
        "UInt32Value" => {
            json!({"type":"integer", "minimum":0, "maximum":u32::MAX})
        }
        "BoolValue" => json!({"type":"boolean"}),
        "StringValue" | "FieldMask" => json!({"type":"string"}),
        "BytesValue" => bytes(),
        "Timestamp" => {
            json!({"type":"string", "format":"date-time", "pattern":"^(?!0000)[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:\\.[0-9]{3}(?:[0-9]{3}){0,2})?Z(?![\\s\\S])"})
        }
        "Duration" => {
            let pattern = integer::pattern(0, 315_576_000_000)
                .expect("the Duration range is nonempty");
            json!({"type":"string", "pattern":format!("^-?{pattern}(?:\\.[0-9]{{3}}(?:[0-9]{{3}}){{0,2}})?s(?![\\s\\S])")})
        }
        "Struct" => json!({"type":"object"}),
        "Value" => json!({}),
        "ListValue" => json!({"type":"array"}),
        "Empty" => json!({"type":"object", "additionalProperties":false}),
        "Any" => {
            json!({"type":"object", "required":["@type"], "properties":{"@type":{"type":"string", "minLength":1}}})
        }
        _ => return None,
    })
}

pub fn float() -> Value {
    json!({"anyOf":[{"type":"number"},{"enum":["NaN","Infinity","-Infinity"]}]})
}

pub fn bytes() -> Value {
    json!({"type":"string", "contentEncoding":"base64", "pattern":"^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/][AQgw]==|[A-Za-z0-9+/]{2}[AEIMQUYcgkosw048]=)?(?![\\s\\S])"})
}
