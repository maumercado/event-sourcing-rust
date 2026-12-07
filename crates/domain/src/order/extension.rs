//! Customer-configured order extensions.
//!
//! A customer declares the extra fields their orders carry. The declaration is
//! plain data, checked on the command side. The checked result is stored in the
//! event, so replaying an order never needs the customer's configuration.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use thiserror::Error;

/// Extension data carried by an order.
pub type ExtensionFields = Map<String, Value>;

/// Type a configured field must have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FieldType {
    String,
    Number,
    Bool,
    Object,
}

/// Where a field's value comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// Always this value.
    Literal(Value),
    /// Copied from this key of the request payload.
    Payload(String),
}

/// Declaration of one extension field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldSpec {
    /// Name of the field on the order.
    pub name: String,

    /// Required type of the value.
    #[serde(rename = "type")]
    pub kind: FieldType,

    /// Whether the request must supply the value.
    #[serde(default)]
    pub required: bool,

    /// Where the value comes from.
    pub source: Source,

    /// Child fields, for objects only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldSpec>,
}

/// Which set of rules applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExtensionTrigger {
    /// The order is being created.
    Create,
    /// The client is modifying an existing order.
    Update,
}

/// A customer's extension rules.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExtensionConfig {
    /// Fields built when an order is created.
    #[serde(default)]
    pub on_create: Vec<FieldSpec>,

    /// Fields a client may change afterwards.
    #[serde(default)]
    pub on_update: Vec<FieldSpec>,
}

/// Problems with a configuration or with the data sent against it.
#[derive(Debug, Error, PartialEq)]
pub enum ExtensionError {
    /// The configuration declares a name twice.
    #[error("Field '{path}' is declared twice")]
    DuplicateField { path: String },

    /// An object field has no children, or a scalar field has some.
    #[error("Field '{path}': only objects take child fields, and they need at least one")]
    InvalidChildren { path: String },

    /// A required value was not sent.
    #[error("Field '{path}' is required")]
    MissingRequired { path: String },

    /// A value has the wrong type.
    #[error("Field '{path}' expected {expected:?} but got {got}")]
    WrongType {
        path: String,
        expected: FieldType,
        got: &'static str,
    },

    /// A value was sent that no rule reads.
    #[error("Field '{path}' is not configured for this request")]
    UnknownField { path: String },
}

impl ExtensionConfig {
    /// Catches mistakes that would be the same for every order.
    pub fn validate(&self) -> Result<(), ExtensionError> {
        validate_specs(&self.on_create, "")?;
        validate_specs(&self.on_update, "")
    }

    /// Checks `payload` against the rules and returns the fields to record.
    pub fn build(
        &self,
        trigger: ExtensionTrigger,
        payload: &ExtensionFields,
    ) -> Result<ExtensionFields, ExtensionError> {
        let specs = match trigger {
            ExtensionTrigger::Create => &self.on_create,
            ExtensionTrigger::Update => &self.on_update,
        };
        build_fields(specs, payload, "")
    }
}

/// Merges `changes` into `target`. Objects merge key by key, anything else is
/// replaced.
pub fn merge_extension(target: &mut ExtensionFields, changes: ExtensionFields) {
    for (key, value) in changes {
        match (target.get_mut(&key), value) {
            (Some(Value::Object(current)), Value::Object(changes)) => {
                merge_extension(current, changes);
            }
            (_, value) => {
                target.insert(key, value);
            }
        }
    }
}

fn validate_specs(specs: &[FieldSpec], prefix: &str) -> Result<(), ExtensionError> {
    for (index, spec) in specs.iter().enumerate() {
        let path = join(prefix, &spec.name);

        if specs[..index].iter().any(|other| other.name == spec.name) {
            return Err(ExtensionError::DuplicateField { path });
        }
        if (spec.kind == FieldType::Object) == spec.fields.is_empty() {
            return Err(ExtensionError::InvalidChildren { path });
        }
        validate_specs(&spec.fields, &path)?;

        if let Source::Literal(value) = &spec.source {
            check_value(spec, value, &path)?;
        }
    }
    Ok(())
}

fn build_fields(
    specs: &[FieldSpec],
    input: &ExtensionFields,
    prefix: &str,
) -> Result<ExtensionFields, ExtensionError> {
    // Nothing the client sends is dropped silently.
    let is_read = |key: &String| {
        specs
            .iter()
            .any(|spec| matches!(&spec.source, Source::Payload(source) if source == key))
    };
    if let Some(key) = input.keys().find(|key| !is_read(key)) {
        return Err(ExtensionError::UnknownField {
            path: join(prefix, key),
        });
    }

    let mut built = ExtensionFields::new();
    for spec in specs {
        let path = join(prefix, &spec.name);
        let value = match &spec.source {
            Source::Literal(value) => value,
            Source::Payload(key) => match input.get(key) {
                Some(value) => value,
                None if spec.required => return Err(ExtensionError::MissingRequired { path }),
                None => continue,
            },
        };
        built.insert(spec.name.clone(), check_value(spec, value, &path)?);
    }
    Ok(built)
}

fn check_value(spec: &FieldSpec, value: &Value, path: &str) -> Result<Value, ExtensionError> {
    match (spec.kind, value) {
        (FieldType::String, Value::String(_))
        | (FieldType::Number, Value::Number(_))
        | (FieldType::Bool, Value::Bool(_)) => Ok(value.clone()),
        (FieldType::Object, Value::Object(inner)) => {
            Ok(Value::Object(build_fields(&spec.fields, inner, path)?))
        }
        _ => Err(ExtensionError::WrongType {
            path: path.to_string(),
            expected: spec.kind,
            got: json_type(value),
        }),
    }
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}.{name}")
    }
}

fn json_type(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config() -> ExtensionConfig {
        serde_json::from_value(json!({
            "on_create": [
                { "name": "po_number", "type": "string", "required": true, "source": { "payload": "po" } },
                { "name": "channel", "type": "string", "source": { "literal": "web" } }
            ],
            "on_update": [
                { "name": "shipping", "type": "object", "source": { "payload": "shipping" }, "fields": [
                    { "name": "carrier", "type": "string", "source": { "payload": "carrier" } },
                    { "name": "tracking", "type": "string", "source": { "payload": "tracking" } }
                ] }
            ]
        }))
        .unwrap()
    }

    fn object(value: Value) -> ExtensionFields {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn builds_payload_and_literal_fields() {
        let built = config()
            .build(ExtensionTrigger::Create, &object(json!({ "po": "P-1" })))
            .unwrap();

        assert_eq!(
            built,
            object(json!({ "po_number": "P-1", "channel": "web" }))
        );
    }

    #[test]
    fn rejects_missing_required_field() {
        let result = config().build(ExtensionTrigger::Create, &ExtensionFields::new());

        assert_eq!(
            result,
            Err(ExtensionError::MissingRequired {
                path: "po_number".into()
            })
        );
    }

    #[test]
    fn reports_the_full_path_of_a_wrong_type() {
        let result = config().build(
            ExtensionTrigger::Update,
            &object(json!({ "shipping": { "carrier": 5 } })),
        );

        assert_eq!(
            result,
            Err(ExtensionError::WrongType {
                path: "shipping.carrier".into(),
                expected: FieldType::String,
                got: "number"
            })
        );
    }

    #[test]
    fn rejects_values_no_rule_reads() {
        // po is set on create only, so an update may not touch it
        let result = config().build(ExtensionTrigger::Update, &object(json!({ "po": "P-2" })));

        assert_eq!(
            result,
            Err(ExtensionError::UnknownField { path: "po".into() })
        );
    }

    #[test]
    fn merge_keeps_untouched_object_keys() {
        let mut current = object(json!({ "shipping": { "carrier": "DHL", "tracking": "T1" } }));

        merge_extension(
            &mut current,
            object(json!({ "shipping": { "tracking": "T2" } })),
        );

        assert_eq!(
            current,
            object(json!({ "shipping": { "carrier": "DHL", "tracking": "T2" } }))
        );
    }

    #[test]
    fn validate_rejects_bad_configurations() {
        let duplicate = json!({ "on_create": [
            { "name": "a", "type": "string", "source": { "payload": "a" } },
            { "name": "a", "type": "string", "source": { "payload": "b" } }
        ] });
        let empty_object = json!({ "on_create": [
            { "name": "a", "type": "object", "source": { "payload": "a" } }
        ] });
        let bad_literal = json!({ "on_update": [
            { "name": "a", "type": "bool", "source": { "literal": "yes" } }
        ] });

        for config in [duplicate, empty_object, bad_literal] {
            let config: ExtensionConfig = serde_json::from_value(config).unwrap();
            assert!(config.validate().is_err());
        }
        assert!(self::config().validate().is_ok());
    }
}
