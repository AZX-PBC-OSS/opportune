//! Rule validation: scoped rule-ID uniqueness, zones, calendars, status policy
//! entries, and selector validity.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use crate::error::{Diagnostic, Diagnostics};
use crate::model::{CapPer, EvalInput, LeadTimeMax, Rule, RuleKind};
use crate::rules::{explicit_participant_ids, named_ids, names_participants};
use crate::time::{RuleZone, TimeZoneDatabase};

/// The participants a rule ID is already claimed for, which decides whether a
/// later rule with the same ID collides.
enum RuleIdScope<'a> {
    /// A rule whose `who` has no explicit participant-ID bound, so collision
    /// checking conservatively treats it as pool-wide.
    Global,
    /// The participants the ID is claimed for by rules that selected an explicit
    /// ID set.
    Scoped(BTreeSet<&'a str>),
}

/// Rule IDs, zones, and clauses that can never match.
///
/// A rule ID has to identify the rule that excluded a booking without misleading
/// the caller, and two rules may share one when no participant can ever be judged
/// by both: their `who` selectors name disjoint participant ID sets. A rule whose
/// `who` bounds no participant IDs keeps the ID to itself.
pub(super) fn check_rules(
    db: &TimeZoneDatabase,
    input: EvalInput<'_>,
    participant_ids: &BTreeSet<&str>,
    diagnostics: &mut Diagnostics,
) {
    let mut rule_scopes: BTreeMap<&str, RuleIdScope<'_>> = BTreeMap::new();
    for (position, rule) in input.rules.iter().enumerate() {
        let id_empty = rule.id.trim().is_empty();
        if id_empty {
            diagnostics.errors.push(
                Diagnostic::new(
                    "rule_id_empty",
                    format!(
                        "rule {position} has an empty or whitespace-only ID, so no finding or reason \
                         could cite it"
                    ),
                )
                .with_path(format!("/rules/{position}/id")),
            );
        }
        // An empty ID is no identity at all, so it claims the ID pool-wide and
        // collides with every other empty one however each rule's `who` is scoped.
        let scope = if id_empty {
            None
        } else {
            explicit_participant_ids(&rule.who)
        };
        claim_rule_id(&mut rule_scopes, position, rule, scope, diagnostics);
        check_rule_zones(db, input, position, rule, diagnostics);
        // `late_after` is the evening threshold and `not_before` the next
        // morning's, so a rule whose late threshold is not after its early one has
        // its two arguments the wrong way round far more often than it means the
        // window it describes.
        if let RuleKind::Rest(rest) = &rule.kind
            && rest.late_after <= rest.not_before
        {
            diagnostics.warnings.push(
                Diagnostic::new(
                    "rest_window_overlaps_day",
                    format!(
                        "rest rule `{}` has `late_after` ({}) at or before `not_before` ({}): \
                         `late_after` is the evening threshold and `not_before` the next \
                         morning's, so this order does not protect the night between a late \
                         finish and an early start",
                        rule.id, rest.late_after, rest.not_before
                    ),
                )
                .with_path(format!("/rules/{position}/params")),
            );
        }
        if names_participants(&rule.when) {
            diagnostics.errors.push(
                Diagnostic::new(
                    "selector_not_for_items",
                    format!(
                        "rule `{}` matches part tags with an `ids`, `role` or `kind` clause, which \
                         can never match a part's tags",
                        rule.id
                    ),
                )
                .with_path(format!("/rules/{position}/when")),
            );
        }
        for id in named_ids(&rule.who) {
            if !participant_ids.contains(id) {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "participant_unknown",
                        format!(
                            "rule `{}` names participant `{id}` in `who`, which the request does not \
                             carry",
                            rule.id
                        ),
                    )
                    .with_path(format!("/rules/{position}/who")),
                );
            }
        }
    }
}

/// Claims `rule`'s ID for the participants `scope` says it can select, reporting
/// a conservative global collision or a participant two scoped rules share.
///
/// `scope` is `None` for a rule that bounds no participant IDs — including an
/// empty ID, which is no identity at all — so it claims the ID outright: whoever
/// held it before is a duplicate, and every later rule of the same ID collides.
fn claim_rule_id<'a>(
    rule_scopes: &mut BTreeMap<&'a str, RuleIdScope<'a>>,
    position: usize,
    rule: &'a Rule,
    scope: Option<BTreeSet<&'a str>>,
    diagnostics: &mut Diagnostics,
) {
    let Some(ids) = scope else {
        if rule_scopes
            .insert(rule.id.as_str(), RuleIdScope::Global)
            .is_some()
        {
            push_rule_id_duplicate(position, rule.id.as_str(), None, diagnostics);
        }
        return;
    };
    match rule_scopes.entry(rule.id.as_str()) {
        Entry::Vacant(entry) => {
            entry.insert(RuleIdScope::Scoped(ids));
        }
        Entry::Occupied(mut entry) => match entry.get_mut() {
            // A global claim proves a collision, but not which participants the
            // earlier rule actually selects. Only scoped intersections name one.
            RuleIdScope::Global => {
                push_rule_id_duplicate(position, rule.id.as_str(), None, diagnostics);
            }
            RuleIdScope::Scoped(seen) => {
                if let Some(overlap) = ids.intersection(seen).next().copied() {
                    push_rule_id_duplicate(position, rule.id.as_str(), Some(overlap), diagnostics);
                }
                // The ID is now claimed for every participant either rule selects,
                // so a third rule overlapping any of them is caught too.
                seen.extend(ids);
            }
        },
    }
}

/// Reports the rule at `position` reusing an ID another rule already claimed.
///
/// `overlap` names a participant in both explicit ID bounds, which the message
/// states so a caller sees why the two cannot share the ID rather than only that
/// it is taken.
fn push_rule_id_duplicate(
    position: usize,
    id: &str,
    overlap: Option<&str>,
    diagnostics: &mut Diagnostics,
) {
    let message = match overlap {
        Some(overlap) => format!(
            "rule ID `{id}` appears more than once: the rules' explicit participant scopes both \
             include `{overlap}`"
        ),
        None => format!("rule ID `{id}` appears more than once"),
    };
    diagnostics.errors.push(
        Diagnostic::new("rule_id_duplicate", message).with_path(format!("/rules/{position}/id")),
    );
}

/// The zones a rule names, and the entries a status policy has to be able to
/// match.
fn check_rule_zones(
    db: &TimeZoneDatabase,
    input: EvalInput<'_>,
    position: usize,
    rule: &Rule,
    diagnostics: &mut Diagnostics,
) {
    let mut named_zone = |name: &crate::time::ZoneName, what: &str| {
        if let Err(err) = db.zone(name.as_str()) {
            diagnostics.errors.push(
                Diagnostic::new(err.code(), format!("rule `{}` {what} zone: {err}", rule.id))
                    .with_path(format!("/rules/{position}/params/zone")),
            );
        }
    };
    match &rule.kind {
        RuleKind::Window(spec) => {
            if let RuleZone::Named(name) = spec.zone() {
                named_zone(name, "window");
            }
        }
        RuleKind::Blackout(spec) => {
            if let RuleZone::Named(name) = spec.zone() {
                named_zone(name, "blackout");
            }
        }
        RuleKind::LeadTime(lead_time) => {
            if let Some(LeadTimeMax::WorkingDays { calendar, .. }) = &lead_time.max
                && !input.calendars.contains_key(calendar)
            {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "calendar_unknown",
                        format!(
                            "rule `{}` names calendar `{calendar}`, which the request does not \
                             carry",
                            rule.id
                        ),
                    )
                    .with_path(format!("/rules/{position}/params/max/calendar")),
                );
            }
        }
        RuleKind::StatusPolicy(policy) => {
            for (entry_index, entry) in policy.entries.iter().enumerate() {
                if let Err(err) = entry.validate() {
                    diagnostics.errors.push(
                        Diagnostic::new(
                            err.code(),
                            format!("rule `{}` status policy: {err}", rule.id),
                        )
                        .with_path(format!("/rules/{position}/params/entries/{entry_index}")),
                    );
                }
                if let Some(selector) = &entry.tags
                    && names_participants(selector)
                {
                    diagnostics.errors.push(
                        Diagnostic::new(
                            "selector_not_for_items",
                            format!(
                                "rule `{}` matches block tags with an `ids`, `role` or `kind` clause, \
                                 which can never match a block's tags",
                                rule.id
                            ),
                        )
                        .with_path(format!(
                            "/rules/{position}/params/entries/{entry_index}/match"
                        )),
                    );
                }
            }
        }
        RuleKind::Cap(cap) => {
            if let RuleZone::Named(name) = &cap.zone {
                named_zone(name, "cap");
            }
            if cap.per == CapPer::Pooled && cap.zone == RuleZone::Participant {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "cap_pooled_participant_zone",
                        format!(
                            "rule `{}` is pooled, so it must read its buckets in `event` or a named \
                             zone: a pool has no single participant zone to bucket in",
                            rule.id
                        ),
                    )
                    .with_path(format!("/rules/{position}/params/zone")),
                );
            }
            if names_participants(&cap.count) {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "selector_not_for_items",
                        format!(
                            "rule `{}` counts events with an `ids`, `role` or `kind` clause, which can \
                             never match an event's tags",
                            rule.id
                        ),
                    )
                    .with_path(format!("/rules/{position}/params/count")),
                );
            }
        }
        // Neither a clearance nor a rest rule names a zone or a calendar: rest's
        // late and early hours are wall-clock times in the participant's own zone
        // at each instant.
        RuleKind::Clearance(_) | RuleKind::Rest(_) => {}
    }
}
