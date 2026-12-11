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
    #[serde(default, deserialize_with = "present")]
    items: Option<Box<Schema>>,
    #[serde(rename = "enum", default, deserialize_with = "present")]
    allowed: Option<Vec<Value>>,
    #[serde(rename = "const", default, deserialize_with = "present")]
    constant: Option<Value>,
}
fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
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
            .is_some_and(|allowed| !allowed.iter().any(|entry| schema_equal(entry, value)))
            || self
                .constant
                .as_ref()
                .is_some_and(|expected| !schema_equal(expected, value))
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

pub(super) fn schema_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => numbers_equal(left, right),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| schema_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, value)| {
                    right
                        .get(key)
                        .is_some_and(|other| schema_equal(value, other))
                })
        }
        _ => left == right,
    }
}

fn numbers_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
    if left == right {
        return true;
    }
    match (left.as_f64(), right.as_f64()) {
        (Some(left_float), Some(_)) if left.is_f64() && !right.is_f64() => {
            float_matches_integer(left_float, right)
        }
        (Some(_), Some(right_float)) if right.is_f64() && !left.is_f64() => {
            float_matches_integer(right_float, left)
        }
        _ => false,
    }
}

fn float_matches_integer(value: f64, integer: &serde_json::Number) -> bool {
    if value.fract() != 0.0 {
        return false;
    }
    if let Some(expected) = integer.as_i64() {
        return (i64::MIN as f64..-(i64::MIN as f64)).contains(&value) && value as i64 == expected;
    }
    integer.as_u64().is_some_and(|expected| {
        (0.0..18_446_744_073_709_551_616.0).contains(&value) && value as u64 == expected
    })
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

    #[test]
    fn items_requires_a_schema_when_present() {
        assert!(serde_json::from_str::<Schema>(r#"{"type":"array"}"#).is_ok());
        assert!(
            serde_json::from_str::<Schema>(r#"{"type":"array","items":{"type":"string"}}"#).is_ok()
        );
        assert!(serde_json::from_str::<Schema>(r#"{"type":"array","items":null}"#).is_err());
        assert!(
            serde_json::from_str::<Schema>(
                r#"{"type":"object","properties":{"bad":{"type":"array","items":null}}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn explicit_null_const_remains_a_constraint() {
        let schema: Schema = serde_json::from_str(r#"{"type":"null","const":null}"#).unwrap();
        assert!(matches!(schema.constant, Some(serde_json::Value::Null)));
        let mut failures = Vec::new();
        schema.check(&serde_json::Value::Null, "$", &mut failures);
        assert!(failures.is_empty());
        let schema: Schema = serde_json::from_str(r#"{"type":"string","const":null}"#).unwrap();
        schema.check(&json!("other"), "$", &mut failures);
        assert_eq!(failures, ["$: value violates schema"]);
    }

    #[test]
    fn numeric_enum_and_const_compare_mathematically_at_any_depth() {
        let schema: Schema = serde_json::from_str(
            r#"{"type":"object","const":{"values":[1,{"amount":2}]} ,"enum":[{"values":[1,{"amount":2}]}]}"#,
        )
        .unwrap();
        let value = serde_json::from_str(r#"{"values":[1.0,{"amount":2e0}]}"#).unwrap();
        let mut failures = Vec::new();
        schema.check(&value, "$", &mut failures);
        assert!(failures.is_empty(), "{failures:?}");
        let value = serde_json::from_str(r#"{"values":[1.5,{"amount":2}]}"#).unwrap();
        schema.check(&value, "$", &mut failures);
        assert_eq!(failures, ["$: value violates schema"]);
    }

    #[test]
    fn numeric_comparison_does_not_round_distinct_large_integers() {
        let integer = json!(9_007_199_254_740_993_u64);
        let rounded_float =
            serde_json::from_str::<serde_json::Value>("9007199254740992.0").unwrap();
        assert!(!super::schema_equal(&integer, &rounded_float));
        assert!(!super::schema_equal(
            &json!(u64::MAX),
            &json!(18_446_744_073_709_551_616.0)
        ));
    }
}
