//! Wire shapes for search responses, slot checks, diagnostics and required ranges.

use serde::{Deserialize, Serialize};

use super::WireSpan;

/// What a search returns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireResponse {
    /// The bookable times, in start order.
    pub offers: Vec<WireOffer>,
    /// Every civil date the search window touches, with its offer count.
    pub dates: Vec<WireDateCount>,
    /// Whether the offer limit cut the list short.
    pub truncated: bool,
    /// The cursor that resumes the search after this page, or absent when the list
    /// is whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// The candidate starts that were not offered.
    pub excluded: Vec<WireExcluded>,
    /// Whether the explanation limit cut the exclusion list short.
    pub excluded_truncated: bool,
    /// Request warnings.
    pub warnings: Vec<WireDiagnostic>,
    /// The versions the answer was produced from.
    pub meta: WireMeta,
}

/// One bookable time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireOffer {
    /// One event per goal part.
    pub events: Vec<WireOfferEvent>,
    /// What the caller should know about the offer.
    pub flags: Vec<String>,
}

/// One booked event: its part, its span, the civil dates it falls on, who could
/// take it and who was chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireOfferEvent {
    /// The goal part's ID.
    pub part: String,
    /// The booking's start.
    pub start: String,
    /// The booking's end.
    pub end: String,
    /// The civil date the booking starts on in the goal's event zone, as
    /// `YYYY-MM-DD`.
    pub event_date: String,
    /// The civil date the booking starts on in the goal's display zone, as
    /// `YYYY-MM-DD`.
    pub display_date: String,
    /// Who could fill each term, one list per term.
    pub eligible: Vec<Vec<String>>,
    /// The chosen assignment, one list per term.
    pub assignment: Vec<Vec<String>>,
    /// Travel every participant the booking needs occupies.
    pub reserve: Vec<WireReserveSpan>,
}

/// One span of time the caller should hold on a participant's calendar.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireReserveSpan {
    /// The participant to hold it for.
    pub participant: String,
    /// What the hold is for.
    pub kind: String,
    /// The span to hold.
    pub span: WireSpan,
}

/// How many offers fall on one civil date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireDateCount {
    /// The date in the display zone.
    pub date: String,
    /// How many offers start on it.
    pub offers: u64,
}

/// One candidate start that was not offered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireExcluded {
    /// The start that was not offered.
    pub start: String,
    /// The goal part the start belonged to.
    pub part: String,
    /// Why the start was not offered.
    pub reasons: Vec<WireReason>,
}

/// One reason a participant cannot take a candidate start.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireReason {
    /// The participant the reason applies to, or absent for a start-level reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub participant: Option<String>,
    /// Why the start was excluded.
    pub code: String,
    /// The rule that produced the exclusion, when an explicit rule applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// The event key of the block that caused the exclusion, when a block did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_key: Option<String>,
    /// The tags of the block that caused the exclusion, when a block did.
    pub tags: Vec<String>,
    /// The structured parameters the code carries, when it carries any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<WireReasonParams>,
}

/// The structured parameters a [`WireReason`] carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireReasonParams {
    /// How much the bucket holds before the booking's contribution.
    pub used: u64,
    /// The cap's limit.
    pub limit: u32,
    /// The bucket a cap was measured over.
    pub bucket: String,
}

/// One validation finding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireDiagnostic {
    /// The stable, machine-readable code.
    pub code: String,
    /// The human-readable message.
    pub message: String,
    /// The RFC 6901 pointer of the request field this finding is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// The versions an answer was produced from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireMeta {
    /// The engine's version.
    pub engine: String,
    /// The schema version of the response shape.
    pub schema: u32,
    /// The time zone database's version.
    pub tzdb: String,
}

/// What `validate` found in a request.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireDiagnostics {
    /// Everything that makes the request impossible.
    pub errors: Vec<WireDiagnostic>,
    /// Everything the caller should know that does not make it impossible.
    pub warnings: Vec<WireDiagnostic>,
}

/// The answer to checking one proposed booking.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireSlotCheck {
    /// Whether the booking can be made as proposed.
    pub valid: bool,
    /// Every reason the booking fails.
    pub reasons: Vec<WireReason>,
    /// What the caller should know that does not make it invalid.
    pub flags: Vec<String>,
    /// Travel every participant the booking needs occupies.
    pub reserve: Vec<WireReserveSpan>,
    /// The request's validation warnings.
    pub warnings: Vec<WireDiagnostic>,
    /// The versions the answer was produced from.
    pub meta: WireMeta,
}

/// One UTC envelope of data a request needs.
///
/// Ask for this before a search or a confirmation when the request can be capped
/// or calendars come from a provider. `calendar` is the hull the search window's
/// civil days cover; `occurrences` is the hull of the cap buckets the window
/// touches, or absent when no cap applies.
///
/// The hulls start a two-phase fetch, not a one-pass query: a cap merges every
/// record sharing an event key across all supplied time ranges. **Initial fetch:**
/// every block whose occupied span — its own span widened by its travel — overlaps
/// `calendar`, and every occurrence and block whose own span overlaps
/// `occurrences`. **Event-key closure:** collect the event keys observed on those
/// own-span occurrence-range records, then fetch every record carrying one of those
/// keys on every participant, all-day and otherwise nonmatching records included,
/// and judge that closed request against a consistent snapshot. `occurrences` is one
/// request-global list: fetch every occurrence, never filtering by the participants
/// one names.
///
/// **Confirmation outside the search window:** the hulls cover only instants inside
/// the goal's `search_window`, and a confirmation carries no window of its own.
/// Confirming a start outside it needs a new ranges query whose window contains the
/// start, followed by the same initial fetch and event-key closure.
///
/// **Exact closure unavailable:** a one-pass fetch is key-complete only when every
/// copy of an event has the identical own span; otherwise fetch the full supported
/// time domain with limits raised to cover it (`max_blocks_per_participant` and
/// `max_occurrences`), or fail closed by returning an error rather than evaluating
/// narrowed data. See the Rust `RequiredRanges` documentation for the whole
/// contract.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireRequiredRanges {
    /// The UTC range every participant's calendar must cover, planned from the
    /// goal's `search_window`.
    ///
    /// Fetch every block whose occupied span — the block's own span widened by its
    /// `travel_before` and `travel_after` — overlaps this range, not only blocks
    /// whose own span does: a block ending before the range can still occupy a
    /// minute inside it. A confirmation outside the search window needs a new
    /// ranges query whose window contains the confirmed start.
    pub calendar: WireSpan,
    /// The UTC range of the initial occurrence-range fetch, or absent when no cap
    /// applies.
    ///
    /// Fetch every occurrence and every calendar block whose own span overlaps it,
    /// on every participant, and never filter occurrences by the participants
    /// they name: the list is request-global. Then perform the event-key closure:
    /// fetch every record carrying a key observed on those own-span
    /// occurrence-range records, on every participant, and evaluate the closed
    /// request. An omitted field and an explicit `null` both read as no occurrence
    /// range; the field is omitted rather than written as `null`, matching every
    /// other optional response field. When that closure cannot be completed, fetch
    /// the full supported time domain with `Limits` raised to cover it — raise
    /// `max_blocks_per_participant` and `max_occurrences`, because the published
    /// defaults can refuse that fetch — or fail closed: the caller's own entry
    /// point returns an error instead of evaluating narrowed data.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrences: Option<WireSpan>,
}
