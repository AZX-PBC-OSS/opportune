//! Conversions between wire and domain selectors, roles and participant kinds.

use opportune::model::ParticipantKind;
use opportune::tags::{Role, Selector, Tag};

use crate::error::{JsonError, join_index, join_pointer};
use crate::primitives::MatchAll;
use crate::wire::{WireParticipantKind, WireRole, WireSelector};

/// The selector a wire document describes.
///
/// The walk is bounded: a selector is the one recursive wire shape, so a service
/// that builds a [`WireSelector`] in memory and converts it with
/// `Rule::try_from` — without `serde_json`'s own nesting limit in the way — must get
/// a rejection rather than a stack overflow.
pub(super) fn selector(wire: &WireSelector, path: &str) -> Result<Selector, JsonError> {
    selector_at(wire, path, 0)
}

/// How deeply a selector may nest before it is rejected.
///
/// A `not`, `any` or `all` adds one level, so the bound is what stops a
/// converted-in-memory chain from exhausting the stack. Sixty-four levels is far
/// past anything a caller writes and is the same order as `serde_json`'s own limit.
const MAX_SELECTOR_DEPTH: usize = 64;

/// The selector a wire document describes, `depth` levels into the tree.
fn selector_at(wire: &WireSelector, path: &str, depth: usize) -> Result<Selector, JsonError> {
    if depth >= MAX_SELECTOR_DEPTH {
        return Err(JsonError::new(
            "selector_too_deep",
            format!("a selector may nest at most {MAX_SELECTOR_DEPTH} levels"),
            path,
        ));
    }
    Ok(match wire {
        WireSelector::MatchAll(_) => Selector::True,
        WireSelector::Tag(tag) => Selector::Tag(
            Tag::new(tag)
                .map_err(|err| JsonError::from_domain(err.into(), &join_pointer(path, "tag")))?,
        ),
        WireSelector::Any(selectors) => {
            Selector::Any(nested(selectors, &join_pointer(path, "any"), depth)?)
        }
        WireSelector::All(selectors) => {
            Selector::All(nested(selectors, &join_pointer(path, "all"), depth)?)
        }
        WireSelector::Not(selector) => Selector::Not(Box::new(selector_at(
            selector,
            &join_pointer(path, "not"),
            depth + 1,
        )?)),
        WireSelector::Ids(ids) => Selector::Ids(ids.clone()),
        WireSelector::Role(role) => Selector::Role(role_of(*role)),
        WireSelector::Kind(kind) => Selector::Kind(kind_of(*kind)),
    })
}

/// The nested selectors of an `any` or `all`, one level below `depth`.
fn nested(
    selectors: &[WireSelector],
    path: &str,
    depth: usize,
) -> Result<Vec<Selector>, JsonError> {
    let below = depth + 1;
    selectors
        .iter()
        .enumerate()
        .map(|(index, selector)| selector_at(selector, &join_index(path, index), below))
        .collect()
}

/// The role a wire name means.
pub(super) fn role_of(role: WireRole) -> Role {
    match role {
        WireRole::Host => Role::Host,
        WireRole::Attendee => Role::Attendee,
    }
}

/// The participant kind a wire name means.
pub(super) fn kind_of(kind: WireParticipantKind) -> ParticipantKind {
    match kind {
        WireParticipantKind::Person => ParticipantKind::Person,
        WireParticipantKind::Resource => ParticipantKind::Resource,
    }
}

impl From<&Selector> for WireSelector {
    fn from(selector: &Selector) -> Self {
        match selector {
            Selector::True => Self::MatchAll(MatchAll),
            Selector::Tag(tag) => Self::Tag(tag.as_str().to_owned()),
            Selector::Any(selectors) => Self::Any(selectors.iter().map(Self::from).collect()),
            Selector::All(selectors) => Self::All(selectors.iter().map(Self::from).collect()),
            Selector::Not(selector) => Self::Not(Box::new(Self::from(selector.as_ref()))),
            Selector::Ids(ids) => Self::Ids(ids.clone()),
            Selector::Role(role) => Self::Role(match role {
                Role::Host => WireRole::Host,
                Role::Attendee => WireRole::Attendee,
            }),
            Selector::Kind(kind) => Self::Kind(match kind {
                ParticipantKind::Person => WireParticipantKind::Person,
                ParticipantKind::Resource => WireParticipantKind::Resource,
            }),
        }
    }
}
