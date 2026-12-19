//! Check each root separately so one unsupported rule cannot exclude a whole file.

use std::{collections::BTreeMap, fs, path::Path};

use buffa::Message;
use serde::Deserialize;
use serde_json::{Value, json};

use super::{Generator, Index, Request, Unsupported};
use crate::plugin::{
    compiler::CodeGeneratorRequest, descriptor::FileDescriptorSet,
};

#[derive(Deserialize)]
struct Case {
    message: String,
    value: Value,
    valid: bool,
    skip: Option<String>,
}

fn validator(
    generator: &Generator<'_>,
    name: &str,
) -> Result<jsonschema::Validator, String> {
    let file = generator.index.messages[name].file;
    if file.syntax.as_deref().unwrap_or("proto2") == "proto2" {
        return Err("proto2".into());
    }
    let schema = generator.document(name).map_err(|error| {
        let reason = error.to_string();
        assert!(
            reason.contains(": cannot map Protovalidate rule "),
            "{name}: {reason}"
        );
        reason
    })?;
    jsonschema::draft202012::meta::validate(&schema)
        .unwrap_or_else(|error| panic!("{name}: {error}"));
    Ok(jsonschema::options()
        .should_validate_formats(true)
        .build(&schema)
        .unwrap_or_else(|error| panic!("{name}: {error}")))
}

#[test]
#[ignore = "Run python3 scripts/export-upstream.py first"]
fn protovalidate_cases() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/upstream");
    let cases: BTreeMap<String, Case> =
        serde_json::from_slice(&fs::read(dir.join("cases.json")).unwrap())
            .unwrap();
    let set = FileDescriptorSet::decode_from_slice(
        &fs::read(dir.join("descriptors.bin")).unwrap(),
    )
    .unwrap();
    let request = Request::new(CodeGeneratorRequest {
        proto_file: set.file,
        ..Default::default()
    })
    .unwrap();
    let index = Index::new(&request).unwrap();
    let generator =
        Generator { index: &index, unsupported: Unsupported::Error };
    let mut validators = BTreeMap::new();
    let mut report = BTreeMap::new();
    let mut passed = 0;
    let mut failed = Vec::new();
    let mut skipped = BTreeMap::new();
    for (id, case) in cases {
        let mut row = json!({"message": case.message});
        let result = match &case.skip {
            Some(reason) => Err(reason.as_str()),
            None => validators
                .entry(case.message.clone())
                .or_insert_with(|| validator(&generator, &case.message))
                .as_ref()
                .map(|v| v.is_valid(&case.value))
                .map_err(String::as_str),
        };
        match result {
            Err(reason) => {
                let category = match reason {
                    "proto2" | "compilation error" | "runtime error" => reason,
                    s if s.starts_with("no ProtoJSON:") => "no ProtoJSON",
                    _ => "unmapped rule",
                };
                *skipped.entry(category.to_owned()).or_insert(0) += 1;
                row["status"] = json!("skipped");
                row["reason"] = json!(reason);
            }
            Ok(actual) if actual == case.valid => {
                row["status"] = json!("passed");
                passed += 1;
            }
            Ok(actual) => {
                row["status"] = json!("failed");
                row["actual"] = json!(actual);
                row["expected"] = json!(case.valid);
                row["value"] = case.value;
                failed.push(id.clone());
            }
        }
        report.insert(id, row);
    }
    let summary = json!({
        "total": report.len(),
        "passed": passed,
        "failed": failed.len(),
        "skipped": skipped,
    });
    eprintln!("Upstream Protovalidate {summary}");
    fs::write(
        dir.join("report.json"),
        serde_json::to_vec_pretty(&json!({"summary":summary, "cases":report}))
            .unwrap(),
    )
    .unwrap();
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    // Keep the pinned suite complete and catch losses in coverage.
    assert_eq!(report.len(), 2886);
    assert!(passed >= 1289, "only {passed} upstream cases ran");
}
