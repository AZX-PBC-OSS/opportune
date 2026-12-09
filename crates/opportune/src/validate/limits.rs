//! Configured limits: collection caps, duration bounds, and search window and
//! candidate limits.

use crate::Engine;
use crate::error::{Diagnostic, Diagnostics, escape_pointer_token};
use crate::limits::Limits;
use crate::model::{EvalInput, Participant, Request, Rule, RuleKind, Span};
use crate::time::{Duration, Instant};

/// The configured limits that bound a request's size, which hold whether or not a
/// search runs.
pub(super) fn check_limits(engine: &Engine, input: EvalInput<'_>, diagnostics: &mut Diagnostics) {
    let limits = engine.limits();

    diagnostics.errors.extend(size_limit_diagnostics(
        limits,
        input.participants,
        input.rules,
    ));
    for (index, participant) in input.participants.iter().enumerate() {
        if participant.blocks().len() > limits.max_blocks_per_participant {
            diagnostics.errors.push(
                Diagnostic::new(
                    "blocks_limit",
                    format!(
                        "participant `{}` holds {} blocks, above the configured maximum of {}",
                        participant.id,
                        participant.blocks().len(),
                        limits.max_blocks_per_participant
                    ),
                )
                .with_path(format!("/participants/{index}/calendar")),
            );
        }
    }
    if input.occurrences.len() > limits.max_occurrences {
        diagnostics.errors.push(
            Diagnostic::new(
                "occurrences_limit",
                format!(
                    "the request holds {} occurrences, above the configured maximum of {}",
                    input.occurrences.len(),
                    limits.max_occurrences
                ),
            )
            .with_path("/occurrences".to_owned()),
        );
    }
    check_exclude_event_keys(limits, input, diagnostics);
    check_requirement_limits(limits, input, diagnostics);
}

/// The `explain.limit` a search asks for, against the configured maximum.
///
/// An explanation is search-only, so only search validation supplies this check.
/// It belongs to the cheap limit phase, before structural matching and candidate
/// generation, whose work an over-limit explanation has already refused.
pub(super) fn check_explain_limit(
    engine: &Engine,
    request: &Request,
    diagnostics: &mut Diagnostics,
) {
    let limits = engine.limits();
    let Some(explain) = &request.explain else {
        return;
    };
    if explain.limit <= limits.max_explain_limit {
        return;
    }
    diagnostics.errors.push(
        Diagnostic::new(
            "explain_limit",
            format!(
                "the request asks for {} explanation reasons, above the configured maximum \
                 of {}",
                explain.limit, limits.max_explain_limit
            ),
        )
        .with_path("/explain/limit".to_owned()),
    );
}

/// The checks on the event keys a request excludes: how many it may name, and that
/// each names an event.
///
/// A key with no content would match no event, and a list longer than the
/// occurrence cap is more exclusion work than any request may ask for. That length
/// is reported on its own, before the entries are read, so a document validation
/// rejects is never scanned one key at a time.
fn check_exclude_event_keys(limits: &Limits, input: EvalInput<'_>, diagnostics: &mut Diagnostics) {
    let keys = input.exclude_event_keys;
    if keys.len() > limits.max_occurrences {
        diagnostics.errors.push(
            Diagnostic::new(
                "exclude_event_keys_limit",
                format!(
                    "the request excludes {} event keys, above the configured maximum of {}",
                    keys.len(),
                    limits.max_occurrences
                ),
            )
            .with_path("/exclude_event_keys".to_owned()),
        );
        return;
    }
    for (index, key) in keys.iter().enumerate() {
        if key.trim().is_empty() {
            diagnostics.errors.push(
                Diagnostic::new(
                    "event_key_empty",
                    format!(
                        "excluded event key {index} is empty or whitespace-only, so it would \
                         exclude no event"
                    ),
                )
                .with_path(format!("/exclude_event_keys/{index}")),
            );
        }
    }
}

/// The caps on one requirement: the hosts it asks for, and the terms it names.
///
/// The slot count bounds the hosts, and a zero-count term asks for none: without
/// a cap on the term count any number of them would reach the joint fillability
/// check, which builds a candidate list per term.
fn check_requirement_limits(limits: &Limits, input: EvalInput<'_>, diagnostics: &mut Diagnostics) {
    // Only a single-part goal has a requirement the engine will evaluate. Any
    // other shape is answered by `part_count` in the structural pass, without
    // scanning terms that can never reach matching.
    if input.parts.len() != 1 {
        return;
    }
    for (index, part) in input.parts.iter().enumerate() {
        let path = format!("/goal/parts/{index}/requirement/all");
        let slots = part.requirement.slots();
        if slots > limits.max_requirement_slots {
            diagnostics.errors.push(
                Diagnostic::new(
                    "requirement_slots_limit",
                    format!(
                        "part `{}` asks for {slots} hosts, above the configured maximum of {}",
                        part.id, limits.max_requirement_slots
                    ),
                )
                .with_path(path.clone()),
            );
        }
        let terms = part.requirement.terms.len();
        if terms > limits.max_requirement_slots {
            diagnostics.errors.push(
                Diagnostic::new(
                    "requirement_terms_limit",
                    format!(
                        "part `{}` names {terms} requirement terms, above the configured maximum \
                         of {}",
                        part.id, limits.max_requirement_slots
                    ),
                )
                .with_path(path),
            );
        }
    }
}

/// The findings for the collections whose length a request's size is measured by:
/// how many participants the document names, how many zone periods each of them
/// holds, and how many rules it carries.
///
/// These are the lists an evaluation multiplies its work by, so the findings are
/// shared with [`crate::ranges`], which bounds the same counts on the query it is
/// handed rather than trusting a caller to have validated the document first.
pub(crate) fn size_limit_diagnostics<'a>(
    limits: &'a Limits,
    participants: &'a [Participant],
    rules: &'a [Rule],
) -> impl Iterator<Item = Diagnostic> + 'a {
    let over_participants = (participants.len() > limits.max_participants).then(|| {
        Diagnostic::new(
            "participants_limit",
            format!(
                "the request holds {} participants, above the configured maximum of {}",
                participants.len(),
                limits.max_participants
            ),
        )
        .with_path("/participants".to_owned())
    });
    let over_rules = (rules.len() > limits.max_rules).then(|| {
        Diagnostic::new(
            "rules_limit",
            format!(
                "the request holds {} rules, above the configured maximum of {}",
                rules.len(),
                limits.max_rules
            ),
        )
        .with_path("/rules".to_owned())
    });
    over_participants
        .into_iter()
        .chain(zone_periods_diagnostics(
            limits.max_zone_periods_per_participant,
            participants,
        ))
        .chain(over_rules)
}

/// One `zone_periods_limit` finding for each participant whose zone periods
/// exceed `cap`.
///
/// The cap bounds a list nothing else bounds: a schedule reads every period, so an
/// untrusted request would otherwise be able to name unbounded work in one field.
fn zone_periods_diagnostics(
    cap: usize,
    participants: &[Participant],
) -> impl Iterator<Item = Diagnostic> + '_ {
    participants
        .iter()
        .enumerate()
        .filter_map(move |(index, participant)| {
            let periods = participant.zone_periods.len();
            (periods > cap).then(|| {
                Diagnostic::new(
                    "zone_periods_limit",
                    format!(
                        "participant `{}` holds {periods} zone periods, above the configured \
                         maximum of {cap}",
                        participant.id
                    ),
                )
                .with_path(format!("/participants/{index}/zone_periods"))
            })
        })
}

/// The durations a request may name: a booking, the travel a booking or a block
/// needs, and a clearance.
///
/// A duration bounds the range a request is judged over, and every interval set
/// the engine builds spans it, so one far past the calendar reaches a range no
/// search can pay to build. The bound is the same for a booking, either kind of
/// travel and a clearance because each one widens that range.
pub(super) fn check_durations(
    engine: &Engine,
    input: EvalInput<'_>,
    diagnostics: &mut Diagnostics,
) {
    let maximum = i64::from(engine.limits().max_duration_minutes);
    // A block's travel widens the span it holds, and the span a booking is judged
    // against, so it is bounded like the booking's own travel.
    for (index, participant) in input.participants.iter().enumerate() {
        for (block_index, block) in participant.blocks().iter().enumerate() {
            for (field, duration) in [
                ("before", block.travel_before),
                ("after", block.travel_after),
            ] {
                // `check_duration`'s own bound, tested first: a calendar inside it
                // is the common case and can hold ten thousand blocks per
                // participant, so the two names a finding needs are built only for
                // a block that fails it.
                if duration.minutes() <= maximum {
                    continue;
                }
                check_duration(
                    diagnostics,
                    maximum,
                    duration,
                    "block_travel_duration_too_long",
                    &format!(
                        "the travel {field} block {block_index} of participant `{}`",
                        participant.id
                    ),
                    format!("/participants/{index}/calendar/{block_index}/travel_{field}"),
                );
            }
        }
    }
    for (index, part) in input.parts.iter().enumerate() {
        check_duration(
            diagnostics,
            maximum,
            part.duration,
            "part_duration_too_long",
            &format!("part `{}`'s booking", part.id),
            format!("/goal/parts/{index}/duration"),
        );
        for (field, duration) in [("before", part.travel.before), ("after", part.travel.after)] {
            check_duration(
                diagnostics,
                maximum,
                duration,
                "travel_duration_too_long",
                &format!("part `{}`'s travel {field} the booking", part.id),
                format!("/goal/parts/{index}/travel/{field}"),
            );
        }
        for (id, travel) in &part.travel.by_participant {
            for (field, duration) in [("before", travel.before), ("after", travel.after)] {
                check_duration(
                    diagnostics,
                    maximum,
                    duration,
                    "travel_duration_too_long",
                    &format!("participant `{id}`'s travel {field} the booking"),
                    format!(
                        "/goal/parts/{index}/travel/by_participant/{}/{field}",
                        escape_pointer_token(id)
                    ),
                );
            }
        }
    }
    for (index, rule) in input.rules.iter().enumerate() {
        let RuleKind::Clearance(clearance) = &rule.kind else {
            continue;
        };
        for (field, duration) in [
            ("before", clearance.before),
            ("after", clearance.after),
            ("min_gap", clearance.min_gap),
        ] {
            check_duration(
                diagnostics,
                maximum,
                duration,
                "clearance_duration_too_long",
                &format!("clearance rule `{}`'s `{field}`", rule.id),
                format!("/rules/{index}/params/{field}"),
            );
        }
    }
}

/// Whether a search window is inside the configured day bound.
pub(super) fn search_window_within_limit(limits: &Limits, window: Span) -> bool {
    window.minutes() <= i64::from(limits.max_search_window_days) * 24 * 60
}

/// The widest candidate envelope a valid search can produce: its window plus the
/// booking and the travel on either side. An over-limit search is judged in
/// envelopes of this size too, rather than in one unbounded span or one per
/// candidate. The one-minute floor keeps a zero configured window bound total.
pub(super) fn search_envelope_limit(limits: &Limits) -> i64 {
    (i64::from(limits.max_search_window_days) * 24 * 60)
        .saturating_add(i64::from(limits.max_duration_minutes).saturating_mul(3))
        .max(1)
}

/// Reports `code` at `path` when `duration` is past `maximum`.
fn check_duration(
    diagnostics: &mut Diagnostics,
    maximum: i64,
    duration: Duration,
    code: &'static str,
    what: &str,
    path: String,
) {
    let minutes = duration.minutes();
    if minutes > maximum {
        diagnostics.errors.push(
            Diagnostic::new(
                code,
                format!(
                    "{what} lasts {minutes} minutes, above the configured maximum of {maximum}"
                ),
            )
            .with_path(path),
        );
    }
}

/// The configured limits that bound the work a search can demand: the length of
/// the search window and the number of candidate starts it produces.
///
/// `candidates` is the request's candidate starts, already bounded by the
/// configured maximum plus one, so a request past it is reported without
/// materialising every start it would produce.
pub(super) fn check_search_limits(
    engine: &Engine,
    request: &Request,
    candidates: &[Instant],
    diagnostics: &mut Diagnostics,
) {
    let limits = engine.limits();

    let window_minutes = request.goal.search_window.minutes();
    if !search_window_within_limit(limits, request.goal.search_window) {
        diagnostics.errors.push(
            Diagnostic::new(
                "search_window_limit",
                format!(
                    "the search window is {window_minutes} minutes, above the configured maximum \
                     of {} days",
                    limits.max_search_window_days
                ),
            )
            .with_path("/goal/search_window".to_owned()),
        );
    }

    let exact = request.goal.candidates.is_some();
    let count = request
        .goal
        .candidates
        .as_ref()
        .map_or(candidates.len(), Vec::len);
    if count > limits.max_candidate_starts {
        let field = if exact {
            "/goal/candidates"
        } else {
            "/goal/grid"
        };
        diagnostics.errors.push(
            Diagnostic::new(
                "candidates_limit",
                format!(
                    "the search produces {} candidate starts, above the configured maximum of {}",
                    if exact {
                        count.to_string()
                    } else {
                        format!("more than {}", limits.max_candidate_starts)
                    },
                    limits.max_candidate_starts
                ),
            )
            .with_path(field.to_owned()),
        );
    }
}
