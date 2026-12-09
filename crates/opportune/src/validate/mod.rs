//! Static validation: what is wrong with a request, found without computing
//! availability.
//!
//! Errors are reserved for requests that are structurally impossible. Anything
//! that depends on `now`, on date overrides or on calendars produces empty
//! results and a warning instead, because it may well be answerable later.

mod limits;
mod proposal;
mod requirements;
mod rules;
mod shape;
mod warnings;

#[cfg(all(test, feature = "bundled-tzdb"))]
mod tests;

use std::collections::BTreeMap;

use crate::Engine;
use crate::error::{Diagnostic, Diagnostics};
use crate::eval::{FixedMinutes, PreResolved, candidate_starts_limited};
use crate::intervals::Span as MinuteSpan;
use crate::model::{EvalInput, Request, SlotCheckRequest};
use crate::rules::{Applicable, RuleMatcher};
use crate::time::{Instant, StartBound, WorkingCalendar, ZoneSchedule};

pub(crate) use limits::size_limit_diagnostics;
pub(crate) use proposal::check_proposal;
pub(crate) use warnings::append_window_warnings;

/// Validates `request` against `engine`'s database and limits.
///
/// A search has to generate candidate starts, so it runs [`common_checks`]
/// and then the checks that bound and explain that generation — unless the
/// cheap caps or the duration bounds already rejected the request, in which case
/// that generation is exactly the work the rejection refused to pay for.
pub(crate) fn validate(engine: &Engine, request: &Request) -> Diagnostics {
    validated_search(engine, request, true).diagnostics
}

/// What a search's validation found, together with the candidate starts it
/// generated and any request-scoped resolutions evaluation can reuse.
pub(crate) struct ValidatedSearch<'a> {
    pub(crate) diagnostics: Diagnostics,
    pub(crate) candidates: Vec<Instant>,
    /// The resume point `request.cursor` decoded to, or `None` when the request
    /// carries no cursor. Evaluation reads this decoded value rather than
    /// decoding the token again, so validation and evaluation cannot disagree.
    pub(crate) cursor: Option<Instant>,
    pub(crate) pre_resolved: Option<PreResolved<'a>>,
}

/// Validates a search for `find_availability`: skips the standalone
/// `no_candidate_in_window` pass because `find_availability` rejects invalid
/// requests before emitting warnings and computes `no_candidate_in_window`
/// directly from the `allowed` sets `eval::search_settings_resolved` builds.
pub(crate) fn validate_for_search<'a>(
    engine: &Engine,
    request: &'a Request,
) -> ValidatedSearch<'a> {
    validated_search(engine, request, false)
}

/// Validates a search, optionally running the standalone
/// `no_candidate_in_window` pass.
fn validated_search<'a>(
    engine: &Engine,
    request: &'a Request,
    check_windows: bool,
) -> ValidatedSearch<'a> {
    // A search judges only the starts inside its window, so a `working_days`
    // horizon past the window's end allows every one of them: the calendar walk is
    // bounded there rather than run to the end of the supported calendar.
    let mut common = common_checks(
        engine,
        request.eval_input(),
        Some(request),
        Some(request.goal.search_window.end()),
    );
    // A request the cheap caps, duration bounds or explanation limit rejected is
    // answered by that phase alone: the structural matching and candidate
    // generation a search check would pay for is exactly the work it refused.
    let (candidates, cursor) = if common.stopped_at_cap {
        (Vec::new(), None)
    } else {
        validate_search(
            engine,
            request,
            &common.schedules,
            &common.rules,
            check_windows,
            &mut common.diagnostics,
        )
    };
    let pre_resolved = common.take_pre_resolved(request.participants.len());
    ValidatedSearch {
        diagnostics: common.diagnostics,
        candidates,
        cursor,
        pre_resolved,
    }
}

/// The checks `check_slot` needs, returning both diagnostics and the resolved
/// calendars/schedules/rules/lead bounds so `slot_settings_resolved` does not
/// repeat them.
pub(crate) fn validate_for_slot<'a>(
    engine: &Engine,
    request: &'a SlotCheckRequest,
) -> (Diagnostics, Option<PreResolved<'a>>) {
    // A confirmation judges the start it proposes, which it may have chosen
    // outside the search window, so its horizons are resolved exactly.
    let mut common = common_checks(engine, request.eval_input(), None, None);
    let pre = common.take_pre_resolved(request.participants.len());
    (common.diagnostics, pre)
}

/// What the checks every request needs found, and whether the cheap phase stopped
/// them.
#[derive(Default)]
struct CommonChecks<'a> {
    diagnostics: Diagnostics,
    /// Whether the request was rejected by the cheap caps or duration bounds, so
    /// no later check saw it. [`validate`] then has no search to add.
    stopped_at_cap: bool,
    calendars: Option<BTreeMap<String, WorkingCalendar>>,
    schedules: Vec<Option<ZoneSchedule>>,
    rules: Vec<Applicable<'a>>,
    lead_bounds: BTreeMap<usize, StartBound>,
}

impl<'a> CommonChecks<'a> {
    /// Extracts [`PreResolved`] when every calendar, schedule and rule selection
    /// was resolved cleanly.
    fn take_pre_resolved(&mut self, participant_count: usize) -> Option<PreResolved<'a>> {
        let calendars = self.calendars.take()?;
        if self.schedules.len() != participant_count || self.rules.len() != participant_count {
            return None;
        }
        let schedules: Option<Vec<ZoneSchedule>> =
            std::mem::take(&mut self.schedules).into_iter().collect();
        Some(PreResolved {
            calendars,
            schedules: schedules?,
            rules: std::mem::take(&mut self.rules),
            lead_bounds: std::mem::take(&mut self.lead_bounds),
        })
    }
}

fn common_checks<'a>(
    engine: &Engine,
    input: EvalInput<'a>,
    search: Option<&Request>,
    horizon_end: Option<Instant>,
) -> CommonChecks<'a> {
    let mut common = CommonChecks::default();

    // The configured caps and the durations a request may name are cheap to check
    // and bound every later pass, so they run before the structural, requirement
    // and matching work. A request past one is reported without paying for the
    // work it would have justified: a huge rule set or requirement graph never
    // reaches the flow construction that made it expensive. The explanation cap
    // is search-only, so only a search supplies that field; a confirmation never
    // reads or validates one.
    if let Some(request) = search {
        limits::check_explain_limit(engine, request, &mut common.diagnostics);
    }
    limits::check_limits(engine, input, &mut common.diagnostics);
    limits::check_durations(engine, input, &mut common.diagnostics);
    if !common.diagnostics.is_valid() {
        common.stopped_at_cap = true;
        return common;
    }

    let structure = shape::check_structure(engine, input, &mut common.diagnostics);
    common.schedules = structure.schedules;
    common.calendars = structure.calendars;
    // A goal that is not exactly one part is rejected by `part_count`, and the
    // requirement of a request the engine will not book is work nobody asked for:
    // a large multi-part goal would pay for every part's matching to answer a
    // question the part count already settled.
    if input.parts.len() == 1 {
        requirements::check_requirement(input, &structure.participant_ids, &mut common.diagnostics);
    }

    let Some(part) = input.part() else {
        return common;
    };
    let db = engine.time_zone_database();
    let Ok(event) = db.zone(input.zone.as_str()) else {
        return common;
    };

    warnings::check_rule_reachability(input, &part.tags, &mut common.diagnostics);
    warnings::warn_about_ignored_resource_holds(input, &part.tags, &mut common.diagnostics);
    warnings::warn_about_keyless_blocks(input, &part.tags, &mut common.diagnostics);

    // Select applicable rules once per participant and reuse them across the
    // horizon warnings, standalone window warnings, and evaluation. The booking
    // half of applicability — `when`, and a cap's `count` — is decided once here
    // rather than once per participant, and every `who` is prepared for repeated
    // matching, so the request's cost follows its rules rather than its rules
    // times its participants.
    let matcher = RuleMatcher::new(input.rules, &part.tags);
    let mut applicable_rules = Vec::with_capacity(input.participants.len());
    for participant in input.participants {
        applicable_rules.push(matcher.select(participant.context()));
    }

    // The calendars were already resolved once by `check_calendars`. One that
    // could not be resolved is an error `check_calendars` already reported, so
    // the horizon warnings are skipped rather than re-resolving every calendar.
    if let Some(calendars) = &common.calendars {
        // A horizon's bound depends on `now`, the calendars and the event zone, and
        // not on the participant whose rule it came from: resolving it per rule
        // position means a `working_days` maximum walks its calendar once however
        // many participants the rule applies to.
        let mut bounds: BTreeMap<usize, StartBound> = BTreeMap::new();
        for (participant, applicable) in input.participants.iter().zip(&applicable_rules) {
            warnings::warn_if_horizon_ends_first(
                calendars,
                input,
                applicable,
                &participant.id,
                &event,
                horizon_end,
                &mut bounds,
                &mut common.diagnostics,
            );
        }
        common.lead_bounds = bounds;
    }
    common.rules = applicable_rules;

    common
}

/// The checks a search needs and a single proposed booking does not: the shape and
/// the limits of candidate generation, the resume point `request.cursor` names,
/// and (when `check_windows` is set) whether any candidate's occupied range fits
/// inside every window that applies.
///
/// The starts it generated and the decoded resume point come back to the caller,
/// which evaluates exactly those. The list is empty for a request that produces no
/// start and for one these checks stopped short of, which they only do when they
/// reject it.
fn validate_search<'a>(
    engine: &Engine,
    request: &'a Request,
    schedules: &[Option<ZoneSchedule>],
    applicable_rules: &[Applicable<'a>],
    check_windows: bool,
    diagnostics: &mut Diagnostics,
) -> (Vec<Instant>, Option<Instant>) {
    shape::check_search_shape(engine, request, diagnostics);
    // Decoded once, in the same pass that judges the grid and the candidate
    // starts: the resume point evaluation uses is this value, never a second
    // decode.
    let cursor = shape::check_cursor(request, diagnostics);
    // Candidate generation is bounded by the configured maximum plus one: the
    // limits check only needs to know whether a request exceeds it, and a search
    // window a caller wrote past every limit must not allocate a start per minute
    // of it twice. A caller's own start list states its size up front, so one past
    // the maximum is reported without sorting or copying a single start.
    let limit = engine.limits().max_candidate_starts;
    let declared_too_long = request
        .goal
        .candidates
        .as_ref()
        .is_some_and(|candidates| candidates.len() > limit);
    let candidates = if declared_too_long {
        Vec::new()
    } else {
        match candidate_starts_limited(engine, request, limit.saturating_add(1)) {
            Ok(candidates) => candidates,
            // Generation can only fail where the request names something the
            // database cannot resolve, or a grid whose dates cannot be walked.
            // That is reported here rather than replaced by an empty search, so a
            // caller reads the cause instead of "nothing is bookable". It is
            // reported at the field that wrote it even where a structural check
            // already named the same mistake, which is what keeps one bad name
            // from hiding another. Generation resolves the goal's zone first and a
            // grid that names no zone uses it, so a failure past that point is the
            // grid's: the zone it names, or its walk.
            Err(err) => {
                let at = if engine
                    .time_zone_database()
                    .zone(request.goal.zone.as_str())
                    .is_err()
                {
                    "/goal/zone".to_owned()
                } else {
                    "/goal/grid".to_owned()
                };
                diagnostics
                    .errors
                    .push(Diagnostic::new(err.code(), err.to_string()).with_path(at));
                return (Vec::new(), cursor);
            }
        }
    };

    limits::check_search_limits(engine, request, &candidates, diagnostics);

    // The warning is a claim about the starts generation produced, so it is made
    // only for a list that is complete and non-empty. Generation stopped at the
    // configured maximum plus one never produced the starts past that point — one
    // of which might have fitted — so their absence proves nothing; and a list
    // with no start (a declared list past the cap, or a grid that landed nowhere)
    // has nothing to judge. Either way no participant's schedule or windows are
    // resolved to answer a question the list cannot.
    if !check_windows
        || candidates.is_empty()
        || candidates.len() > engine.limits().max_candidate_starts
    {
        return (candidates, cursor);
    }
    let within_window_limit =
        limits::search_window_within_limit(engine.limits(), request.goal.search_window);
    // An over-cap search window driven by a grid (e.g. 125 years at 1440m step)
    // can stay under `max_candidate_starts` while spanning hundreds of legal
    // envelopes: refuse window building here just as an over-cap candidate list
    // is skipped. Explicit candidate lists on an over-cap window are still judged
    // when their total grouped envelope work stays inside `envelope_limit`.
    if !within_window_limit && request.goal.candidates.is_none() {
        return (candidates, cursor);
    }
    let envelope_limit = limits::search_envelope_limit(engine.limits());

    let Some(part) = request.goal.part() else {
        return (candidates, cursor);
    };
    let db = engine.time_zone_database();
    let Ok(event) = db.zone(request.goal.zone.as_str()) else {
        return (candidates, cursor);
    };

    // Precompute candidate occupied spans once for participants using the part's
    // default travel (no `by_participant` override), avoiding up to
    // `participants × candidates` redundant span allocations.
    let default_spans = warnings::candidate_occupied_spans(part, None, &candidates);
    if within_window_limit {
        warnings::warn_windows_within_limit(
            db,
            &event,
            request,
            part,
            schedules,
            applicable_rules,
            &candidates,
            &default_spans,
            diagnostics,
        );
        return (candidates, cursor);
    }

    // Over-cap search window with explicit `goal.candidates`: reuse memoized
    // fixed-zone/fixed-home windows per envelope span and refuse any participant
    // whose total grouped envelope work exceeds `envelope_limit`.
    let mut memos: BTreeMap<MinuteSpan, FixedMinutes<'a>> = BTreeMap::new();
    for (index, participant) in request.participants.iter().enumerate() {
        let Some(schedule) = schedules.get(index).and_then(Option::as_ref) else {
            continue;
        };
        let Some(applicable) = applicable_rules.get(index) else {
            continue;
        };
        if applicable.windows.is_empty() {
            continue;
        }
        let override_spans;
        let spans = if part.travel.by_participant.contains_key(&participant.id) {
            override_spans =
                warnings::candidate_occupied_spans(part, Some(&participant.id), &candidates);
            &override_spans
        } else {
            &default_spans
        };
        warnings::warn_if_no_candidate_fits_window_over_cap(
            db,
            &event,
            schedule,
            participant.zone.as_str(),
            &participant.id,
            &applicable.windows,
            spans,
            envelope_limit,
            &mut memos,
            diagnostics,
        );
    }
    (candidates, cursor)
}
