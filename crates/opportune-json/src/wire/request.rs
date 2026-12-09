//! Wire shapes for search and confirmation requests, goals, proposals, ranges
//! queries and limits.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use super::WireSpan;
use super::participant::{WireCalendarSpec, WireOccurrence, WireParticipant};
use super::rules::WireRule;
use super::selector::WireSelector;
use super::serde_helpers::deserialize_null_default;
#[cfg(feature = "schema")]
use super::serde_helpers::null_as_default;

/// A request to search for availability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireRequest {
    /// The current instant, which the wire rounds up to the next minute.
    pub now: String,
    /// What is being booked.
    pub goal: WireGoal,
    /// Everyone the request knows about.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub participants: Vec<WireParticipant>,
    /// The final rule list.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub rules: Vec<WireRule>,
    /// The caller's bookings and sessions.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub occurrences: Vec<WireOccurrence>,
    /// The caller's event keys for the events it is moving, which the engine
    /// ignores wherever an existing event would otherwise block time, trigger
    /// `rest` activity or count toward a cap.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "deserialize_null_default"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub exclude_event_keys: Vec<String>,
    /// Named working calendars, by name.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub calendars: BTreeMap<String, WireCalendarSpec>,
    /// The weight each participant's assignment carries, by participant ID.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub weights: BTreeMap<String, i32>,
    /// The maximum number of offers to return, or absent for the engine's default.
    ///
    /// Zero is a valid limit: the answer holds no offers, but still reports the
    /// whole search window's date counts, warnings and exclusions, and its
    /// `next_cursor` resumes at the first bookable start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<u64>,
    /// Whether to report why candidate starts were not offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explain: Option<WireExplain>,
    /// The opaque cursor a previous answer's `next_cursor` returned, or absent to
    /// start at the beginning of the search.
    ///
    /// A cursor continues the same search rather than narrowing it: the answer
    /// keeps reporting the whole search window's dates, warnings and exclusions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

/// How much exclusion detail a search returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireExplain {
    /// The maximum number of reasons returned across every excluded start.
    pub limit: u64,
}

/// What is being booked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireGoal {
    /// The parts of the booking. Version 1 requires exactly one.
    pub parts: Vec<WirePart>,
    /// The grid candidate starts are drawn from, or absent for the default grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grid: Option<WireGrid>,
    /// Caller-supplied candidate start instants, instead of a grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub candidates: Option<Vec<String>>,
    /// The range of starts to consider.
    pub search_window: WireSpan,
    /// The event zone.
    pub zone: String,
    /// The zone offers are grouped by date in, or absent for the event zone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_zone: Option<String>,
}

/// A local clock grid of candidate starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireGrid {
    /// The step between candidate local minutes.
    pub step: String,
    /// The local minute each day's grid is anchored on, or absent for `00:00`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anchor: Option<String>,
    /// The zone the grid's clock is read in, or absent for the event zone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<String>,
}

/// One event within a goal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WirePart {
    /// The part's ID, or absent for `main`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// What is being booked.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub tags: Vec<String>,
    /// The length of the event.
    pub duration: String,
    /// The terms that decide who can take it.
    pub requirement: WireRequirement,
    /// Travel the new booking needs, or absent for none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel: Option<WireTravel>,
}

/// Who can take a part: every named term, filled by distinct hosts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireRequirement {
    /// The terms every booking must satisfy.
    pub all: Vec<WireTerm>,
}

/// One clause of a requirement.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireTerm {
    /// One named host.
    Person(PersonTerm),
    /// At least a count of hosts among the participants a selector matches.
    AtLeast(AtLeastTerm),
}

/// A term filled by the participant with this ID.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct PersonTerm {
    /// The participant's ID.
    pub person: String,
}

/// A term needing a count of hosts among the participants a selector matches.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct AtLeastTerm {
    /// How many hosts the term needs.
    pub at_least: u32,
    /// Which participants can fill it.
    pub of: WireSelector,
}

/// Travel the new booking needs, in each direction, with per-participant
/// overrides.
///
/// A direction the document leaves out, or writes as `null`, is no travel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireTravel {
    /// Travel needed before the event, for participants without an override.
    /// Absent or `null` means no travel.
    #[serde(
        default = "default_travel_duration",
        deserialize_with = "deserialize_travel_duration"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub before: String,
    /// Travel needed after the event, for participants without an override.
    /// Absent or `null` means no travel.
    #[serde(
        default = "default_travel_duration",
        deserialize_with = "deserialize_travel_duration"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub after: String,
    /// Per-participant travel, keyed by participant ID.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub by_participant: BTreeMap<String, WireParticipantTravel>,
}

/// One participant's travel, replacing the part's travel in both directions.
///
/// An entry replaces both directions for its participant: a direction the entry
/// leaves out, or writes as `null`, is no travel, not the part's `before` or
/// `after`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireParticipantTravel {
    /// Travel needed before the event. Absent or `null` means no travel.
    #[serde(
        default = "default_travel_duration",
        deserialize_with = "deserialize_travel_duration"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub before: String,
    /// Travel needed after the event. Absent or `null` means no travel.
    #[serde(
        default = "default_travel_duration",
        deserialize_with = "deserialize_travel_duration"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub after: String,
}

/// The duration a travel field carries when the document leaves it out.
const ZERO_TRAVEL_DURATION: &str = "0m";

/// The duration a travel field holds when the document leaves it out: none.
fn default_travel_duration() -> String {
    ZERO_TRAVEL_DURATION.to_owned()
}

/// Reads a travel duration that defaults to none.
fn deserialize_travel_duration<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<String, D::Error> {
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_else(default_travel_duration))
}

/// A booking a caller proposes to confirm.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireProposal {
    /// One proposed event per goal part.
    pub events: Vec<WireProposalEvent>,
}

/// One event of a [`WireProposal`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireProposalEvent {
    /// The goal part's ID.
    pub part: String,
    /// The proposed start.
    pub start: String,
    /// The hosts to assign, one list per term.
    pub assignment: Vec<Vec<String>>,
}

/// What is being booked at confirmation: its parts and its event zone.
///
/// A confirmation carries none of the fields only a search reads, so it has no
/// search window, grid, candidate list or display zone for the engine to ignore.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireSlotCheckGoal {
    /// The parts of the booking. Version 1 requires exactly one.
    pub parts: Vec<WirePart>,
    /// The event zone.
    pub zone: String,
}

/// A request to confirm one proposed booking.
///
/// It carries what confirmation reads and nothing a search would: the goal, the
/// proposal, and the participants, rules, occurrences, excluded event keys and
/// calendars the check depends on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireSlotCheckRequest {
    /// The current instant, which the wire rounds up to the next minute.
    pub now: String,
    /// What is being booked.
    pub goal: WireSlotCheckGoal,
    /// The booking proposed for confirmation.
    pub proposal: WireProposal,
    /// Everyone the request knows about.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub participants: Vec<WireParticipant>,
    /// The final rule list.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub rules: Vec<WireRule>,
    /// The caller's bookings and sessions.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub occurrences: Vec<WireOccurrence>,
    /// The caller's event keys for the events it is moving, which the engine
    /// ignores wherever an existing event would otherwise block time, trigger
    /// `rest` activity or count toward a cap.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "deserialize_null_default"
    )]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub exclude_event_keys: Vec<String>,
    /// Named working calendars, by name.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub calendars: BTreeMap<String, WireCalendarSpec>,
}

/// What calendar and occurrence data a request needs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireRangesQuery {
    /// The current instant, which the wire rounds up to the next minute.
    pub now: String,
    /// What is being booked.
    pub goal: WireGoal,
    /// The final rule list.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub rules: Vec<WireRule>,
    /// The participants, without their calendars.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub participants: Vec<WireParticipant>,
}

/// Configurable caps on request size.
///
/// Every field is optional: an absent field — or an explicit `null`, which a
/// binding that writes every key emits — is the engine's default for that cap,
/// `Limits::default`. Writing a `Limits` back out states all ten, so one
/// document carries the engine's whole configuration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireLimits {
    /// Maximum number of participants in one request, or absent for the engine
    /// default.
    #[serde(default)]
    pub max_participants: Option<u64>,
    /// Maximum number of blocks per participant, or absent for the engine
    /// default.
    #[serde(default)]
    pub max_blocks_per_participant: Option<u64>,
    /// Maximum search-window length in days, or absent for the engine default.
    ///
    /// A day count is already `u32` in the domain and no pointer width is
    /// involved, so it is read as one here too: a larger value is rejected rather
    /// than saturated into a limit no calendar could satisfy.
    #[serde(default)]
    pub max_search_window_days: Option<u32>,
    /// Maximum number of candidate starts in one search, or absent for the engine
    /// default.
    #[serde(default)]
    pub max_candidate_starts: Option<u64>,
    /// Maximum `explain.limit` a request may ask for, or absent for the engine
    /// default.
    #[serde(default)]
    pub max_explain_limit: Option<u64>,
    /// Maximum number of rules in one request, or absent for the engine default.
    #[serde(default)]
    pub max_rules: Option<u64>,
    /// Maximum number of occurrences in one request, or absent for the engine
    /// default.
    #[serde(default)]
    pub max_occurrences: Option<u64>,
    /// Maximum number of host slots one requirement may ask for, and the number of
    /// terms it may name, or absent for the engine default.
    #[serde(default)]
    pub max_requirement_slots: Option<u64>,
    /// Maximum length of a booking, a booking or block's travel or a clearance in
    /// minutes, or absent for the engine default.
    #[serde(default)]
    pub max_duration_minutes: Option<u32>,
    /// Maximum number of zone periods one participant may carry, or absent for the
    /// engine default.
    #[serde(default)]
    pub max_zone_periods_per_participant: Option<u64>,
}
