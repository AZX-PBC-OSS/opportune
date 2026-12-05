//! Wire shapes for rules and their kind-specific parameters.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::primitives::MatchAll;

use super::WireSpan;
use super::participant::WireRole;
use super::selector::WireSelector;
use super::serde_helpers::deserialize_null_default;
#[cfg(feature = "schema")]
use super::serde_helpers::null_as_default;

/// One rule: an ID, which participants it constrains, which bookings it applies
/// to, and the kind-specific parameters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireRule {
    /// When bookings may happen.
    Window(WindowRule),
    /// When bookings may not happen.
    Blackout(BlackoutRule),
    /// The gaps the new booking needs between meetings.
    Clearance(ClearanceRule),
    /// How soon and how far ahead a booking may start.
    LeadTime(LeadTimeRule),
    /// How statuses and tags affect availability.
    StatusPolicy(StatusPolicyRule),
    /// A late finish blocks an early start.
    Rest(RestRule),
    /// A limit on how much of a period may be booked.
    Cap(CapRule),
}

/// The default `who`: every host.
fn default_who() -> WireSelector {
    WireSelector::Role(WireRole::Host)
}

/// The default `when`: every booking.
fn default_when() -> WireSelector {
    WireSelector::MatchAll(MatchAll)
}

/// Reads a rule's `who`, which defaults to every host.
fn deserialize_who<'de, D: Deserializer<'de>>(deserializer: D) -> Result<WireSelector, D::Error> {
    Ok(Option::<WireSelector>::deserialize(deserializer)?.unwrap_or_else(default_who))
}

/// Reads a rule's `when`, which defaults to every booking.
fn deserialize_when<'de, D: Deserializer<'de>>(deserializer: D) -> Result<WireSelector, D::Error> {
    Ok(Option::<WireSelector>::deserialize(deserializer)?.unwrap_or_else(default_when))
}

/// A `window` rule: when bookings may happen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WindowRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The window specification.
    pub params: WindowParams,
}

/// The parameters of a `window` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WindowParams {
    /// `participant`, `event`, or an IANA zone name.
    pub zone: String,
    /// The hours each day key shares, keyed by a weekday list or range.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub weekly: BTreeMap<String, Vec<String>>,
    /// Hours that override the weekly ones, keyed by a date or date range.
    #[serde(default, deserialize_with = "deserialize_null_default")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub dates: BTreeMap<String, Vec<String>>,
}

/// A `blackout` rule: when bookings may not happen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BlackoutRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The blackout specification.
    pub params: BlackoutParams,
}

/// The parameters of a `blackout` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct BlackoutParams {
    /// `participant`, `event`, or an IANA zone name.
    pub zone: String,
    /// Local date-time spans inside which nothing may be booked.
    pub spans: Vec<WireSpan>,
}

/// A `clearance` rule: the gaps a booking needs between itself and other events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ClearanceRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The clearance parameters.
    pub params: ClearanceParams,
}

/// The parameters of a `clearance` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct ClearanceParams {
    /// The gap the booking needs before it.
    pub before: String,
    /// The gap the booking needs after it.
    pub after: String,
    /// The least gap between any two events.
    pub min_gap: String,
}

/// A `lead_time` rule: how soon and how far ahead a booking may start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LeadTimeRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The lead-time parameters.
    pub params: LeadTimeParams,
}

/// The parameters of a `lead_time` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct LeadTimeParams {
    /// The minimum notice, measured from the booking's occupied start.
    pub min: String,
    /// The latest start allowed, or absent for none beyond the search window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<WireLeadTimeMax>,
}

/// A `lead_time` maximum: how far ahead a start may be.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireLeadTimeMax {
    /// At most `now` plus a duration.
    Duration(DurationMax),
    /// At most a count of calendar days after today.
    Days(DaysMax),
    /// At most the n-th working day after today, on a named calendar.
    WorkingDays(WorkingDaysMax),
    /// At most this local date in the event zone.
    Date(DateMax),
}

/// A `lead_time` maximum written as a duration.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DurationMax {
    /// How far ahead a start may be.
    pub duration: String,
}

/// A `lead_time` maximum written as a count of calendar days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DaysMax {
    /// How many calendar days after today a start may fall on.
    pub days: u32,
}

/// A `lead_time` maximum written as a count of working days on a calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WorkingDaysMax {
    /// How many working days after today remain inside the horizon.
    pub working_days: u32,
    /// The request calendar that decides which days are working days.
    pub calendar: String,
}

/// A `lead_time` maximum written as a date in the event zone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct DateMax {
    /// The last local date a start may fall on.
    pub date: String,
}

/// A `status_policy` rule: how statuses and tags affect availability.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatusPolicyRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The policy parameters.
    pub params: StatusPolicyParams,
}

/// The parameters of a `status_policy` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct StatusPolicyParams {
    /// The entries, in the order the caller wrote them.
    pub entries: Vec<WireStatusPolicyEntry>,
}

/// One status-policy entry: what it matches and what it decides.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireStatusPolicyEntry {
    /// The block status this entry matches, if it matches on status.
    ///
    /// Unlike a block's `status`, this one is a closed set. A block's status is
    /// provider data, where an unrecognised value has to fail safe toward busy;
    /// an entry is caller-authored configuration, where an unrecognised value is
    /// a mistake. Reading one as `busy` would turn an entry meant to ignore one
    /// kind of event into one that ignores every busy block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<WireStatus>,
    /// The tag selector this entry matches, if it matches on tags.
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub matched: Option<WireSelector>,
    /// What happens to a block the entry matches.
    pub effect: WireStatusEffect,
}

/// The statuses a status-policy entry may name.
///
/// A block's status is read as an open string, because a provider may report a
/// value this layer has never seen and `busy` is the safe reading of it. An entry
/// is the caller's own configuration, so a value outside this set is rejected
/// where it is written rather than silently matched against something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireStatus {
    /// Ignored by default: the participant is available.
    Free,
    /// Blocks by default.
    Tentative,
    /// Blocks by default.
    Busy,
}

/// What a matching status-policy entry does to a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireStatusEffect {
    /// The block is ignored.
    Ignore,
    /// The block blocks.
    Block,
}

/// A `rest` rule: a late finish blocks an early start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The rest parameters.
    pub params: RestParams,
}

/// The parameters of a `rest` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct RestParams {
    /// The local time from which a finish counts as late.
    pub late_after: String,
    /// The local time before which a start counts as early.
    pub not_before: String,
}

/// A `cap` rule: a limit on how much of a civil period may be booked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CapRule {
    /// The rule's ID. A rule whose `who` names explicit participant IDs may
    /// share it with a rule whose explicit IDs are disjoint; a rule with no such
    /// bound claims the ID for every participant, so no other rule may use it.
    pub id: String,
    /// Which participants the rule constrains, or every host by default.
    #[serde(default = "default_who", deserialize_with = "deserialize_who")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub who: WireSelector,
    /// Which bookings it applies to, or all of them by default.
    #[serde(default = "default_when", deserialize_with = "deserialize_when")]
    #[cfg_attr(feature = "schema", schemars(transform = null_as_default))]
    pub when: WireSelector,
    /// The cap parameters.
    pub params: CapParams,
}

/// The parameters of a `cap` rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct CapParams {
    /// Which events the cap measures, matched against their tags.
    pub count: WireSelector,
    /// Whether events or their minutes count.
    pub measure: WireCapMeasure,
    /// The most the period may hold.
    pub limit: u32,
    /// The civil period a bucket covers.
    pub period: WireCapPeriod,
    /// Whether the limit applies to each participant or to the pool together.
    pub per: WireCapPer,
    /// The zone the bucket labels are read in.
    pub zone: String,
    /// The weekday a week bucket starts on, or absent for Monday.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub week_starts: Option<String>,
}

/// What a `cap` measures.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireCapMeasure {
    /// Each matching event counts once.
    Count,
    /// Each matching event contributes its own duration.
    Minutes,
}

/// The civil period a `cap` bucket covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireCapPeriod {
    /// One civil day.
    Day,
    /// Seven civil days from the configured weekday.
    Week,
    /// One civil month.
    Month,
}

/// Whether a `cap` limits each participant or the pool together.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub enum WireCapPer {
    /// Each participant in `who` is limited on their own.
    Each,
    /// The participants in `who` are limited together.
    Pooled,
}
