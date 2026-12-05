//! Wire shapes for participants, calendar blocks, occurrences and working calendars.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::WireSpan;
#[cfg(doc)]
use super::rules::WireStatus;
use super::serde_helpers::deserialize_null_default;
#[cfg(feature = "schema")]
use super::serde_helpers::null_as_default;

/// A participant's role in a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireRole {
    /// A participant assigned to bookings through the requirement.
    Host,
    /// A participant who must be free for every offer but is never assigned.
    Attendee,
}

/// Whether a participant is a person or a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireParticipantKind {
    /// A person.
    Person,
    /// A room, a vehicle or a piece of equipment.
    Resource,
}

/// One participant and what is already on their calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireParticipant {
    /// The participant's opaque, stable ID.
    pub id: String,
    /// Person or resource, or absent for a person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<WireParticipantKind>,
    /// Host or attendee, or absent for a host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<WireRole>,
    /// Everything the participant is tagged with.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub tags: Vec<String>,
    /// The participant's home zone.
    pub zone: String,
    /// Spans in other zones.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub zone_periods: Vec<WireZonePeriod>,
    /// The participant's blocks, or absent when no calendar was supplied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub calendar: Option<Vec<WireBlock>>,
}

/// A span of instants during which a participant is in another zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireZonePeriod {
    /// The zone the participant is in during the period.
    pub zone: String,
    /// The first instant of the period.
    pub from: String,
    /// One past the last instant of the period.
    pub until: String,
}

/// How a block affects availability.
///
/// A block's status comes from a provider, so a document may hold a value this
/// layer has never seen: [`WireBlockStatus`]'s deserializer accepts any string,
/// and the converter reads any unrecognized value as `busy` (fail-closed). Its
/// schema is therefore an open string too, so a model generated from the schema
/// accepts a provider's own vocabulary instead of rejecting the document a real
/// calendar produced. A status-policy entry is caller-authored and takes the
/// closed [`WireStatus`] set instead.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WireBlockStatus(String);

impl WireBlockStatus {
    /// The status as the document wrote it.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for WireBlockStatus {
    fn from(status: &str) -> Self {
        Self(status.to_owned())
    }
}

impl Serialize for WireBlockStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for WireBlockStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self)
    }
}

/// States that a status is any string a provider sent, which the deserialiser
/// above reads and the converter fails safe on.
#[cfg(feature = "schema")]
impl schemars::JsonSchema for WireBlockStatus {
    fn inline_schema() -> bool {
        // Inlined so a document's `status` property carries the string directly,
        // rather than pointing at a definition a model generator has to name.
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        "WireBlockStatus".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({ "type": "string" })
    }
}

/// One span on a participant's calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireBlock {
    /// The block's start and end instants, which round outward.
    pub span: WireSpan,
    /// How the block affects availability. A provider may report a status this
    /// crate does not know, and an unrecognised value reads as `busy`; absent
    /// means `busy`.
    #[serde(default = "default_status", deserialize_with = "deserialize_status")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub status: WireBlockStatus,
    /// Whether the source marked the block all day.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub all_day: bool,
    /// Everything the block is tagged with.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub tags: Vec<String>,
    /// The caller's ID for the event this block is one instance of.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_key: Option<String>,
    /// Travel the caller computed to reach the block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel_before: Option<String>,
    /// Travel the caller computed to leave the block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel_after: Option<String>,
}

/// The status a block carries when the document does not say.
fn default_status() -> WireBlockStatus {
    WireBlockStatus("busy".to_owned())
}

/// Reads a block's `status`, which defaults to `busy`.
fn deserialize_status<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<WireBlockStatus, D::Error> {
    Ok(Option::<WireBlockStatus>::deserialize(deserializer)?.unwrap_or_else(default_status))
}

/// One event the caller can identify, already expanded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireOccurrence {
    /// The caller's ID for this event instance.
    pub event_key: String,
    /// When the event happens.
    pub span: WireSpan,
    /// Everything the event is tagged with.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub tags: Vec<String>,
    /// The participants the event involves.
    pub participants: Vec<String>,
}

/// A named working calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireCalendarSpec {
    /// The zone the calendar's civil dates are read in.
    pub zone: String,
    /// The weekdays the calendar works, written as day keys such as `mon-fri` or
    /// `mon,wed`.
    ///
    /// A count of working days needs a calendar that works at least one weekday:
    /// an absent list is the day-list syntax's spelling of "no working day",
    /// which the engine rejects with `working_days_empty`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub working_days: Option<String>,
    /// Dates that are not worked whatever the weekday.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub holidays: Vec<String>,
}
