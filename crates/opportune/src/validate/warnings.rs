//! Search-window and advisory warnings: unreachable rules and selectors,
//! ignored resource holds, keyless pooled-cap blocks, lead-time horizons, and
//! candidate window fit.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::error::{Diagnostic, Diagnostics};
use crate::eval::{FixedMinutes, Settings, WindowContext, padded_range, resolve_lead_bound};
use crate::intervals::{IntervalSet, Span as MinuteSpan};
use crate::model::{
    Block, Cap, CapPer, Part, ParticipantKind, Request, Rule, RuleKind, Span, Term,
};
use crate::occupancy;
use crate::rules::{Applicable, named_tags};
use crate::tags::Tag;
use crate::time::{
    Instant, StartBound, TimeZoneDatabase, WindowSpec, WorkingCalendar, Zone, ZoneSchedule,
};

/// Appends `no_candidate_in_window` warnings for a valid search directly from
/// the `allowed` sets already built by `eval::search_settings_resolved`.
pub(crate) fn append_window_warnings(settings: &Settings<'_>, warnings: &mut Vec<Diagnostic>) {
    if settings.candidates.is_empty() {
        return;
    }
    for participant in &settings.participants {
        let Some(allowed) = &participant.allowed else {
            continue;
        };
        let mut any_span = false;
        let mut inside = false;
        for &start in &settings.candidates {
            let Some(span) = occupied_span(settings.part, &participant.participant.id, start)
            else {
                continue;
            };
            let Ok(minutes) = MinuteSpan::new(span.start().minutes(), span.end().minutes()) else {
                continue;
            };
            any_span = true;
            if allowed.contains_span(&minutes) {
                inside = true;
                break;
            }
        }
        if any_span && !inside {
            push_no_candidate_in_window(&participant.participant.id, warnings);
        }
    }
}

/// Checks `no_candidate_in_window` for a search within `max_search_window_days`,
/// sharing one [`FixedMinutes`] memo over `padded_range` across every participant.
#[allow(clippy::too_many_arguments)]
pub(super) fn warn_windows_within_limit<'a>(
    db: &TimeZoneDatabase,
    event: &Zone,
    request: &'a Request,
    part: &Part,
    schedules: &[Option<ZoneSchedule>],
    applicable_rules: &[Applicable<'a>],
    candidates: &[Instant],
    default_spans: &[MinuteSpan],
    diagnostics: &mut Diagnostics,
) {
    let Ok(judged) = padded_range(&request.goal, part) else {
        return;
    };
    let mut fixed = FixedMinutes::default();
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
            override_spans = candidate_occupied_spans(part, Some(&participant.id), candidates);
            &override_spans
        } else {
            default_spans
        };
        if spans.is_empty() {
            continue;
        }
        let ctx = WindowContext {
            db,
            schedule,
            home_zone_name: participant.zone.as_str(),
            event,
            judged,
        };
        let mut allowed: Option<Arc<IntervalSet>> = None;
        let mut failed_build = false;
        for &(_, position, spec) in &applicable.windows {
            let Ok(minutes) = fixed.window(position, spec, &ctx) else {
                failed_build = true;
                break;
            };
            allowed = Some(match allowed {
                Some(current) => Arc::new(current.intersection(&minutes)),
                None => minutes,
            });
            if allowed.as_ref().is_some_and(|set| set.is_empty()) {
                break;
            }
        }
        let inside = !failed_build
            && allowed.is_some_and(|allowed| spans.iter().any(|span| allowed.contains_span(span)));
        if !inside {
            push_no_candidate_in_window(&participant.id, &mut diagnostics.warnings);
        }
    }
}

/// Warns about selectors and `when` clauses that can never match.
pub(super) fn check_rule_reachability(
    request: &Request,
    part_tags: &[Tag],
    diagnostics: &mut Diagnostics,
) {
    let mut reported = BTreeSet::new();
    let mut present = BTreeSet::new();
    for (position, rule) in request.rules.iter().enumerate() {
        if !rule.when.matches_item(part_tags) {
            diagnostics.warnings.push(
                Diagnostic::new(
                    "when_matches_no_part",
                    format!(
                        "rule `{}` can never apply: its `when` matches no part of this request",
                        rule.id
                    ),
                )
                .with_path(format!("/rules/{position}/when")),
            );
        }
        // A cap applies only when its `when` and its `count` both match the
        // booking, so a `count` matching no part leaves a cap that selects this
        // booking counting nothing at all.
        if let RuleKind::Cap(cap) = &rule.kind
            && rule.when.matches_item(part_tags)
            && !cap.count.matches_item(part_tags)
        {
            diagnostics.warnings.push(
                Diagnostic::new(
                    "count_matches_no_part",
                    format!(
                        "cap `{}` selects this booking but its `count` matches no part of it, so \
                         it constrains nothing: check `params/count`",
                        rule.id
                    ),
                )
                .with_path(format!("/rules/{position}/params/count")),
            );
        }
        warn_about_absent_tags(
            named_tags(&rule.who)
                .into_iter()
                .map(|tag| (tag, format!("/rules/{position}/who"))),
            request,
            &mut reported,
            &mut present,
            diagnostics,
        );
    }
    // A requirement's selector names participant tags too, and it does so
    // whether or not the request carries a rule: a `not` over a mistyped tag
    // matches every host without saying so.
    let requirement_tags: Vec<(&Tag, String)> = request
        .goal
        .parts
        .iter()
        .enumerate()
        .flat_map(|(part_index, part)| {
            part.requirement
                .terms
                .iter()
                .enumerate()
                .filter_map(move |(term_index, term)| match term {
                    Term::AtLeast { of, .. } => Some((
                        of,
                        format!("/goal/parts/{part_index}/requirement/all/{term_index}"),
                    )),
                    Term::Person { .. } => None,
                })
        })
        .flat_map(|(selector, path)| {
            named_tags(selector)
                .into_iter()
                .map(move |tag| (tag, path.clone()))
        })
        .collect();
    warn_about_absent_tags(
        requirement_tags,
        request,
        &mut reported,
        &mut present,
        diagnostics,
    );
}

/// Warns about a status policy that ignores a resource participant's blocks.
///
/// An entry that ignores a status is usually a statement about people — an
/// unconfirmed invite does not take a human's time — but the default `who` is every
/// host, so the same entry also drops a conference room's hold and a second booking
/// can be offered over it. A policy scoped to resources on purpose is reported too,
/// because the guard reads the rule and not the caller's intent, and it reads
/// neither the entry's status nor whether the rule also reaches a person: the
/// message therefore states what the policy does to a room and offers the narrower
/// `who` conditionally rather than claiming a reach it never checked.
///
/// Only a rule that can apply to this booking and selects a resource participant
/// the request actually carries is reported, so a request naming only people is
/// never warned about and needs no `kind` clause to stay quiet.
pub(super) fn warn_about_ignored_resource_holds(
    request: &Request,
    part_tags: &[Tag],
    diagnostics: &mut Diagnostics,
) {
    for (position, rule) in request.rules.iter().enumerate() {
        let RuleKind::StatusPolicy(policy) = &rule.kind else {
            continue;
        };
        if !rule.when.matches_item(part_tags)
            || !policy
                .entries
                .iter()
                .any(|entry| entry.effect == crate::model::StatusEffect::Ignore)
        {
            continue;
        }
        let mut selected = request
            .participants
            .iter()
            .filter(|participant| participant.kind == ParticipantKind::Resource)
            .filter(|participant| rule.who.matches_participant(participant.context()))
            .map(|participant| participant.id.as_str());
        let Some(first) = selected.next() else {
            continue;
        };
        let others = match selected.count() {
            0 => String::new(),
            count => format!(" and {count} more"),
        };
        diagnostics.warnings.push(
            Diagnostic::new(
                "status_policy_ignores_resource",
                format!(
                    "status policy `{}` ignores blocks for resource participant `{first}`{others}, \
                     so a block it matches on that room is read as free rather than as taken and a \
                     second booking can be offered over it: if the policy is meant for people, \
                     scope `who` to `{{ \"kind\": \"person\" }}`",
                    rule.id
                ),
            )
            .with_path(format!("/rules/{position}")),
        );
    }
}

/// Warns about blocks with no event key that a pooled cap counts.
///
/// A keyless block counts once per calendar it appears on, so the same event
/// copied onto two calendars without a shared key counts twice toward a pooled
/// cap. One warning per participant and cap keeps a large calendar from burying
/// the rest of the diagnostics.
///
/// The work is bounded by what the warning can be about rather than by the size of
/// the request: a request with no pooled cap that counts this booking is answered
/// before any calendar is read, and a participant's keyless blocks are collected
/// once, the first time a pooled cap selects them, so a participant no pooled cap
/// names is never scanned and nothing is retained for them.
pub(super) fn warn_about_keyless_blocks(
    request: &Request,
    part_tags: &[Tag],
    diagnostics: &mut Diagnostics,
) {
    let pooled: Vec<(&Rule, &Cap)> = request
        .rules
        .iter()
        .filter_map(|rule| match &rule.kind {
            RuleKind::Cap(cap)
                if cap.per == CapPer::Pooled
                    && rule.when.matches_item(part_tags)
                    && cap.count.matches_item(part_tags) =>
            {
                Some((rule, cap))
            }
            _ => None,
        })
        .collect();
    if pooled.is_empty() {
        return;
    }
    let mut keyless: Vec<Option<Vec<&Block>>> = vec![None; request.participants.len()];
    for (rule, cap) in pooled {
        for (index, participant) in request.participants.iter().enumerate() {
            if !rule.who.matches_participant(participant.context()) {
                continue;
            }
            let blocks = keyless[index].get_or_insert_with(|| {
                participant
                    .blocks()
                    .iter()
                    // An all-day block never counts toward a cap, so it cannot
                    // be counted one by one however it is keyed.
                    .filter(|block| !block.all_day && block.event_key.is_none())
                    .collect()
            });
            let missing = blocks
                .iter()
                .filter(|block| cap.count.matches_item(&block.tags))
                .count();
            if missing == 0 {
                continue;
            }
            diagnostics.warnings.push(
                Diagnostic::new(
                    "block_missing_event_key",
                    format!(
                        "participant `{}` holds {missing} block(s) with no event key that pooled cap \
                         `{}` counts one by one; give them a key or an occurrence, or a copy on \
                         another calendar counts twice",
                        participant.id, rule.id
                    ),
                )
                .with_path(format!("/participants/{index}/calendar")),
            );
        }
    }
}

/// Warns once per tag that no participant carries, which makes every selector
/// naming it match nobody — or, under `not`, everybody.
fn warn_about_absent_tags<'a>(
    tags: impl IntoIterator<Item = (&'a Tag, String)>,
    request: &Request,
    reported: &mut BTreeSet<&'a str>,
    present: &mut BTreeSet<&'a str>,
    diagnostics: &mut Diagnostics,
) {
    for (tag, path) in tags {
        let name = tag.as_str();
        // Check cached presence/absence before scanning participants so repeated
        // tags across rules and terms scan the participant list at most once.
        if reported.contains(name) || present.contains(name) {
            continue;
        }
        let carried = request.participants.iter().any(|participant| {
            participant
                .tags
                .iter()
                .any(|item| tag.is_ancestor_or_self_of(item))
        });
        if carried {
            present.insert(name);
        } else {
            reported.insert(name);
            diagnostics.warnings.push(
                Diagnostic::new(
                    "selector_matches_no_participant",
                    format!(
                        "no participant carries `{tag}`, so a selector naming it matches nobody"
                    ),
                )
                .with_path(path),
            );
        }
    }
}

/// Candidate occupied spans for `participant` (or the part's default travel
/// when `participant` is `None`).
pub(super) fn candidate_occupied_spans(
    part: &Part,
    participant: Option<&str>,
    candidates: &[Instant],
) -> Vec<MinuteSpan> {
    let (before, after) = match participant {
        Some(id) => part.travel.for_participant(id),
        None => (part.travel.before, part.travel.after),
    };
    candidates
        .iter()
        .filter_map(|&start| {
            if occupancy::overflow(start, part.duration, before, after).is_some() {
                return None;
            }
            let span = Span::new(
                Instant::from_minutes(start.minutes() - before.minutes()).ok()?,
                Instant::from_minutes(start.minutes() + part.duration.minutes() + after.minutes())
                    .ok()?,
            )
            .ok()?;
            MinuteSpan::new(span.start().minutes(), span.end().minutes()).ok()
        })
        .collect()
}

/// Pushes one `no_candidate_in_window` warning for `participant`.
fn push_no_candidate_in_window(participant: &str, warnings: &mut Vec<Diagnostic>) {
    warnings.push(
        Diagnostic::new(
            "no_candidate_in_window",
            format!(
                "no candidate's booking and travel fits inside every window that applies to \
                 `{participant}`"
            ),
        )
        .with_path("/goal/search_window".to_owned()),
    );
}

/// Over-cap search window warning check for explicit `goal.candidates`.
///
/// Groups distant candidates into bounded envelopes of width `<= envelope_limit`
/// and refuses to build windows when total grouped work exceeds `envelope_limit`
/// (preventing a 125-year candidate list from bypassing `max_search_window_days`).
#[allow(clippy::too_many_arguments)]
pub(super) fn warn_if_no_candidate_fits_window_over_cap<'a>(
    db: &TimeZoneDatabase,
    event: &Zone,
    schedule: &ZoneSchedule,
    home_zone_name: &'a str,
    participant: &str,
    windows: &[(&'a str, usize, &'a WindowSpec)],
    spans: &[MinuteSpan],
    envelope_limit: i64,
    memos: &mut BTreeMap<MinuteSpan, FixedMinutes<'a>>,
    diagnostics: &mut Diagnostics,
) {
    if windows.is_empty() || spans.is_empty() {
        return;
    }
    let mut groups: Vec<(usize, usize, MinuteSpan)> = Vec::new();
    let mut total_work = 0_i64;
    let mut from = 0;
    while from < spans.len() {
        let mut until = from + 1;
        while until < spans.len()
            && spans[until].end().saturating_sub(spans[from].start()) <= envelope_limit
        {
            until += 1;
        }
        let Ok(occupied) = MinuteSpan::new(spans[from].start(), spans[until - 1].end()) else {
            from = until;
            continue;
        };
        let group_work = occupied.end().saturating_sub(occupied.start()).max(1_440);
        total_work = total_work.saturating_add(group_work);
        if total_work > envelope_limit {
            return;
        }
        groups.push((from, until, occupied));
        from = until;
    }
    let mut inside = false;
    for (from, until, occupied) in groups {
        let group = &spans[from..until];
        let memo = memos.entry(occupied).or_default();
        let ctx = WindowContext {
            db,
            schedule,
            home_zone_name,
            event,
            judged: occupied,
        };
        let mut allowed: Option<Arc<IntervalSet>> = None;
        let mut failed_build = false;
        for &(_, position, spec) in windows {
            let Ok(minutes) = memo.window(position, spec, &ctx) else {
                failed_build = true;
                break;
            };
            allowed = Some(match allowed {
                Some(current) => Arc::new(current.intersection(&minutes)),
                None => minutes,
            });
            if allowed.as_ref().is_some_and(|set| set.is_empty()) {
                break;
            }
        }
        if !failed_build
            && allowed.is_some_and(|allowed| group.iter().any(|span| allowed.contains_span(span)))
        {
            inside = true;
            break;
        }
    }
    if !inside {
        push_no_candidate_in_window(participant, &mut diagnostics.warnings);
    }
}

/// The range a candidate start occupies for `participant`: the booking plus the
/// travel they need, or `None` when the model cannot name one of its endpoints
/// and no offer could report it.
fn occupied_span(part: &Part, participant: &str, start: Instant) -> Option<Span> {
    let (before, after) = part.travel.for_participant(participant);
    if occupancy::overflow(start, part.duration, before, after).is_some() {
        return None;
    }
    Span::new(
        Instant::from_minutes(start.minutes() - before.minutes()).ok()?,
        Instant::from_minutes(start.minutes() + part.duration.minutes() + after.minutes()).ok()?,
    )
    .ok()
}

/// Warns when the `lead_time` maximum ends before the earliest start the minimum
/// notice allows, which is a request no start can satisfy.
///
/// `horizon_end` is the latest instant this pipeline will judge, passed to a
/// `working_days` maximum so its calendar walk stops at the horizon; it is `None`
/// for a confirmation, whose start is not known yet.
#[allow(clippy::too_many_arguments)]
pub(super) fn warn_if_horizon_ends_first(
    calendars: &BTreeMap<String, WorkingCalendar>,
    request: &Request,
    applicable: &Applicable<'_>,
    participant: &str,
    event: &Zone,
    horizon_end: Option<Instant>,
    bounds: &mut BTreeMap<usize, StartBound>,
    diagnostics: &mut Diagnostics,
) {
    if applicable.lead_max.is_empty() {
        return;
    }
    let travel_before = request.goal.parts.first().map_or(0, |part| {
        part.travel.for_participant(participant).0.minutes()
    });
    // The earliest start a booking can take. Past the last supported instant no
    // start exists at all, so the comparison moves to that instant rather than
    // being dropped: a finite maximum that ends earlier still explains why the
    // search cannot return an offer.
    let earliest = Instant::from_minutes(
        request
            .now
            .minutes()
            .saturating_add(applicable.lead_min.minutes())
            .saturating_add(travel_before)
            .min(Instant::MAX.minutes()),
    )
    .expect("a start no earlier than `now` and no later than `Instant::MAX` is supported");
    for lead in &applicable.lead_max {
        let bound = if let Some(bound) = bounds.get(&lead.position) {
            bound.clone()
        } else {
            let Ok(bound) =
                resolve_lead_bound(request.now, calendars, lead.max, event, horizon_end)
            else {
                continue;
            };
            bounds.insert(lead.position, bound.clone());
            bound
        };
        if !bound.allows(earliest) {
            diagnostics.warnings.push(
                Diagnostic::new(
                    "horizon_before_earliest_start",
                    format!(
                        "the `lead_time` maximum ends before `{earliest}`, the earliest start \
                         `{participant}`'s notice allows"
                    ),
                )
                .with_path(format!("/rules/{}/params/max", lead.position)),
            );
            return;
        }
    }
}
