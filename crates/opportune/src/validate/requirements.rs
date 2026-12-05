//! Requirement and term validation, static joint fillability, and per-part
//! travel override participant checks.

use std::collections::{BTreeMap, BTreeSet};

use crate::error::{Diagnostic, Diagnostics, escape_pointer_token};
use crate::matching;
use crate::model::{Part, Participant, Request, Term};
use crate::rules::named_ids;
use crate::tags::Role;

/// The requirement's own checks: known participants, assignable hosts, terms
/// that could be filled on their own, and terms that can be filled jointly.
pub(super) fn check_requirement(
    request: &Request,
    participant_ids: &BTreeSet<&str>,
    diagnostics: &mut Diagnostics,
) {
    // First-seen lookup preserves `.iter().find(...)` semantics even if a
    // malformed request carried duplicate participant IDs.
    let mut by_id: BTreeMap<&str, &Participant> = BTreeMap::new();
    for participant in &request.participants {
        by_id.entry(participant.id.as_str()).or_insert(participant);
    }
    for (part_index, part) in request.goal.parts.iter().enumerate() {
        let terms_path = format!("/goal/parts/{part_index}/requirement/all");
        // A part with no host slot cannot be booked at all: there is nobody to
        // assign, so the search has nothing to answer with.
        if part.requirement.slots() == 0 {
            diagnostics.errors.push(
                Diagnostic::new(
                    "requirement_unfillable",
                    format!(
                        "part `{}` asks for no host, so no host can be assigned to it",
                        part.id
                    ),
                )
                .with_path(terms_path),
            );
        }
        // Whether any term is short of candidates on its own. When one is, its
        // own error already says so and the joint check would only repeat it.
        let mut short = false;
        for (index, term) in part.requirement.terms.iter().enumerate() {
            short |= check_term(
                request,
                &by_id,
                participant_ids,
                part,
                part_index,
                index,
                term,
                diagnostics,
            );
        }
        if !short {
            check_joint_fillability(request, part_index, part, diagnostics);
        }
        for id in part.travel.by_participant.keys() {
            if !participant_ids.contains(id.as_str()) {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "participant_unknown",
                        format!(
                            "part `{}` travel override names participant `{id}`, which the request \
                             does not carry",
                            part.id
                        ),
                    )
                    .with_path(format!(
                        "/goal/parts/{part_index}/travel/by_participant/{}",
                        escape_pointer_token(id)
                    )),
                );
            }
        }
    }
}

/// Checks one requirement term's participants and count, and answers whether it
/// is short on its own: a term naming an absent or non-host participant, or one
/// asking for more hosts than any participant matches.
#[allow(clippy::too_many_arguments)]
fn check_term(
    request: &Request,
    by_id: &BTreeMap<&str, &Participant>,
    participant_ids: &BTreeSet<&str>,
    part: &Part,
    part_index: usize,
    index: usize,
    term: &Term,
    diagnostics: &mut Diagnostics,
) -> bool {
    let term_path = format!("/goal/parts/{part_index}/requirement/all/{index}");
    match term {
        Term::Person { id } => match by_id.get(id.as_str()).copied() {
            None => {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "participant_unknown",
                        format!(
                            "part `{}` term {index} names participant `{id}`, which the request \
                             does not carry",
                            part.id
                        ),
                    )
                    .with_path(term_path),
                );
                true
            }
            Some(participant) if participant.role != Role::Host => {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "requirement_unfillable",
                        format!(
                            "part `{}` term {index} names `{id}`, who is an attendee and so cannot \
                             be assigned",
                            part.id
                        ),
                    )
                    .with_path(term_path),
                );
                true
            }
            Some(_) => false,
        },
        Term::AtLeast { count, of } => {
            for id in named_ids(of) {
                if !participant_ids.contains(id) {
                    diagnostics.errors.push(
                        Diagnostic::new(
                            "participant_unknown",
                            format!(
                                "part `{}` term {index} names participant `{id}`, which the \
                                 request does not carry",
                                part.id
                            ),
                        )
                        .with_path(term_path.clone()),
                    );
                }
            }
            // A term is filled by hosts: an attendee matching the selector is
            // never assigned, so counting one would hide an unfillable
            // requirement.
            let hosts = request
                .participants
                .iter()
                .filter(|participant| participant.role == Role::Host)
                .filter(|participant| of.matches_participant(participant.context()))
                .count();
            if hosts < *count as usize {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "requirement_unfillable",
                        format!(
                            "part `{}` term {index} needs {count} hosts, but only {hosts} \
                             participant(s) match it",
                            part.id
                        ),
                    )
                    .with_path(term_path),
                );
                true
            } else {
                false
            }
        }
    }
}

/// Checks that distinct hosts can fill every term together, not just each term on
/// its own: overlapping pools can satisfy every count and still be unable to
/// supply enough distinct people across the whole requirement.
fn check_joint_fillability(
    request: &Request,
    part_index: usize,
    part: &Part,
    diagnostics: &mut Diagnostics,
) {
    let candidates: Vec<Vec<matching::Candidate<'_>>> = part
        .requirement
        .terms
        .iter()
        .map(|term| {
            request
                .participants
                .iter()
                .filter(|participant| term.filled_by(participant))
                .map(|participant| matching::Candidate {
                    id: &participant.id,
                    weight: 0,
                })
                .collect()
        })
        .collect();
    let terms: Vec<matching::Term<'_>> = part
        .requirement
        .terms
        .iter()
        .zip(&candidates)
        .map(|(term, candidates)| matching::Term {
            count: term.slots(),
            candidates: candidates.as_slice(),
        })
        .collect();
    if !matching::jointly_fillable(&terms) {
        diagnostics.errors.push(
            Diagnostic::new(
                "requirement_unfillable",
                format!(
                    "part `{}` cannot be filled: its terms cannot jointly be given distinct hosts, \
                     even if every participant were free",
                    part.id
                ),
            )
            .with_path(format!("/goal/parts/{part_index}/requirement/all")),
        );
    }
}
