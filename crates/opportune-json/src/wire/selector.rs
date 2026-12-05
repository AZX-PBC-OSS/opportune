//! The wire selector shape and its custom serde and JSON Schema implementations.

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::primitives::{FALSE_SELECTOR, MatchAll};

use super::participant::{WireParticipantKind, WireRole};

/// A boolean selector over tags, participant IDs, roles and kinds.
///
/// The wire spells a selector as the bare `true` or as an object naming exactly
/// one of `tag`, `any`, `all`, `not`, `ids`, `role` or `kind`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireSelector {
    /// Everything.
    MatchAll(MatchAll),
    /// The tag or one of its descendants.
    Tag(String),
    /// Anything at least one nested selector matches.
    Any(Vec<Self>),
    /// Everything every nested selector matches.
    All(Vec<Self>),
    /// Anything the nested selector does not match.
    Not(Box<Self>),
    /// Participants whose ID is in the list.
    Ids(Vec<String>),
    /// Participants with this role.
    Role(WireRole),
    /// Participants of this kind.
    Kind(WireParticipantKind),
}

/// The keys a selector object may name.
const SELECTOR_KEYS: &[&str] = &["tag", "any", "all", "not", "ids", "role", "kind"];

/// The sentence a selector object with no key, or with two, is rejected with.
const SELECTOR_SHAPE: &str = "a selector is `true` or an object naming exactly one of `tag`, `any`, `all`, `not`, `ids`, `role` and `kind`";

impl Serialize for WireSelector {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::MatchAll(match_all) => match_all.serialize(serializer),
            Self::Tag(tag) => one_entry(serializer, "tag", tag),
            Self::Any(selectors) => one_entry(serializer, "any", selectors),
            Self::All(selectors) => one_entry(serializer, "all", selectors),
            Self::Not(selector) => one_entry(serializer, "not", selector),
            Self::Ids(ids) => one_entry(serializer, "ids", ids),
            Self::Role(role) => one_entry(serializer, "role", role),
            Self::Kind(kind) => one_entry(serializer, "kind", kind),
        }
    }
}

/// Writes the single-key object `{ key: value }`.
fn one_entry<S: Serializer, T: Serialize + ?Sized>(
    serializer: S,
    key: &str,
    value: &T,
) -> Result<S::Ok, S::Error> {
    let mut map = serializer.serialize_map(Some(1))?;
    map.serialize_entry(key, value)?;
    map.end()
}

impl<'de> Deserialize<'de> for WireSelector {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(SelectorVisitor)
    }
}

/// Dispatches a selector on the one key its object names.
struct SelectorVisitor;

impl<'de> Visitor<'de> for SelectorVisitor {
    type Value = WireSelector;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(SELECTOR_SHAPE)
    }

    fn visit_bool<E: de::Error>(self, value: bool) -> Result<Self::Value, E> {
        if value {
            Ok(WireSelector::MatchAll(MatchAll))
        } else {
            Err(E::invalid_value(
                de::Unexpected::Bool(false),
                &FALSE_SELECTOR,
            ))
        }
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let Some(key) = map.next_key::<String>()? else {
            return Err(de::Error::custom(SELECTOR_SHAPE));
        };
        let selector = match key.as_str() {
            "tag" => WireSelector::Tag(map.next_value()?),
            "any" => WireSelector::Any(map.next_value()?),
            "all" => WireSelector::All(map.next_value()?),
            "not" => WireSelector::Not(map.next_value()?),
            "ids" => WireSelector::Ids(map.next_value()?),
            "role" => WireSelector::Role(map.next_value()?),
            "kind" => WireSelector::Kind(map.next_value()?),
            other => return Err(de::Error::unknown_field(other, SELECTOR_KEYS)),
        };
        if let Some(second) = map.next_key::<String>()? {
            return Err(de::Error::custom(format!(
                "a selector object names exactly one key, but `{second}` follows `{key}`",
            )));
        }
        Ok(selector)
    }
}

/// The schema of a selector: `true`, or an object naming exactly one key.
///
/// The forms are written by hand for the same reason the deserialiser is: the
/// key is the discriminant, and a derived schema would spell the union as seven
/// unconstrained objects rather than saying that each carries exactly one of
/// them.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for WireSelector {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "WireSelector".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        let keyed = [
            ("tag", "TagSelector", generator.subschema_for::<String>()),
            ("any", "AnySelector", generator.subschema_for::<Vec<Self>>()),
            ("all", "AllSelector", generator.subschema_for::<Vec<Self>>()),
            ("not", "NotSelector", generator.subschema_for::<Box<Self>>()),
            (
                "ids",
                "IdsSelector",
                generator.subschema_for::<Vec<String>>(),
            ),
            (
                "role",
                "RoleSelector",
                generator.subschema_for::<WireRole>(),
            ),
            (
                "kind",
                "KindSelector",
                generator.subschema_for::<WireParticipantKind>(),
            ),
        ];
        let mut forms = vec![generator.subschema_for::<MatchAll>()];
        forms.extend(
            keyed
                .into_iter()
                .map(|(key, title, value)| one_key(key, title, value)),
        );
        schemars::json_schema!({ "anyOf": forms })
    }
}

/// The schema of an object whose only key is `key`.
#[cfg(feature = "schema")]
fn one_key(key: &str, title: &str, value: schemars::Schema) -> schemars::Schema {
    let mut properties = serde_json::Map::new();
    properties.insert(key.to_owned(), value.to_value());
    // The title names the generated model for the form, so a binding builds a
    // selector as `TagSelector(tag=..)` rather than an anonymous numbered class.
    schemars::json_schema!({
        "type": "object",
        "title": title,
        "properties": properties,
        "required": [key],
        "additionalProperties": false,
    })
}
