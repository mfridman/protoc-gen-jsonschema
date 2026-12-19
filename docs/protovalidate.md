# Protovalidate support

The decoder uses the [Protovalidate v1.3.0 schema](https://github.com/bufbuild/protovalidate/tree/v1.3.0).
The plugin decodes options through generated Buffa types and retains unknown option fields.
No runtime reflection is required.

## Supported rules

| Rule family | Supported rules |
| --- | --- |
| Field | `required`, `IGNORE_UNSPECIFIED`, `IGNORE_IF_ZERO_VALUE`, `IGNORE_ALWAYS` |
| Oneof | `required` |
| Message | `oneof`, including its `required` setting |
| Integers | `const`, `lt`, `lte`, `gt`, `gte`, `in`, `not_in`, `example` |
| Floating point | Integer rule names above, plus `finite`; non-finite bounds require annotation mode |
| Boolean | `const`, `example` |
| String | `const`, `len`, `min_len`, `max_len`, `in`, `not_in`, `prefix`, `suffix`, `contains`, `not_contains`, `example` |
| String patterns | A portable RE2 subset; unsupported syntax causes a diagnostic |
| String formats | `email`, `hostname`, `ip`, `ipv4`, `ipv6`, `uuid` |
| Bytes | `const`, `in`, `not_in`, `len`, `min_len`, `max_len`, `example` |
| Enum | `const`, `defined_only`, `in`, `not_in`, `example` |
| Repeated | `min_items`, `max_items`, `unique`, recursive `items` rules |
| Map | `min_pairs`, `max_pairs`, recursive `keys` and `values` rules |
| Any | `in`, `not_in` type URL lists |
| Duration | `const`, `in`, `not_in`, `example` |
| Timestamp | `const`, `example` |

Wrapper messages support the rules for their scalar values.
Numeric map keys use decimal string constraints. Boolean map keys use `"true"` and `"false"`.
Inverted numeric bounds retain Protovalidate's outside-range behavior.
64-bit constraints remain exact beyond the JSON integer precision limit.

## Presence and defaults

For fields with presence, `required` permits an explicit zero value.
For fields without presence, `required` rejects the zero value.
The generator resolves Edition feature settings before applying these rules.

A field without presence becomes required when its rules reject its omitted default value.
For example, an implicit string with `min_len = 1` must appear in valid emitted JSON.

`IGNORE_IF_ZERO_VALUE` skips validation for zero values on fields without presence.
It also skips zero scalar values in repeated items, map keys, and map values.
For example, an integer map key uses the JSON string `"0"` for zero.
`IGNORE_ALWAYS` also bypasses validation rules on referenced messages.
Intrinsic ProtoJSON types and ordinary oneof constraints still apply.

A message-level `oneof` ignores unset members unless a field sets its own `ignore` rule.
For example, a string length rule on one member does not require that member when another member is set.

Repeated elements and map entries are already present. Their `required` rules do not reject zero values.

## Limits

Custom CEL, predefined extensions, string byte counts, URI rules, and relative time rules remain unmapped.
Duration and timestamp ordering rules also remain unmapped.
Constraints that distinguish numeric `NullValue` values remain unmapped because ProtoJSON represents all of them as null.
Unsupported bytes rules include patterns, prefixes, suffixes, and contained byte sequences.
Byte length limits above 1,000,000 produce a diagnostic to bound regular expression size.

Floating point `unique` requires `items.float.finite` or `items.double.finite`.
Protovalidate permits duplicate NaN values, while JSON Schema `uniqueItems` rejects them.
A plain `uniqueItems` mapping would reject valid messages.

String patterns support ordinary groups, alternatives, quantifiers, character classes, and common ASCII character escapes.
The plugin rejects inline flags, lookaround, Unicode property escapes, and other syntax outside the implemented subset.
End anchors and dot expressions preserve RE2 behavior across the supported JSON Schema mapping.

Email and hostname constraints follow Protovalidate's rules through explicit patterns.
They do not depend on a validator's email or hostname format implementation.
The email rule follows the HTML email definition.

## Unmapped rules

The default `unsupported=error` policy reports the message, field, and unmapped rule.
The plugin returns a response error and emits no partial files.

`unsupported=annotate` retains the rule under `x-protovalidate-unmapped`.
Unknown fields retain their wire records as base64 metadata.
These annotations record constraints for another consumer; they do not enforce validation.

The plugin does not claim equivalence between arbitrary Protovalidate programs and JSON Schema.
