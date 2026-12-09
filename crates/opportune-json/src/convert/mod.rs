//! Bidirectional conversions between the wire shapes and the domain types.
//!
//! Decoding walks the wire value with the RFC 6901 pointer of the field it is
//! reading, so a rejection names the exact place in the document even when the
//! rule it broke is a domain constructor's. Encoding reads the domain value and
//! writes the wire shape, resolving every wire format default so the
//! output never depends on what the caller left out.
//!
//! No conversion validates the request as a whole: naming a zone, a calendar or a
//! participant that does not exist is [`Engine::validate`]'s question, because
//! only the engine has the time zone database and the limits. What is enforced
//! here is structural — a value the domain type cannot hold is rejected at the
//! field that held it.
//!
//! [`Engine::validate`]: opportune::Engine::validate

mod participant;
mod request;
mod response;
mod rules;
mod selector;

pub(crate) use participant::calendar_of;
pub(crate) use request::{goal, limits, proposal, ranges_query, request, slot_check_request};
pub(crate) use rules::rule;

use opportune::model::Span;
use opportune::tags::Tag;
use opportune::time::ZoneName;

use crate::error::{JsonError, join_index};
use crate::primitives::{InstantRounding, parse_instant};
use crate::wire::WireSpan;

/// A count the document wrote, in the width this target can hold.
///
/// The wire reads every count as a `u64`, so a document means the same thing on
/// `wasm32` as on a 64-bit server. A value this target cannot hold saturates
/// instead of failing the parse: it is larger than anything the request could
/// name. An `explain.limit` that large is still the configured-limits finding,
/// and an offer limit that large simply keeps every offer — either way both
/// targets give the same answer.
pub(super) fn count_as_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}

/// A `usize` the domain holds, as the `u64` a document carries.
pub(super) fn count_as_u64(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// A span of instants, rounding each endpoint as `start` and `end` say.
pub(super) fn span(
    wire: &WireSpan,
    start: InstantRounding,
    end: InstantRounding,
    path: &str,
) -> Result<Span, JsonError> {
    Span::new(
        parse_instant(&wire.0, start, &join_index(path, 0))?,
        parse_instant(&wire.1, end, &join_index(path, 1))?,
    )
    .map_err(|err| JsonError::from_domain(err, path))
}

/// The zone a wire document names.
pub(super) fn zone(name: &str, path: &str) -> Result<ZoneName, JsonError> {
    ZoneName::new(name).map_err(|err| JsonError::from_domain(err.into(), path))
}

/// The tags a wire document names.
pub(super) fn tags(wire: &[String], path: &str) -> Result<Vec<Tag>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, tag)| {
            Tag::new(tag)
                .map_err(|err| JsonError::from_domain(err.into(), &join_index(path, index)))
        })
        .collect()
}

/// The wire names of a list of tags.
pub(super) fn tag_names(tags: &[Tag]) -> Vec<String> {
    tags.iter().map(|tag| tag.as_str().to_owned()).collect()
}

impl From<&Span> for WireSpan {
    fn from(span: &Span) -> Self {
        Self(span.start().to_string(), span.end().to_string())
    }
}
