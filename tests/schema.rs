use std::{collections::BTreeMap, path::Path, process::Command};

use buffa::{ExtensionSet, Message, UnknownField, UnknownFieldData};
use protoc_gen_jsonschema::{plugin::Request, schema};
use serde_json::{Value, json};

mod common;
use common::compile;

fn schemas(directory: &str, file: &str) -> BTreeMap<String, Value> {
    let request = Request::new(compile(directory, file)).unwrap();
    let response = schema::generate(&request).unwrap();
    response
        .raw()
        .file
        .iter()
        .map(|file| {
            let value: Value =
                serde_json::from_str(file.content.as_deref().unwrap()).unwrap();
            jsonschema::draft202012::meta::validate(&value).unwrap();
            (file.name.clone().unwrap(), value)
        })
        .collect()
}

fn validator(
    schemas: &BTreeMap<String, Value>,
    name: &str,
) -> jsonschema::Validator {
    jsonschema::options()
        .should_validate_formats(true)
        .build(&schemas[&format!("{name}.schema.json")])
        .unwrap()
}

fn accepts(validator: &jsonschema::Validator, values: &[Value]) {
    for value in values {
        assert!(
            validator.is_valid(value),
            "rejected {value}: {:?}",
            validator
                .iter_errors(value)
                .map(|error| error.to_string())
                .collect::<Vec<_>>()
        );
    }
}

fn rejects(validator: &jsonschema::Validator, values: &[Value]) {
    for value in values {
        assert!(!validator.is_valid(value), "accepted {value}");
    }
}

#[test]
fn protojson_types_recursion_maps_and_oneofs() {
    let schemas = schemas("proto3", "core.proto");
    let scalar = validator(&schemas, "fixture.core.v1.Scalars");
    accepts(
        &scalar,
        &[
            json!({}),
            json!({"int64Value":"-9223372036854775808", "uint64Value":"18446744073709551615", "doubleValue":"NaN", "bytesValue":"AA=="}),
        ],
    );
    rejects(
        &scalar,
        &[
            json!({"int64Value":42}),
            json!({"int64Value":"9223372036854775808"}),
            json!({"uint64Value":"-1"}),
            json!({"uint64Value":"18446744073709551616"}),
            json!({"int32Value":2147483648_i64}),
            json!({"bytesValue":"bad"}),
            json!({"int64Value":"1\n"}),
        ],
    );
    let presence = validator(&schemas, "fixture.core.v1.Presence");
    accepts(
        &presence,
        &[json!({}), json!({"explicit":"", "number":0, "custom.name":"ok"})],
    );
    rejects(
        &presence,
        &[
            json!({"text":"x", "number":0}),
            json!({"renamed":"x"}),
            json!({"implicit":null}),
        ],
    );
    let node = validator(&schemas, "fixture.core.v1.Node");
    accepts(
        &node,
        &[
            json!({"next":{"next":{}}, "children":[{}, {"metadata":{"label":"a"}}]}),
        ],
    );
    rejects(&node, &[json!({"next":{"unknown":true}})]);
    let maps = validator(&schemas, "fixture.core.v1.Collections");
    accepts(
        &maps,
        &[
            json!({"byFlag":{"true":"STATE_READY"},"byId":{"9223372036854775807":"a"},"imported":{"displayName":"x"}}),
        ],
    );
    rejects(
        &maps,
        &[json!({"byFlag":{"yes":"STATE_READY"}}), json!({"byId":{"01":"a"}})],
    );
    assert!(!schemas.keys().any(|name| name.contains("Entry")));
    assert!(!schemas.contains_key("fixture.common.v1.Imported.schema.json"));
    assert_eq!(
        schemas["fixture.core.v1.Node.schema.json"]["$defs"]["fixture.core.v1.Node"]
            ["description"],
        "A recursive message with a nested type."
    );
}

#[test]
fn protovalidate_standard_rules_reject_invalid_payloads() {
    let schemas = schemas("validate", "core.proto");
    let user = validator(&schemas, "fixture.validate.v1.User");
    let valid = json!({"id":"550e8400-e29b-41d4-a716-446655440000", "name":"Ada", "age":37,
        "quota":"9007199254740993", "labels":["a"], "scores":{"score_x":80}, "enabled":false, "phone":"123"});
    accepts(&user, std::slice::from_ref(&valid));
    for (field, value) in [
        ("id", json!("invalid")),
        ("name", json!("")),
        ("age", json!(17)),
        ("quota", json!("9007199254740992")),
        ("labels", json!(["a", "a"])),
        ("labels", json!([""])),
        ("scores", json!({"x":1})),
        ("scores", json!({"score_x":101})),
        ("scores", json!({})),
    ] {
        let mut invalid = valid.clone();
        invalid[field] = value;
        rejects(&user, &[invalid]);
    }
    for field in
        ["id", "name", "age", "quota", "labels", "scores", "enabled", "phone"]
    {
        let mut invalid = valid.clone();
        invalid.as_object_mut().unwrap().remove(field);
        rejects(&user, &[invalid]);
    }
    let mut invalid = valid;
    invalid["address"] = json!("x");
    rejects(&user, &[invalid]);
}

#[test]
fn presence_and_ignore_rules_match_default_semantics() {
    let schemas = schemas("validate", "core.proto");
    let defaults = validator(&schemas, "fixture.validate.v1.Defaults");
    accepts(
        &defaults,
        &[
            json!({"name":"a", "positive":1}),
            json!({"name":"a", "positive":1,"ignored":""}),
        ],
    );
    rejects(
        &defaults,
        &[
            json!({}),
            json!({"name":"a"}),
            json!({"name":"a","positive":1,"optionalName":""}),
            json!({"name":"a","positive":1,"ignored":"x"}),
            json!({"name":"a","positive":1,"explicitIgnored":""}),
        ],
    );
    let required = validator(&schemas, "fixture.validate.v1.Required");
    accepts(&required, &[json!({"count":1,"labels":["a"],"values":[0]})]);
    rejects(
        &required,
        &[json!({"count":0,"labels":["a"]}), json!({"count":1,"labels":[]})],
    );
    let ignored = validator(&schemas, "fixture.validate.v1.Ignored");
    accepts(&ignored, &[json!({"child":{},"children":[{}]})]);
    rejects(&ignored, &[json!({"checked":{}})]);
}

#[test]
fn ranges_strings_enums_and_message_oneofs() {
    let schemas = schemas("validate", "core.proto");
    let range = validator(&schemas, "fixture.validate.v1.Range");
    for value in -100..100 {
        assert_eq!(
            range.is_valid(&json!({"signedValue":value.to_string()})),
            (-12..=27).contains(&value)
        );
    }
    accepts(
        &range,
        &[
            json!({"unsignedValue":"18446744073709551615","outside":11,"positive":"Infinity"}),
            json!({"outside":4}),
        ],
    );
    rejects(
        &range,
        &[
            json!({"outside":7}),
            json!({"unsignedValue":"18446744073709551613"}),
            json!({"finite":"NaN"}),
            json!({"positive":"-Infinity"}),
            json!({"positive":"NaN"}),
        ],
    );
    let strings = validator(&schemas, "fixture.validate.v1.Strings");
    accepts(&strings, &[json!({"text":"a.z","pattern":"abc","choices":"a"})]);
    rejects(
        &strings,
        &[
            json!({"text":"abz"}),
            json!({"text":"a.badz"}),
            json!({"pattern":"abc\n"}),
            json!({"choices":"b"}),
        ],
    );
    let enums = validator(&schemas, "fixture.validate.v1.Enums");
    accepts(&enums, &[json!({"state":"STATE_READY"})]);
    rejects(
        &enums,
        &[json!({"state":"STATE_UNSPECIFIED"}), json!({"state":9})],
    );
    let choice = validator(&schemas, "fixture.validate.v1.Choice");
    accepts(&choice, &[json!({"first":""}), json!({"second":0})]);
    rejects(&choice, &[json!({}), json!({"first":"","second":0})]);
}

#[test]
fn editions_resolve_presence_and_closed_enums() {
    let schemas = schemas("editions", "core.proto");
    let explicit = validator(&schemas, "fixture.editions.v1.Explicit");
    accepts(&explicit, &[json!({"count":0,"implicit":1,"legacy":""})]);
    rejects(
        &explicit,
        &[
            json!({"implicit":1,"legacy":""}),
            json!({"count":0,"legacy":""}),
            json!({"count":0,"implicit":1,"legacy":"","name":""}),
        ],
    );
    let enums = validator(&schemas, "fixture.editions.v1.Enums");
    accepts(&enums, &[json!({"closed":"CLOSED_READY"})]);
    rejects(&enums, &[json!({"closed":42})]);
    let current = self::schemas("editions", "current.proto");
    accepts(
        &validator(&current, "fixture.current.v1.Current"),
        &[json!({"name":""})],
    );
}

#[test]
fn edition_2026_enum_strings() {
    let schemas = schemas("editions", "enum_json.proto");
    let user = validator(&schemas, "fixture.json.v1.User");
    accepts(
        &user,
        &[
            json!({
                "status": "active",
                "history": ["unspecified", "", "STATUS_OTHER"],
                "byName": {"abc": "active"},
            }),
            json!({"status":42}),
        ],
    );
    rejects(
        &user,
        &[
            json!({"status":"STATUS_ACTIVE"}),
            json!({"status":"STATUS_ENABLED"}),
            json!({"status":1}),
            json!({"history":["STATUS_EMPTY"]}),
            json!({"byName":{"abc":"STATUS_ACTIVE"}}),
        ],
    );

    let rules = validator(&schemas, "fixture.json.v1.Rules");
    accepts(
        &rules,
        &[
            json!({}),
            json!({
                "fixed": "active",
                "allowed": "active",
                "denied": "",
                "known": "active",
                "implicit": "unspecified",
            }),
            json!({"allowed":"STATUS_OTHER"}),
        ],
    );
    rejects(
        &rules,
        &[
            json!({"fixed":"STATUS_OTHER"}),
            json!({"allowed":""}),
            json!({"denied":"active"}),
            json!({"known":42}),
            json!({"implicit":"active"}),
        ],
    );
    let schema = &schemas["fixture.json.v1.Rules.schema.json"];
    let properties = &schema["$defs"]["fixture.json.v1.Rules"]["properties"];
    assert_eq!(properties["allowed"]["examples"], json!(["active"]));
}

#[test]
fn rejects_unknown_editions() {
    let mut raw = compile("editions", "current.proto");
    let file = &mut raw.proto_file[0];
    file.edition = None;
    file.unknown_fields_mut().push(UnknownField {
        number: 14,
        data: UnknownFieldData::Varint(1003),
    });
    let error = schema::generate(&Request::new(raw).unwrap()).unwrap_err();
    assert!(error.to_string().contains("only proto3"), "{error}");
}

#[test]
fn rejects_malformed_enum_json_strings() {
    let mut raw = compile("editions", "enum_json.proto");
    let file = raw
        .proto_file
        .iter_mut()
        .find(|file| file.name.as_deref() == Some("enum_json.proto"))
        .unwrap();
    let value = &mut file.enum_type[0].value[1];
    let options = value.options.as_option_mut().unwrap();
    options.unknown_fields_mut().clear();
    options.unknown_fields_mut().push(UnknownField {
        number: 998,
        data: UnknownFieldData::LengthDelimited(vec![0x0a, 1, 0xff]),
    });
    let error = schema::generate(&Request::new(raw).unwrap()).unwrap_err();
    assert!(
        error
            .to_string()
            .contains("STATUS_ACTIVE: invalid (pb.enumvalue.json)"),
        "{error}"
    );
}

#[test]
fn unsupported_rules_are_errors_or_explicit_metadata() {
    let mut raw = compile("validate", "unsupported.proto");
    let error = schema::generate(&Request::new(raw.clone()).unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("fixture.unsupported.v1.Custom.name"), "{error}");
    assert!(error.contains("cel"), "{error}");
    raw.parameter = Some("unsupported=annotate".into());
    let response = schema::generate(&Request::new(raw).unwrap()).unwrap();
    let value: Value = serde_json::from_str(
        response.raw().file[0].content.as_deref().unwrap(),
    )
    .unwrap();
    assert_eq!(
        value["$defs"]["fixture.unsupported.v1.Custom"]["properties"]["name"]["x-protovalidate-unmapped"]
            [0]["rule"],
        "cel"
    );
    let error = schema::generate(
        &Request::new(compile("proto2", "core.proto")).unwrap(),
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("only proto3"));
}

#[test]
fn float_uniqueness_requires_finite_items() {
    let request =
        Request::new(compile("validate", "float_unique.proto")).unwrap();
    let error = schema::generate(&request).unwrap_err().to_string();
    assert!(
        error.contains("repeated.unique for floats without finite items"),
        "{error}"
    );
}

#[test]
fn unknown_validation_fields_are_retained_or_rejected() {
    let mut raw = compile("validate", "core.proto");
    let file = raw
        .proto_file
        .iter_mut()
        .find(|file| file.name.as_deref() == Some("core.proto"))
        .unwrap();
    let field = &mut file.message_type[0].field[0];
    let records = field.options.unknown_fields().clone();
    field.options.as_option_mut().unwrap().unknown_fields_mut().clear();
    for mut record in records {
        if record.number == 1159 {
            let UnknownFieldData::LengthDelimited(bytes) = &mut record.data
            else {
                panic!("unexpected option wire type")
            };
            bytes.extend([0xb8, 0x3e, 1]);
        }
        field
            .options
            .as_option_mut()
            .unwrap()
            .unknown_fields_mut()
            .push(record);
    }
    let error = schema::generate(&Request::new(raw.clone()).unwrap())
        .unwrap_err()
        .to_string();
    assert!(error.contains("unknown_field_999"), "{error}");
    raw.parameter = Some("unsupported=annotate".into());
    let response = schema::generate(&Request::new(raw).unwrap()).unwrap();
    let output = response
        .raw()
        .file
        .iter()
        .find(|file| {
            file.name.as_deref() == Some("fixture.validate.v1.User.schema.json")
        })
        .unwrap();
    let value: Value =
        serde_json::from_str(output.content.as_deref().unwrap()).unwrap();
    let annotation = &value["$defs"]["fixture.validate.v1.User"]["properties"]
        ["id"]["x-protovalidate-unmapped"][0];
    assert_eq!(annotation["value"]["encoding"], "protobuf/base64");
    assert_eq!(annotation["value"]["data"], "uD4B");
}

#[test]
fn well_known_types_use_json_representations() {
    let schemas = schemas("proto3", "core.proto");
    let validator = validator(&schemas, "fixture.core.v1.WellKnown");
    accepts(
        &validator,
        &[
            json!({"timestamp":"2026-12-15T12:00:00Z", "duration":"315576000000s", "value":null, "nullValue":null, "int64Value":"0", "doubleValue":"Infinity", "list":[true,{},null],"object":{"x":[]}}),
        ],
    );
    rejects(
        &validator,
        &[
            json!({"duration":"315576000001s"}),
            json!({"timestamp":"0000-01-01T00:00:00Z"}),
            json!({"timestamp":"2026-02-30T00:00:00Z"}),
            json!({"int64Value":0}),
            json!({"empty":{"x":1}}),
        ],
    );
}

#[test]
fn descriptor_order_does_not_change_output() {
    let raw = compile("validate", "core.proto");
    let first = schema::generate(&Request::new(raw.clone()).unwrap())
        .unwrap()
        .into_raw()
        .encode_to_vec();
    let mut reordered = raw;
    reordered.proto_file.reverse();
    let second = schema::generate(&Request::new(reordered).unwrap())
        .unwrap()
        .into_raw()
        .encode_to_vec();
    assert_eq!(first, second);
}

#[test]
fn compiled_plugin_works_with_protoc_and_reports_generation_errors() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = tempfile::tempdir().unwrap();
    let base = |directory: &str| {
        let mut command = Command::new("protoc");
        command
            .arg(format!(
                "--proto_path={}",
                root.join("tests/fixtures").join(directory).display()
            ))
            .arg(format!(
                "--proto_path={}",
                root.join("vendor/protovalidate").display()
            ))
            .arg(format!(
                "--plugin=protoc-gen-jsonschema={}",
                env!("CARGO_BIN_EXE_protoc-gen-jsonschema")
            ))
            .arg(format!("--jsonschema_out={}", output.path().display()));
        command
    };
    let result = base("validate").arg("core.proto").output().unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(
        output.path().join("fixture.validate.v1.User.schema.json").is_file()
    );
    let result = base("proto2").arg("core.proto").output().unwrap();
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("only proto3"));
}
