//! Conversions for search and confirmation requests, goals, proposals, ranges
//! queries and limits.

use std::collections::BTreeMap;

use opportune::Limits;
use opportune::model::{
    Explain, Goal, Part, ParticipantTravel, Proposal, ProposalEvent, RangesQuery, Request,
    Requirement, SlotCheckGoal, SlotCheckRequest, Term, Travel,
};
use opportune::time::{Grid, GridZone, Instant, TimeOfDay};

use crate::error::{JsonError, join_index, join_pointer};
use crate::primitives::{
    InstantRounding, format_duration, parse_duration, parse_instant, parse_time_of_day,
};
use crate::wire::{
    AtLeastTerm, PersonTerm, WireCalendarSpec, WireExplain, WireGoal, WireGrid, WireLimits,
    WireOccurrence, WirePart, WireParticipant, WireParticipantTravel, WireProposal,
    WireProposalEvent, WireRangesQuery, WireRequest, WireRequirement, WireRule, WireSelector,
    WireSlotCheckGoal, WireSlotCheckRequest, WireSpan, WireTerm, WireTravel,
};

use super::participant::{calendars, occurrences, participants};
use super::rules::rules;
use super::selector::selector;
use super::{count_as_u64, count_as_usize, span, tag_names, tags, zone};

// ---------------------------------------------------------------------------
// Wire to domain
// ---------------------------------------------------------------------------

/// The request a wire document describes.
pub(crate) fn request(wire: &WireRequest) -> Result<Request, JsonError> {
    let now = parse_instant(&wire.now, InstantRounding::Ceil, "/now")?;
    let mut request = Request::new(now, goal(&wire.goal, "/goal")?);
    request.participants = participants(&wire.participants, "/participants")?;
    request.rules = rules(&wire.rules, "/rules")?;
    request.occurrences = occurrences(&wire.occurrences, "/occurrences")?;
    request
        .exclude_event_keys
        .clone_from(&wire.exclude_event_keys);
    request.calendars = calendars(&wire.calendars, "/calendars")?;
    request.weights.clone_from(&wire.weights);
    request.limit = wire.limit.map(count_as_usize);
    request.explain = wire
        .explain
        .map(|explain| Explain::new(count_as_usize(explain.limit)));
    request.cursor.clone_from(&wire.cursor);
    Ok(request)
}

/// The goal a wire document describes.
pub(crate) fn goal(wire: &WireGoal, path: &str) -> Result<Goal, JsonError> {
    let event_zone = zone(&wire.zone, &join_pointer(path, "zone"))?;
    let search_window = span(
        &wire.search_window,
        InstantRounding::Exact,
        InstantRounding::Exact,
        &join_pointer(path, "search_window"),
    )?;
    let mut goal = Goal::new(event_zone, search_window, parts(&wire.parts, path)?);
    goal.grid = wire
        .grid
        .as_ref()
        .map(|grid| grid_of(grid, &join_pointer(path, "grid")))
        .transpose()?;
    goal.candidates = wire
        .candidates
        .as_ref()
        .map(|candidates| {
            let candidates_path = join_pointer(path, "candidates");
            candidates
                .iter()
                .enumerate()
                .map(|(index, candidate)| {
                    parse_instant(
                        candidate,
                        InstantRounding::Exact,
                        &join_index(&candidates_path, index),
                    )
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    if let Some(display_zone) = &wire.display_zone {
        goal.display_zone = zone(display_zone, &join_pointer(path, "display_zone"))?;
    }
    Ok(goal)
}

/// The confirmation goal a wire document describes.
pub(crate) fn slot_check_goal(
    wire: &WireSlotCheckGoal,
    path: &str,
) -> Result<SlotCheckGoal, JsonError> {
    Ok(SlotCheckGoal::new(
        zone(&wire.zone, &join_pointer(path, "zone"))?,
        parts(&wire.parts, path)?,
    ))
}

/// The parts a goal describes.
fn parts(wire: &[WirePart], path: &str) -> Result<Vec<Part>, JsonError> {
    let parts_path = join_pointer(path, "parts");
    wire.iter()
        .enumerate()
        .map(|(index, part)| part_of(part, &join_index(&parts_path, index)))
        .collect()
}

/// The goal part a wire document describes.
fn part_of(wire: &WirePart, path: &str) -> Result<Part, JsonError> {
    let duration = parse_duration(&wire.duration, &join_pointer(path, "duration"))?;
    let requirement = requirement(&wire.requirement, &join_pointer(path, "requirement"))?;
    let mut part = Part::new(duration, requirement);
    if let Some(id) = &wire.id {
        part.id.clone_from(id);
    }
    part.tags = tags(&wire.tags, &join_pointer(path, "tags"))?;
    part.travel = wire
        .travel
        .as_ref()
        .map(|travel| travel_of(travel, &join_pointer(path, "travel")))
        .transpose()?
        .unwrap_or_default();
    Ok(part)
}

/// The requirement a wire document describes.
fn requirement(wire: &WireRequirement, path: &str) -> Result<Requirement, JsonError> {
    let all_path = join_pointer(path, "all");
    let terms = wire
        .all
        .iter()
        .enumerate()
        .map(|(index, term)| term_of(term, &join_index(&all_path, index)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Requirement::new(terms))
}

/// One requirement term.
fn term_of(wire: &WireTerm, path: &str) -> Result<Term, JsonError> {
    Ok(match wire {
        WireTerm::Person(PersonTerm { person }) => Term::person(person.clone()),
        WireTerm::AtLeast(AtLeastTerm { at_least, of }) => {
            Term::at_least(*at_least, selector(of, &join_pointer(path, "of"))?)
        }
    })
}

/// The travel a wire document describes.
fn travel_of(wire: &WireTravel, path: &str) -> Result<Travel, JsonError> {
    let mut travel = Travel {
        before: parse_duration(&wire.before, &join_pointer(path, "before"))?,
        after: parse_duration(&wire.after, &join_pointer(path, "after"))?,
        by_participant: BTreeMap::new(),
    };
    let overrides_path = join_pointer(path, "by_participant");
    for (id, override_travel) in &wire.by_participant {
        let override_path = join_pointer(&overrides_path, id);
        travel.by_participant.insert(
            id.clone(),
            ParticipantTravel {
                before: parse_duration(
                    &override_travel.before,
                    &join_pointer(&override_path, "before"),
                )?,
                after: parse_duration(
                    &override_travel.after,
                    &join_pointer(&override_path, "after"),
                )?,
            },
        );
    }
    Ok(travel)
}

/// A candidate grid.
fn grid_of(wire: &WireGrid, path: &str) -> Result<Grid, JsonError> {
    let zone = match wire.zone.as_deref() {
        None | Some("event") => GridZone::Event,
        Some(name) => GridZone::Named(zone(name, &join_pointer(path, "zone"))?),
    };
    let anchor = match &wire.anchor {
        Some(anchor) => parse_time_of_day(anchor, &join_pointer(path, "anchor"))?,
        None => TimeOfDay::MIDNIGHT,
    };
    Grid::new(
        parse_duration(&wire.step, &join_pointer(path, "step"))?,
        anchor,
        zone,
    )
    .map_err(|err| JsonError::from_domain(err.into(), &join_pointer(path, "step")))
}

/// The booking a wire proposal describes.
///
/// `root_path` is the pointer of the proposal object itself: empty for a document
/// that is the proposal, and `/proposal` when it is a field of a confirmation, so
/// every rejection names the field in the document the caller actually sent.
pub(crate) fn proposal(wire: &WireProposal, root_path: &str) -> Result<Proposal, JsonError> {
    let events_path = join_pointer(root_path, "events");
    let events = wire
        .events
        .iter()
        .enumerate()
        .map(|(index, event)| proposal_event(event, &join_index(&events_path, index)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Proposal { events })
}

/// One proposed event.
fn proposal_event(wire: &WireProposalEvent, path: &str) -> Result<ProposalEvent, JsonError> {
    Ok(ProposalEvent {
        part: wire.part.clone(),
        start: parse_instant(
            &wire.start,
            InstantRounding::Exact,
            &join_pointer(path, "start"),
        )?,
        assignment: wire.assignment.clone(),
    })
}

/// The confirmation request a wire document describes.
pub(crate) fn slot_check_request(
    wire: &WireSlotCheckRequest,
) -> Result<SlotCheckRequest, JsonError> {
    let mut request = SlotCheckRequest::new(
        parse_instant(&wire.now, InstantRounding::Ceil, "/now")?,
        slot_check_goal(&wire.goal, "/goal")?,
        proposal(&wire.proposal, "/proposal")?,
    );
    request.participants = participants(&wire.participants, "/participants")?;
    request.rules = rules(&wire.rules, "/rules")?;
    request.occurrences = occurrences(&wire.occurrences, "/occurrences")?;
    request
        .exclude_event_keys
        .clone_from(&wire.exclude_event_keys);
    request.calendars = calendars(&wire.calendars, "/calendars")?;
    Ok(request)
}

/// The query a wire document describes.
pub(crate) fn ranges_query(wire: &WireRangesQuery) -> Result<RangesQuery, JsonError> {
    let mut query = RangesQuery::new(
        parse_instant(&wire.now, InstantRounding::Ceil, "/now")?,
        goal(&wire.goal, "/goal")?,
    );
    query.rules = rules(&wire.rules, "/rules")?;
    query.participants = participants(&wire.participants, "/participants")?;
    Ok(query)
}

/// The limits a wire document describes.
///
/// Every field is optional, and an omitted one — or an explicit `null` — takes
/// [`Limits::default`]'s value, so a document may name only the caps it changes.
pub(crate) fn limits(wire: &WireLimits) -> Limits {
    let defaults = Limits::default();
    defaults
        .with_max_participants(
            wire.max_participants
                .map_or(defaults.max_participants, count_as_usize),
        )
        .with_max_blocks_per_participant(
            wire.max_blocks_per_participant
                .map_or(defaults.max_blocks_per_participant, count_as_usize),
        )
        .with_max_search_window_days(
            wire.max_search_window_days
                .unwrap_or(defaults.max_search_window_days),
        )
        .with_max_candidate_starts(
            wire.max_candidate_starts
                .map_or(defaults.max_candidate_starts, count_as_usize),
        )
        .with_max_explain_limit(
            wire.max_explain_limit
                .map_or(defaults.max_explain_limit, count_as_usize),
        )
        .with_max_rules(wire.max_rules.map_or(defaults.max_rules, count_as_usize))
        .with_max_occurrences(
            wire.max_occurrences
                .map_or(defaults.max_occurrences, count_as_usize),
        )
        .with_max_requirement_slots(
            wire.max_requirement_slots
                .map_or(defaults.max_requirement_slots, count_as_usize),
        )
        .with_max_duration_minutes(
            wire.max_duration_minutes
                .unwrap_or(defaults.max_duration_minutes),
        )
        .with_max_zone_periods_per_participant(
            wire.max_zone_periods_per_participant
                .map_or(defaults.max_zone_periods_per_participant, count_as_usize),
        )
}

// ---------------------------------------------------------------------------
// Wire to domain as public conversions
// ---------------------------------------------------------------------------
//
// The `parse_*` entry points decode a document and convert it; these are the same
// conversions without the document, so a service that already holds a wire value —
// one it built itself, or deserialized as a field of its own request body — needs no
// JSON round trip. The owned forms forward to the borrowed ones, so a caller that
// owns its wire value does not have to keep it alive to convert it.

impl TryFrom<&WireRequest> for Request {
    type Error = JsonError;

    fn try_from(wire: &WireRequest) -> Result<Self, Self::Error> {
        request(wire)
    }
}

impl TryFrom<WireRequest> for Request {
    type Error = JsonError;

    fn try_from(wire: WireRequest) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireGoal> for Goal {
    type Error = JsonError;

    fn try_from(wire: &WireGoal) -> Result<Self, Self::Error> {
        goal(wire, "")
    }
}

impl TryFrom<WireGoal> for Goal {
    type Error = JsonError;

    fn try_from(wire: WireGoal) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireProposal> for Proposal {
    type Error = JsonError;

    fn try_from(wire: &WireProposal) -> Result<Self, Self::Error> {
        proposal(wire, "")
    }
}

impl TryFrom<WireProposal> for Proposal {
    type Error = JsonError;

    fn try_from(wire: WireProposal) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireSlotCheckRequest> for SlotCheckRequest {
    type Error = JsonError;

    fn try_from(wire: &WireSlotCheckRequest) -> Result<Self, Self::Error> {
        slot_check_request(wire)
    }
}

impl TryFrom<WireSlotCheckRequest> for SlotCheckRequest {
    type Error = JsonError;

    fn try_from(wire: WireSlotCheckRequest) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireSlotCheckGoal> for SlotCheckGoal {
    type Error = JsonError;

    fn try_from(wire: &WireSlotCheckGoal) -> Result<Self, Self::Error> {
        slot_check_goal(wire, "")
    }
}

impl TryFrom<WireSlotCheckGoal> for SlotCheckGoal {
    type Error = JsonError;

    fn try_from(wire: WireSlotCheckGoal) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireRangesQuery> for RangesQuery {
    type Error = JsonError;

    fn try_from(wire: &WireRangesQuery) -> Result<Self, Self::Error> {
        ranges_query(wire)
    }
}

impl TryFrom<WireRangesQuery> for RangesQuery {
    type Error = JsonError;

    fn try_from(wire: WireRangesQuery) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireLimits> for Limits {
    type Error = JsonError;

    /// A limits document has no value the domain cannot hold — every field is a
    /// count, and the search-window days is read as the `u32` the domain uses — so
    /// this conversion never fails; it is a `TryFrom` so every wire-to-domain
    /// conversion reads the same way.
    fn try_from(wire: &WireLimits) -> Result<Self, Self::Error> {
        Ok(limits(wire))
    }
}

impl TryFrom<WireLimits> for Limits {
    type Error = JsonError;

    fn try_from(wire: WireLimits) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

// ---------------------------------------------------------------------------
// Domain to wire
// ---------------------------------------------------------------------------

impl From<&Request> for WireRequest {
    fn from(request: &Request) -> Self {
        Self {
            now: request.now.to_string(),
            goal: WireGoal::from(&request.goal),
            participants: request
                .participants
                .iter()
                .map(WireParticipant::from)
                .collect(),
            rules: request.rules.iter().map(WireRule::from).collect(),
            occurrences: request
                .occurrences
                .iter()
                .map(WireOccurrence::from)
                .collect(),
            exclude_event_keys: request.exclude_event_keys.clone(),
            calendars: request
                .calendars
                .iter()
                .map(|(name, calendar)| (name.clone(), WireCalendarSpec::from(calendar)))
                .collect(),
            weights: request.weights.clone(),
            limit: request.limit.map(count_as_u64),
            explain: request.explain.map(|explain| WireExplain {
                limit: count_as_u64(explain.limit),
            }),
            cursor: request.cursor.clone(),
        }
    }
}

impl From<&Goal> for WireGoal {
    fn from(goal: &Goal) -> Self {
        Self {
            parts: goal.parts.iter().map(WirePart::from).collect(),
            grid: goal.grid.as_ref().map(WireGrid::from),
            candidates: goal
                .candidates
                .as_ref()
                .map(|candidates| candidates.iter().map(Instant::to_string).collect()),
            search_window: WireSpan::from(&goal.search_window),
            zone: goal.zone.to_string(),
            display_zone: Some(goal.display_zone.to_string()),
        }
    }
}

impl From<&Grid> for WireGrid {
    fn from(grid: &Grid) -> Self {
        Self {
            step: format_duration(grid.step()),
            anchor: Some(grid.anchor().to_string()),
            zone: Some(match grid.zone_choice() {
                GridZone::Event => "event".to_owned(),
                GridZone::Named(name) => name.to_string(),
            }),
        }
    }
}

impl From<&Part> for WirePart {
    fn from(part: &Part) -> Self {
        Self {
            id: Some(part.id.clone()),
            tags: tag_names(&part.tags),
            duration: format_duration(part.duration),
            requirement: WireRequirement::from(&part.requirement),
            travel: Some(WireTravel::from(&part.travel)),
        }
    }
}

impl From<&Requirement> for WireRequirement {
    fn from(requirement: &Requirement) -> Self {
        Self {
            all: requirement.terms.iter().map(WireTerm::from).collect(),
        }
    }
}

impl From<&Term> for WireTerm {
    fn from(term: &Term) -> Self {
        match term {
            Term::Person { id } => Self::Person(PersonTerm { person: id.clone() }),
            Term::AtLeast { count, of } => Self::AtLeast(AtLeastTerm {
                at_least: *count,
                of: WireSelector::from(of),
            }),
        }
    }
}

impl From<&Travel> for WireTravel {
    fn from(travel: &Travel) -> Self {
        Self {
            before: format_duration(travel.before),
            after: format_duration(travel.after),
            by_participant: travel
                .by_participant
                .iter()
                .map(|(id, travel)| (id.clone(), WireParticipantTravel::from(travel)))
                .collect(),
        }
    }
}

impl From<&ParticipantTravel> for WireParticipantTravel {
    fn from(travel: &ParticipantTravel) -> Self {
        Self {
            before: format_duration(travel.before),
            after: format_duration(travel.after),
        }
    }
}

impl From<&Proposal> for WireProposal {
    fn from(proposal: &Proposal) -> Self {
        Self {
            events: proposal
                .events
                .iter()
                .map(WireProposalEvent::from)
                .collect(),
        }
    }
}

impl From<&ProposalEvent> for WireProposalEvent {
    fn from(event: &ProposalEvent) -> Self {
        Self {
            part: event.part.clone(),
            start: event.start.to_string(),
            assignment: event.assignment.clone(),
        }
    }
}

impl From<&SlotCheckRequest> for WireSlotCheckRequest {
    fn from(request: &SlotCheckRequest) -> Self {
        Self {
            now: request.now.to_string(),
            goal: WireSlotCheckGoal::from(&request.goal),
            proposal: WireProposal::from(&request.proposal),
            participants: request
                .participants
                .iter()
                .map(WireParticipant::from)
                .collect(),
            rules: request.rules.iter().map(WireRule::from).collect(),
            occurrences: request
                .occurrences
                .iter()
                .map(WireOccurrence::from)
                .collect(),
            exclude_event_keys: request.exclude_event_keys.clone(),
            calendars: request
                .calendars
                .iter()
                .map(|(name, calendar)| (name.clone(), WireCalendarSpec::from(calendar)))
                .collect(),
        }
    }
}

impl From<&SlotCheckGoal> for WireSlotCheckGoal {
    fn from(goal: &SlotCheckGoal) -> Self {
        Self {
            parts: goal.parts.iter().map(WirePart::from).collect(),
            zone: goal.zone.to_string(),
        }
    }
}

impl From<&RangesQuery> for WireRangesQuery {
    fn from(query: &RangesQuery) -> Self {
        Self {
            now: query.now.to_string(),
            goal: WireGoal::from(&query.goal),
            rules: query.rules.iter().map(WireRule::from).collect(),
            participants: query
                .participants
                .iter()
                .map(WireParticipant::from)
                .collect(),
        }
    }
}

impl From<&Limits> for WireLimits {
    fn from(limits: &Limits) -> Self {
        Self {
            max_participants: Some(count_as_u64(limits.max_participants)),
            max_blocks_per_participant: Some(count_as_u64(limits.max_blocks_per_participant)),
            max_search_window_days: Some(limits.max_search_window_days),
            max_candidate_starts: Some(count_as_u64(limits.max_candidate_starts)),
            max_explain_limit: Some(count_as_u64(limits.max_explain_limit)),
            max_rules: Some(count_as_u64(limits.max_rules)),
            max_occurrences: Some(count_as_u64(limits.max_occurrences)),
            max_requirement_slots: Some(count_as_u64(limits.max_requirement_slots)),
            max_duration_minutes: Some(limits.max_duration_minutes),
            max_zone_periods_per_participant: Some(count_as_u64(
                limits.max_zone_periods_per_participant,
            )),
        }
    }
}
