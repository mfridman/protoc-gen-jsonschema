//! Compare generated schemas with independent Protobuf and Protovalidate runtimes.

mod common;

use buffa::Message;
use protoc_gen_jsonschema::{
    plugin::{Request, descriptor::FileDescriptorSet},
    schema,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

#[test]
#[ignore = "Build tools/conformance first, then run cargo test --test conformance -- --ignored"]
fn official_protojson_and_protovalidate_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let oracle = root.join("target/protojson-oracle");
    assert!(oracle.is_file(), "build tools/conformance first");
    let mut cases: Vec<Value> = Vec::new();
    let mut add = |message: &str, value: Value| {
        cases.push(json!({"message":format!("fixture.validate.v1.{message}"),"value":value}))
    };
    for value in [
        json!({}),
        json!({"name":"a","positive":1}),
        json!({"name":"a","positive":0}),
        json!({"name":"a","positive":1,"ignored":""}),
        json!({"name":"a","positive":1,"ignored":"x"}),
        json!({"name":"a","positive":1,"explicitIgnored":""}),
        json!({"name":"a","positive":1,"optionalName":""}),
    ] {
        add("Defaults", value);
    }
    for value in [
        json!({"count":1,"labels":["x"],"values":[0]}),
        json!({"count":0,"labels":["x"]}),
        json!({"count":1,"labels":[]}),
    ] {
        add("Required", value);
    }
    for value in -30..40 {
        add("Range", json!({"signedValue":value.to_string()}));
    }
    for value in
        ["18446744073709551613", "18446744073709551614", "18446744073709551615"]
    {
        add("Range", json!({"unsignedValue":value}));
    }
    for value in ["NaN", "Infinity", "-Infinity"] {
        add("Range", json!({"finite":value}));
        add("Range", json!({"positive":value}));
    }
    for value in [0, 4, 5, 6, 10, 11, 20] {
        add("Range", json!({"outside":value}));
    }
    for value in [
        json!({}),
        json!({"first":""}),
        json!({"second":0}),
        json!({"first":"a","second":1}),
    ] {
        add("Choice", value);
    }
    for value in [
        json!({}),
        json!({"name":"ok"}),
        json!({"name":"x"}),
        json!({"enabled":true}),
        json!({"enabled":false}),
        json!({"name":"ok","enabled":true}),
    ] {
        add("ImplicitChoice", value);
    }
    for value in [
        json!({"child":{}}),
        json!({"children":[{}]}),
        json!({"checked":{}}),
        json!({"checked":{"name":"x"}}),
        json!({"byName":{"a":{}}}),
        json!({"byName":{"":{}}}),
        json!({"byName":{"a":{},"b":{}}}),
        json!({"tags":[""]}),
        json!({"tags":["a","a"]}),
        json!({"tags":["a","b","c"]}),
    ] {
        add("Ignored", value);
    }
    for value in ["", "a", "ab"] {
        add("IgnoredZeros", json!({"tags":[value]}));
        add("IgnoredZeros", json!({"labels":{value:"ok"}}));
        add("IgnoredZeros", json!({"labels":{"ok":value}}));
    }
    for value in ["0", "1", "2"] {
        add("IgnoredZeros", json!({"counts":{value:"2"}}));
        add("IgnoredZeros", json!({"counts":{"2":value}}));
    }
    for value in [
        "",
        "a@b",
        "first.last@example.com",
        "a..b@example.com",
        "a@-b",
        "a@b\n",
        "ü@example.com",
        "<a@b>",
    ] {
        add("Formats", json!({"email":value}));
    }
    for value in [
        "localhost",
        "example.com.",
        "a.123",
        "-a.example",
        "a..example",
        "1.example",
        "",
        "a\n",
    ] {
        add("Formats", json!({"hostname":value}));
    }
    for value in [
        "127.0.0.1",
        "127.00.0.1",
        "256.0.0.1",
        "::1",
        "::",
        "2001:db8::1",
        "::ffff:192.0.2.128",
        "fe80::1%eth0",
        "fe80::1%en%30",
        "1:2:3:4:5:6:7:8",
        "1:2:3:4:5:6:7:8:9",
        "",
        "127.0.0.1\n",
    ] {
        for field in ["ip", "ipv4", "ipv6"] {
            add("Formats", json!({field:value}));
        }
    }
    for value in ["a.z", "abz", "a.badz", "a.z\n"] {
        add("Strings", json!({"text":value}));
    }
    for value in ["abc", "abc\n", "é", "", "a1"] {
        add("Strings", json!({"pattern":value}));
    }
    for value in [0.1, 0.2] {
        add("FloatPoint", json!({"value":value}));
    }
    for value in [
        json!("NaN"),
        json!("Infinity"),
        json!("-Infinity"),
        json!(2.0),
        json!(1.0),
    ] {
        for field in ["constant", "member", "excluded"] {
            add("FloatSpecial", json!({field:value}));
        }
    }
    for value in [json!(["NaN", "NaN"]), json!([1, 1]), json!([1, 2])] {
        add("FloatSpecial", json!({"unique":value}));
    }
    for value in ["", "AA==", "AAA=", "AAAA", "AAAAAA==", "AAAAAAA="] {
        add("Bytes", json!({"exact":value}));
        add("Bytes", json!({"bounded":value}));
    }
    for key in ["-3", "-2", "0", "3", "4"] {
        add("MapKeys", json!({"signedKeys":{key:"x"}}));
    }
    for key in ["9007199254740993", "9007199254740994", "18446744073709551615"]
    {
        add("MapKeys", json!({"wideKeys":{key:"x"}}));
    }
    for key in ["true", "false"] {
        add("MapKeys", json!({"boolKeys":{key:"x"}}));
    }
    for value in ["x", "\n", "\r", "\u{2028}", "\u{2029}", "💡"] {
        add("Strings", json!({"anyChar":value}));
    }
    for value in ["a#&~-x", "a#&~-", "a#&~"] {
        add("Strings", json!({"literal":value}));
    }
    let count = cases.len();
    compare(&oracle, "validate", "core.proto", &cases);
    let editions: Vec<_> = [
        json!({"count":0,"implicit":1,"legacy":""}),
        json!({"count":0,"implicit":1,"legacy":"","name":""}),
        json!({"implicit":1,"legacy":""}),
    ]
    .into_iter()
    .map(
        |value| json!({"message":"fixture.editions.v1.Explicit","value":value}),
    )
    .collect();
    compare(&oracle, "editions", "core.proto", &editions);
    eprintln!(
        "Compared {} cases with the official Go runtimes.",
        count + editions.len()
    );
}

fn compare(oracle: &Path, directory: &str, file: &str, cases: &[Value]) {
    let request = common::compile(directory, file);
    let temporary = tempfile::tempdir().unwrap();
    let descriptor_path = temporary.path().join("descriptors.bin");
    std::fs::write(
        &descriptor_path,
        FileDescriptorSet {
            file: request.proto_file.clone(),
            ..Default::default()
        }
        .encode_to_vec(),
    )
    .unwrap();
    let response = schema::generate(&Request::new(request).unwrap()).unwrap();
    let validators: BTreeMap<_, _> = response
        .raw()
        .file
        .iter()
        .map(|file| {
            let schema: Value =
                serde_json::from_str(file.content.as_deref().unwrap()).unwrap();
            (
                file.name
                    .as_deref()
                    .unwrap()
                    .trim_end_matches(".schema.json")
                    .to_owned(),
                jsonschema::options()
                    .should_validate_formats(true)
                    .build(&schema)
                    .unwrap(),
            )
        })
        .collect();
    let mut process = Command::new(oracle)
        .arg(descriptor_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    process
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(cases).unwrap())
        .unwrap();
    let output = process.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let results: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(results.len(), cases.len());
    let mut differences = Vec::new();
    for (input, result) in cases.iter().zip(results) {
        let valid = validators[input["message"].as_str().unwrap()]
            .is_valid(&result["value"]);
        if valid != result["valid"].as_bool().unwrap() {
            differences.push(format!(
                "input: {input}\noracle: {result}\nschema: {valid}"
            ));
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n\n"));
}
