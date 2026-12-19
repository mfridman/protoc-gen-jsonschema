//! A protoc plugin that lists declarations without using the JSON Schema converter.

use std::fmt::Write;
use std::process::ExitCode;

use protoc_gen_jsonschema::plugin::{
    self, GenerateError, Request, Response, descriptor,
};

fn main() -> ExitCode {
    match plugin::run(
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        generate,
    ) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("protoc-gen-inventory: {error}");
            ExitCode::FAILURE
        }
    }
}

fn generate(request: &Request) -> Result<Response, GenerateError> {
    if request.parameter().is_some_and(|value| !value.is_empty()) {
        return Err(GenerateError::new(
            "the inventory plugin has no parameters",
        ));
    }
    let mut lines = Vec::new();
    for file in request.files_to_generate() {
        let name = file.name.as_deref().unwrap_or_default();
        let package = file.package.as_deref().unwrap_or_default();
        lines.push(format!("file {name}"));
        for message in &file.message_type {
            messages(&mut lines, package, message);
        }
        for value in &file.enum_type {
            lines.push(format!(
                "enum {}",
                qualified(package, value.name.as_deref())
            ));
        }
        for service in &file.service {
            lines.push(format!(
                "service {}",
                qualified(package, service.name.as_deref())
            ));
        }
    }
    lines.sort();
    let mut content = String::new();
    for line in lines {
        writeln!(content, "{line}").expect("writing to a String cannot fail");
    }
    let mut response = Response::default();
    response.support_proto3_optional();
    response.support_editions(
        descriptor::Edition::Edition2023,
        descriptor::Edition::Edition2024,
    );
    response.add_file("descriptor-inventory.txt", content);
    Ok(response)
}

fn messages(
    lines: &mut Vec<String>,
    parent: &str,
    message: &descriptor::DescriptorProto,
) {
    if message.options.map_entry.unwrap_or(false) {
        return;
    }
    let name = qualified(parent, message.name.as_deref());
    lines.push(format!("message {name}"));
    for nested in &message.nested_type {
        messages(lines, &name, nested);
    }
    for value in &message.enum_type {
        lines.push(format!("enum {}", qualified(&name, value.name.as_deref())));
    }
}

fn qualified(parent: &str, name: Option<&str>) -> String {
    let name = name.unwrap_or_default();
    if parent.is_empty() { name.into() } else { format!("{parent}.{name}") }
}
