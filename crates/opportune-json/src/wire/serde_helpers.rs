//! Shared serde and schema helpers for wire fields with null-tolerant defaults.

use serde::{Deserialize, Deserializer};

/// The schema of a field the helpers below read an explicit `null` as the default
/// of: the field's own shape plus the `null` arm beside it, with the `default` and
/// the field's prose where a reader of the bundle expects them.
///
/// Applied through `#[schemars(transform = ...)]` on the same field as the
/// `deserialize_with` that implements the null tolerance, so the bundle states the
/// contract where the parser declares it rather than in a list kept elsewhere.
/// Every annotation schemars writes beside a field's shape — its default, its
/// prose — stays at the top level, and everything else describes the value and
/// belongs to the arm a `null` is the alternative to.
#[cfg(feature = "schema")]
pub(super) fn null_as_default(schema: &mut schemars::Schema) {
    /// The keywords that annotate a field rather than describe the value it holds.
    const ANNOTATIONS: [&str; 5] = ["default", "description", "title", "deprecated", "examples"];

    let object = schema
        .as_object_mut()
        .expect("a derived field schema is an object");
    let mut annotated = serde_json::Map::new();
    let mut shape = serde_json::Map::new();
    for (keyword, value) in std::mem::take(object) {
        if ANNOTATIONS.contains(&keyword.as_str()) {
            annotated.insert(keyword, value);
        } else {
            shape.insert(keyword, value);
        }
    }
    annotated.insert(
        "anyOf".to_owned(),
        serde_json::json!([serde_json::Value::Object(shape), { "type": "null" }]),
    );
    *object = annotated;
}

/// Reads a field that defaults: an absent one and an explicit `null` both mean the
/// default, so a binding that writes every key presents the document an omission
/// does.
pub(super) fn deserialize_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
