//! Domain-to-wire conversions for search responses, slot checks, diagnostics and required ranges.

use opportune::model::{
    DateCount, Meta, Offer, OfferEvent, RequiredRanges, ReserveSpan, Response, SlotCheck,
};
use opportune::{Diagnostic, Diagnostics, Excluded, Reason, ReasonParams};

use crate::wire::{
    WireDateCount, WireDiagnostic, WireDiagnostics, WireExcluded, WireMeta, WireOffer,
    WireOfferEvent, WireReason, WireReasonParams, WireRequiredRanges, WireReserveSpan,
    WireResponse, WireSlotCheck, WireSpan,
};

use super::{count_as_u64, tag_names};

impl From<&Response> for WireResponse {
    fn from(response: &Response) -> Self {
        Self {
            offers: response.offers.iter().map(WireOffer::from).collect(),
            dates: response.dates.iter().map(WireDateCount::from).collect(),
            truncated: response.truncated,
            next_cursor: response.next_cursor.clone(),
            excluded: response.excluded.iter().map(WireExcluded::from).collect(),
            excluded_truncated: response.excluded_truncated,
            warnings: response.warnings.iter().map(WireDiagnostic::from).collect(),
            meta: WireMeta::from(&response.meta),
        }
    }
}

impl From<&Offer> for WireOffer {
    fn from(offer: &Offer) -> Self {
        Self {
            events: offer.events.iter().map(WireOfferEvent::from).collect(),
            flags: offer
                .flags
                .iter()
                .map(|flag| flag.as_str().to_owned())
                .collect(),
        }
    }
}

impl From<&OfferEvent> for WireOfferEvent {
    fn from(event: &OfferEvent) -> Self {
        Self {
            part: event.part.clone(),
            start: event.start.to_string(),
            end: event.end.to_string(),
            event_date: event.event_date.to_string(),
            display_date: event.display_date.to_string(),
            eligible: event.eligible.clone(),
            assignment: event.assignment.clone(),
            reserve: event.reserve.iter().map(WireReserveSpan::from).collect(),
        }
    }
}

impl From<&ReserveSpan> for WireReserveSpan {
    fn from(span: &ReserveSpan) -> Self {
        Self {
            participant: span.participant.clone(),
            kind: span.kind.as_str().to_owned(),
            span: WireSpan::from(&span.span),
        }
    }
}

impl From<&DateCount> for WireDateCount {
    fn from(count: &DateCount) -> Self {
        Self {
            date: count.date.to_string(),
            offers: count_as_u64(count.offers),
        }
    }
}

impl From<&Excluded> for WireExcluded {
    fn from(excluded: &Excluded) -> Self {
        Self {
            start: excluded.start.to_string(),
            part: excluded.part.clone(),
            reasons: excluded.reasons.iter().map(WireReason::from).collect(),
        }
    }
}

impl From<&Reason> for WireReason {
    fn from(reason: &Reason) -> Self {
        Self {
            participant: reason.participant.clone(),
            code: reason.code.as_str().to_owned(),
            rule: reason.rule.clone(),
            event_key: reason.event_key.clone(),
            tags: tag_names(&reason.tags),
            params: reason.params.as_ref().and_then(reason_params),
        }
    }
}

/// The wire form of a reason's parameters.
///
/// [`ReasonParams`] is non-exhaustive, so a variant added to the core needs its
/// wire counterpart here before it can be reported; an unknown one is reported
/// without parameters rather than guessed at.
fn reason_params(params: &ReasonParams) -> Option<WireReasonParams> {
    if let ReasonParams::CapReached {
        used,
        limit,
        bucket,
    } = params
    {
        Some(WireReasonParams {
            used: *used,
            limit: *limit,
            bucket: bucket.clone(),
        })
    } else {
        None
    }
}

impl From<&Diagnostic> for WireDiagnostic {
    fn from(diagnostic: &Diagnostic) -> Self {
        Self {
            code: diagnostic.code().to_owned(),
            message: diagnostic.message().to_owned(),
            path: diagnostic.path().map(ToOwned::to_owned),
        }
    }
}

impl From<&Meta> for WireMeta {
    fn from(meta: &Meta) -> Self {
        Self {
            engine: meta.engine.clone(),
            schema: meta.schema,
            tzdb: meta.tzdb.clone(),
        }
    }
}

impl From<&SlotCheck> for WireSlotCheck {
    fn from(check: &SlotCheck) -> Self {
        Self {
            valid: check.valid,
            reasons: check.reasons.iter().map(WireReason::from).collect(),
            flags: check
                .flags
                .iter()
                .map(|flag| flag.as_str().to_owned())
                .collect(),
            reserve: check.reserve.iter().map(WireReserveSpan::from).collect(),
            warnings: check.warnings.iter().map(WireDiagnostic::from).collect(),
            meta: WireMeta::from(&check.meta),
        }
    }
}

impl From<&RequiredRanges> for WireRequiredRanges {
    fn from(ranges: &RequiredRanges) -> Self {
        Self {
            calendar: WireSpan::from(&ranges.calendar),
            occurrences: ranges.occurrences.as_ref().map(WireSpan::from),
        }
    }
}

impl From<&Diagnostics> for WireDiagnostics {
    fn from(diagnostics: &Diagnostics) -> Self {
        Self {
            errors: diagnostics
                .errors
                .iter()
                .map(WireDiagnostic::from)
                .collect(),
            warnings: diagnostics
                .warnings
                .iter()
                .map(WireDiagnostic::from)
                .collect(),
        }
    }
}
