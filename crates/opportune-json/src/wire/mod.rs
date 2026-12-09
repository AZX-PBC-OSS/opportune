//! The JSON wire shapes: one type per object the format spells out.
//!
//! Wire types hold what the document holds, not what the domain means. A
//! duration is a string here and a [`Duration`](opportune::time::Duration) after
//! conversion; a block status is a string here, so an unrecognized one can still
//! be mapped, and a [`BlockStatus`](opportune::model::BlockStatus) after
//! conversion. That separation is what lets every rejection name the exact JSON
//! pointer it was reading, and what keeps parsing from ever changing what the
//! engine means.
//!
//! Every request struct denies unknown fields, no struct flattens another, and
//! every map that reaches the output is a `BTreeMap`, so two documents with the
//! same meaning serialize to the same bytes. The answer types — a response, a slot
//! check, a diagnostics report, a required-ranges envelope — are read back too, so
//! an HTTP client builds one from the engine's JSON; they accept a field they do
//! not name, because a service reading a newer engine's answer must not fail on an
//! additive field. The published schema still states the closure for the format it
//! describes.
//!
//! # Widths
//!
//! A count the document carries is read as `u64`, never as pointer-width
//! `usize`: a request that names four billion offers is the same document in a
//! browser and on a server, and neither may refuse it where the other accepts it.
//! Converting into the domain's `usize` saturates, so a 32-bit target treats an
//! unrepresentable count as "more than anything it can hold": an `explain.limit`
//! that large is still the configured-limits finding rather than a parse failure,
//! and an offer limit that large keeps every offer. Either way both targets give
//! the same answer.
//!
//! # Nulls
//!
//! Any field with a wire format default accepts an explicit `null` as the same
//! thing as leaving it out, so a binding that writes every key presents the same
//! document an omission does. The schema states it too: every such field carries
//! `#[schemars(transform = null_as_default)]` beside the `deserialize_with` that
//! implements it, which widens the field's own shape with the `null` arm the
//! deserializer reads.
//!
//! # Unions
//!
//! `Rule` is an internally tagged enum on `kind`, one named struct per kind. The
//! selector is dispatched by hand because it has a non-object form (`true`) and
//! its object forms are single-key, so a visitor can name the key that was wrong.
//! The requirement term and the `lead_time` maximum are untagged unions of named
//! structs: each form carries more than one key, and an untagged union accepts
//! those keys in any order, which a hand-written visitor reading them in order
//! would not.

mod participant;
mod request;
mod response;
mod rules;
mod selector;
mod serde_helpers;

pub use participant::{
    WireBlock, WireBlockStatus, WireCalendarSpec, WireOccurrence, WireParticipant,
    WireParticipantKind, WireRole, WireZonePeriod,
};
pub use request::{
    AtLeastTerm, PersonTerm, WireExplain, WireGoal, WireGrid, WireLimits, WirePart,
    WireParticipantTravel, WireProposal, WireProposalEvent, WireRangesQuery, WireRequest,
    WireRequirement, WireSlotCheckGoal, WireSlotCheckRequest, WireTerm, WireTravel,
};
pub use response::{
    WireDateCount, WireDiagnostic, WireDiagnostics, WireExcluded, WireMeta, WireOffer,
    WireOfferEvent, WireReason, WireReasonParams, WireRequiredRanges, WireReserveSpan,
    WireResponse, WireSlotCheck,
};
pub use rules::{
    BlackoutParams, BlackoutRule, CapParams, CapRule, ClearanceParams, ClearanceRule, DateMax,
    DaysMax, DurationMax, LeadTimeParams, LeadTimeRule, RestParams, RestRule, StatusPolicyParams,
    StatusPolicyRule, WindowParams, WindowRule, WireCapMeasure, WireCapPer, WireCapPeriod,
    WireLeadTimeMax, WireRule, WireStatus, WireStatusEffect, WireStatusPolicyEntry, WorkingDaysMax,
};
pub use selector::WireSelector;

use std::fmt;

use serde::de::{self, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

/// A two-element array of strings: a span's start and end, or a blackout's
/// local date-times.
///
/// The JSON spells both as an array of two strings, so the wire reads both into
/// one shape and leaves the meaning to the field that holds it. The array is
/// read by hand rather than derived so that an array of the wrong length is one
/// `invalid_length` failure naming the shape a caller can write, rather than
/// serde's two spellings of the same mistake — one of which reports a
/// three-element array as a JSON syntax error.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
pub struct WireSpan(
    /// The span's first instant, or the local date-time it starts at.
    pub String,
    /// One past the span's last minute, or the local date-time it ends at.
    pub String,
);

impl<'de> Deserialize<'de> for WireSpan {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_tuple(2, SpanVisitor)
    }
}

/// Reads a span's two strings and rejects every other array length.
struct SpanVisitor;

impl<'de> Visitor<'de> for SpanVisitor {
    type Value = WireSpan;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an array of two strings: a start and an end")
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        let start = seq
            .next_element::<String>()?
            .ok_or_else(|| de::Error::invalid_length(0, &self))?;
        let end = seq
            .next_element::<String>()?
            .ok_or_else(|| de::Error::invalid_length(1, &self))?;
        if seq.next_element::<de::IgnoredAny>()?.is_some() {
            return Err(de::Error::invalid_length(3, &self));
        }
        Ok(WireSpan(start, end))
    }
}
