//! Confirm-time proposal validation: part matching, host assignment shape, and
//! occupied range bounds.

use std::collections::BTreeSet;

use crate::error::Error;
use crate::model::{EvalInput, Part, Proposal, ProposalEvent, Term};
use crate::occupancy;
use crate::tags::Role;
use crate::time::{Duration, Instant};

/// Checks a proposal's shape against the confirmation input it is checked with,
/// and answers with the event for the goal's part.
///
/// A proposal that does not fit the request is an error rather than an invalid
/// slot: the caller asked about a booking the request does not describe, which is
/// a mistake to report rather than an answer to give. Every finding points into
/// the `SlotCheckRequest`'s `proposal`, rooted at `/proposal`.
///
/// # Errors
/// Returns [`Error::MalformedProposal`] naming the shape failure: a part the goal
/// does not carry or lists twice, a part with no event, a term count or host count
/// that does not match the requirement, a host the request does not carry, an
/// attendee assigned a booking, a host listed twice, a host that does not fill
/// the term it is listed under, or an occupied range — the booking plus the travel
/// of every participant it needs — the model cannot represent as a span.
pub(crate) fn check_proposal<'a>(
    input: EvalInput<'_>,
    proposal: &'a Proposal,
) -> Result<&'a ProposalEvent, Error> {
    // A set rather than a list: a proposal may name many events, and a duplicate
    // is found in `log(events)` instead of by scanning every event already seen.
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (index, event) in proposal.events.iter().enumerate() {
        if !input.parts.iter().any(|part| part.id == event.part) {
            return Err(Error::malformed_proposal(
                "proposal_part_unknown",
                format!("the goal has no part `{}`", event.part),
                format!("/proposal/events/{index}/part"),
            ));
        }
        if !seen.insert(event.part.as_str()) {
            return Err(Error::malformed_proposal(
                "proposal_part_duplicated",
                format!("part `{}` is proposed more than once", event.part),
                format!("/proposal/events/{index}/part"),
            ));
        }
    }

    let mut only: Option<&'a ProposalEvent> = None;
    for part in input.parts {
        let Some((index, event)) = proposal
            .events
            .iter()
            .enumerate()
            .find(|(_, event)| event.part == part.id)
        else {
            return Err(Error::malformed_proposal(
                "proposal_part_missing",
                format!("the proposal has no event for part `{}`", part.id),
                "/proposal/events".to_owned(),
            ));
        };
        check_assignment(input, part, index, event)?;
        check_occupied_range(input, part, index, event)?;
        only = Some(event);
    }
    only.ok_or_else(|| {
        Error::malformed_proposal(
            "proposal_part_missing",
            "the request has no part to propose".to_owned(),
            "/proposal/events".to_owned(),
        )
    })
}

/// Checks one proposed event's terms against the part's requirement.
fn check_assignment(
    input: EvalInput<'_>,
    part: &Part,
    event_index: usize,
    event: &ProposalEvent,
) -> Result<(), Error> {
    let terms = &part.requirement.terms;
    let assignment_path = format!("/proposal/events/{event_index}/assignment");
    if event.assignment.len() != terms.len() {
        return Err(Error::malformed_proposal(
            "proposal_term_count",
            format!(
                "part `{}` has {} term(s), but the proposal lists {}",
                part.id,
                terms.len(),
                event.assignment.len()
            ),
            assignment_path,
        ));
    }
    // A set rather than a list: a requirement may name many hosts, and a repeated
    // assignment is found in `log(hosts)` instead of by scanning every host already
    // assigned.
    let mut assigned: BTreeSet<&str> = BTreeSet::new();
    for (index, (term, hosts)) in terms.iter().zip(&event.assignment).enumerate() {
        let term_path = format!("{assignment_path}/{index}");
        let expected = match term {
            Term::Person { .. } => 1,
            Term::AtLeast { count, .. } => *count as usize,
        };
        if hosts.len() != expected {
            return Err(Error::malformed_proposal(
                "proposal_host_count",
                format!(
                    "part `{}` term {index} needs {expected} host(s), but the proposal lists {}",
                    part.id,
                    hosts.len()
                ),
                term_path,
            ));
        }
        for (slot, id) in hosts.iter().enumerate() {
            let host_path = format!("{term_path}/{slot}");
            let malformed =
                |code, message| Error::malformed_proposal(code, message, host_path.clone());
            let Some(participant) = input.participants.iter().find(|item| item.id == *id) else {
                return Err(malformed(
                    "proposal_host_unknown",
                    format!("the request carries no participant `{id}`"),
                ));
            };
            if participant.role != Role::Host {
                return Err(malformed(
                    "proposal_host_attendee",
                    format!("participant `{id}` is an attendee, who is never assigned a booking"),
                ));
            }
            if !term.filled_by(participant) {
                return Err(malformed(
                    "proposal_host_mismatch",
                    format!(
                        "participant `{id}` does not fill term {index} of part `{}`",
                        part.id
                    ),
                ));
            }
            if !assigned.insert(id.as_str()) {
                return Err(malformed(
                    "proposal_host_duplicated",
                    format!("participant `{id}` is assigned more than once"),
                ));
            }
        }
    }
    Ok(())
}

/// Checks that the event's occupied range — the booking plus the travel of every
/// participant it needs — is representable as a [`crate::model::Span`] at both
/// edges of the supported range.
///
/// The participants are the assigned hosts and every attendee, because the travel
/// to hold belongs to all of them. They are judged in ascending ID order, so a
/// proposal that crosses an edge for more than one participant reports the same
/// failure whoever wrote the assignment.
///
/// # Errors
/// Returns [`Error::MalformedProposal`] with code `proposal_out_of_range` at
/// `/proposal/events/{index}/start` when the booking or a participant's required travel
/// reaches past either edge of the supported range.
fn check_occupied_range(
    input: EvalInput<'_>,
    part: &Part,
    event_index: usize,
    event: &ProposalEvent,
) -> Result<(), Error> {
    let path = format!("/proposal/events/{event_index}/start");
    let out_of_range =
        |message: String| Error::malformed_proposal("proposal_out_of_range", message, path.clone());

    // The booking's own span first: when it runs past the range on its own, no
    // participant's travel is to blame.
    if occupancy::overflow(event.start, part.duration, Duration::ZERO, Duration::ZERO).is_some() {
        return Err(out_of_range(format!(
            "the booking at {} lasts {}, which reaches past the last supported instant {}",
            event.start,
            part.duration,
            Instant::MAX
        )));
    }

    let mut needed: Vec<&str> = event
        .assignment
        .iter()
        .flatten()
        .map(String::as_str)
        .collect();
    needed.extend(
        input
            .participants
            .iter()
            .filter(|participant| participant.role == Role::Attendee)
            .map(|participant| participant.id.as_str()),
    );
    needed.sort_unstable();
    needed.dedup();

    for id in needed {
        let (before, after) = part.travel.for_participant(id);
        let Some(edge) = occupancy::overflow(event.start, part.duration, before, after) else {
            continue;
        };
        let message = match edge {
            occupancy::Edge::Before => format!(
                "participant `{id}` needs {before} of travel before the booking at {}, which \
                 reaches before the first supported instant {}",
                event.start,
                Instant::MIN
            ),
            occupancy::Edge::After => format!(
                "participant `{id}` needs {after} of travel after the booking at {}, which \
                 reaches past the last supported instant {}",
                event.start,
                Instant::MAX
            ),
        };
        return Err(out_of_range(message));
    }
    Ok(())
}
