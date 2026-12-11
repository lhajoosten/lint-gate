use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Schema {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    properties: BTreeMap<String, Schema>,
    #[serde(default)]
    required: Vec<String>,
    #[serde(rename = "additionalProperties", default = "default_true")]
    additional_properties: bool,
    #[serde(default)]
    items: Option<Box<Schema>>,
    #[serde(rename = "enum", default, deserialize_with = "present_enum")]
    allowed: Option<Vec<Value>>,
    #[serde(rename = "const", default, deserialize_with = "present_value")]
    constant: Option<Value>,
}
fn present_enum<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Vec<Value>>, D::Error> {
    Vec::<Value>::deserialize(deserializer).map(Some)
}
fn present_value<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}
fn default_true() -> bool {
    true
}

impl Schema {
    pub(super) fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.kind.as_str(),
            "object" | "array" | "string" | "number" | "integer" | "boolean" | "null"
        ) {
            return Err("unsupported schema type".into());
        }
        if self
            .required
            .iter()
            .any(|key| !self.properties.contains_key(key))
        {
            return Err("required property missing from schema".into());
        }
        for (key, schema) in &self.properties {
            if !super::identity(key) {
                return Err("invalid schema property name".into());
            }
            schema.validate()?;
        }
        if let Some(items) = &self.items {
            items.validate()?;
        }
        Ok(())
    }

    pub(super) fn check(&self, value: &Value, path: &str, failures: &mut Vec<String>) {
        if !self.matches_type(value) {
            failures.push(format!("{path}: expected {}", self.kind));
            return;
        }
        if self
            .allowed
            .as_ref()
            .is_some_and(|allowed| !allowed.contains(value))
            || self
                .constant
                .as_ref()
                .is_some_and(|expected| expected != value)
        {
            failures.push(format!("{path}: value violates schema"));
        }
        if let Some(object) = value.as_object() {
            self.check_object(object, path, failures);
        }
        if let (Some(items), Some(values)) = (&self.items, value.as_array()) {
            for (index, item) in values.iter().enumerate() {
                items.check(item, &format!("{path}[{index}]"), failures);
            }
        }
    }

    fn matches_type(&self, value: &Value) -> bool {
        match self.kind.as_str() {
            "object" => value.is_object(),
            "array" => value.is_array(),
            "string" => value.is_string(),
            "number" => value.is_number(),
            "integer" => value.as_number().is_some_and(|number| {
                number.is_i64()
                    || number.is_u64()
                    || number.as_f64().is_some_and(|value| value.fract() == 0.0)
            }),
            "boolean" => value.is_boolean(),
            "null" => value.is_null(),
            _ => false,
        }
    }

    fn check_object(
        &self,
        object: &serde_json::Map<String, Value>,
        path: &str,
        failures: &mut Vec<String>,
    ) {
        for key in &self.required {
            if !object.contains_key(key) {
                failures.push(format!("{path}.{key}: required property missing"));
            }
        }
        for (key, value) in object {
            if let Some(schema) = self.properties.get(key) {
                schema.check(value, &format!("{path}.{key}"), failures);
            } else if !self.additional_properties {
                let field = if super::identity(key) {
                    key.as_str()
                } else {
                    "<invalid-field>"
                };
                failures.push(format!("{path}.{field}: unexpected property"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Schema;
    use serde_json::json;

    #[test]
    fn integer_accepts_integral_floating_point_values() {
        let schema: Schema = serde_json::from_str(r#"{"type":"integer"}"#).unwrap();
        for value in ["1", "1.0", "1e0", "-2.0"] {
            let mut failures = Vec::new();
            schema.check(&serde_json::from_str(value).unwrap(), "$", &mut failures);
            assert!(failures.is_empty(), "{value}: {failures:?}");
        }
        let mut failures = Vec::new();
        schema.check(&json!(1.5), "$", &mut failures);
        assert_eq!(failures, ["$: expected integer"]);
    }

    #[test]
    fn enum_requires_an_array_when_present() {
        assert!(serde_json::from_str::<Schema>(r#"{"type":"string"}"#).is_ok());
        assert!(serde_json::from_str::<Schema>(r#"{"type":"string","enum":["ok"]}"#).is_ok());
        assert!(serde_json::from_str::<Schema>(r#"{"type":"string","enum":null}"#).is_err());
    }
}
