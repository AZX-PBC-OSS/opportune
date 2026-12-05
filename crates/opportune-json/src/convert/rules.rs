//! Conversions for rules and their kind-specific parameters.

use opportune::model::{
    BlockStatus, Cap, CapMeasure, CapPer, CapPeriod, Clearance, LeadTime, LeadTimeMax, Rest, Rule,
    RuleKind, StatusEffect, StatusPolicy, StatusPolicyEntry,
};
use opportune::time::{
    BlackoutSpan, BlackoutSpec, DateKey, DateRange, RuleZone, WallRange, Weekday, WeeklyKey,
    WindowSpec,
};

use crate::error::{JsonError, join_index, join_pointer};
use crate::primitives::{
    format_duration, parse_date, parse_date_range, parse_duration, parse_local_date_time,
    parse_time_of_day, parse_wall_range, parse_weekday, parse_weekdays,
};
use crate::wire::{
    BlackoutParams, BlackoutRule, CapParams, CapRule, ClearanceParams, ClearanceRule, DateMax,
    DaysMax, DurationMax, LeadTimeParams, LeadTimeRule, RestParams, RestRule, StatusPolicyParams,
    StatusPolicyRule, WindowParams, WindowRule, WireCapMeasure, WireCapPer, WireCapPeriod,
    WireLeadTimeMax, WireRule, WireSelector, WireSpan, WireStatus, WireStatusEffect,
    WireStatusPolicyEntry, WorkingDaysMax,
};

use super::selector::selector;
use super::zone;

// ---------------------------------------------------------------------------
// Wire to domain
// ---------------------------------------------------------------------------

/// The rules a wire document describes.
pub(super) fn rules(wire: &[WireRule], path: &str) -> Result<Vec<Rule>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, rule)| self::rule(rule, &join_index(path, index)))
        .collect()
}

/// One rule.
pub(crate) fn rule(wire: &WireRule, path: &str) -> Result<Rule, JsonError> {
    let params_path = join_pointer(path, "params");
    let (id, who, when, kind) = match wire {
        WireRule::Window(WindowRule {
            id,
            who,
            when,
            params,
        }) => (
            id,
            who,
            when,
            RuleKind::Window(window_params(params, &params_path)?),
        ),
        WireRule::Blackout(BlackoutRule {
            id,
            who,
            when,
            params,
        }) => (
            id,
            who,
            when,
            RuleKind::Blackout(blackout_params(params, &params_path)?),
        ),
        WireRule::Clearance(ClearanceRule {
            id,
            who,
            when,
            params,
        }) => (
            id,
            who,
            when,
            RuleKind::Clearance(clearance(params, &params_path)?),
        ),
        WireRule::LeadTime(LeadTimeRule {
            id,
            who,
            when,
            params,
        }) => (
            id,
            who,
            when,
            RuleKind::LeadTime(lead_time(params, &params_path)?),
        ),
        WireRule::StatusPolicy(StatusPolicyRule {
            id,
            who,
            when,
            params,
        }) => (
            id,
            who,
            when,
            RuleKind::StatusPolicy(status_policy(params, &params_path)?),
        ),
        WireRule::Rest(RestRule {
            id,
            who,
            when,
            params,
        }) => (id, who, when, RuleKind::Rest(rest(params, &params_path)?)),
        WireRule::Cap(CapRule {
            id,
            who,
            when,
            params,
        }) => (id, who, when, RuleKind::Cap(cap(params, &params_path)?)),
    };
    Ok(Rule {
        id: id.clone(),
        kind,
        who: selector(who, &join_pointer(path, "who"))?,
        when: selector(when, &join_pointer(path, "when"))?,
    })
}

/// A window specification.
fn window_params(wire: &WindowParams, path: &str) -> Result<WindowSpec, JsonError> {
    let zone = rule_zone(&wire.zone, &join_pointer(path, "zone"))?;
    let weekly_path = join_pointer(path, "weekly");
    let weekly = wire
        .weekly
        .iter()
        .map(|(key, hours)| {
            let key_path = join_pointer(&weekly_path, key);
            WeeklyKey::new(
                parse_weekdays(key, &key_path)?,
                wall_ranges(hours, &key_path)?,
            )
            .map_err(|err| JsonError::from_domain(err.into(), &key_path))
        })
        .collect::<Result<Vec<_>, _>>()?;
    let dates_path = join_pointer(path, "dates");
    let dates = wire
        .dates
        .iter()
        .map(|(key, hours)| {
            let key_path = join_pointer(&dates_path, key);
            DateKey::new(
                parse_date_range(key, &key_path)?,
                wall_ranges(hours, &key_path)?,
            )
            .map_err(|err| JsonError::from_domain(err.into(), &key_path))
        })
        .collect::<Result<Vec<_>, _>>()?;
    WindowSpec::new(zone, weekly, dates).map_err(|err| {
        // A repeated weekday is a fact about the whole `weekly` map, which is
        // where a caller has to look; a repeated date likewise for `dates`.
        let at = if err.code() == "window_weekday_repeated" {
            &weekly_path
        } else {
            &dates_path
        };
        JsonError::from_domain(err.into(), at)
    })
}

/// A blackout specification.
fn blackout_params(wire: &BlackoutParams, path: &str) -> Result<BlackoutSpec, JsonError> {
    let zone = rule_zone(&wire.zone, &join_pointer(path, "zone"))?;
    let spans_path = join_pointer(path, "spans");
    let spans = wire
        .spans
        .iter()
        .enumerate()
        .map(|(index, span)| {
            let span_path = join_index(&spans_path, index);
            BlackoutSpan::new(
                parse_local_date_time(&span.0, &join_index(&span_path, 0))?,
                parse_local_date_time(&span.1, &join_index(&span_path, 1))?,
            )
            .map_err(|err| JsonError::from_domain(err.into(), &span_path))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(BlackoutSpec::new(zone, spans))
}

/// The gaps a booking needs.
fn clearance(wire: &ClearanceParams, path: &str) -> Result<Clearance, JsonError> {
    Ok(Clearance {
        before: parse_duration(&wire.before, &join_pointer(path, "before"))?,
        after: parse_duration(&wire.after, &join_pointer(path, "after"))?,
        min_gap: parse_duration(&wire.min_gap, &join_pointer(path, "min_gap"))?,
    })
}

/// How soon and how far ahead a booking may start.
fn lead_time(wire: &LeadTimeParams, path: &str) -> Result<LeadTime, JsonError> {
    let max = wire
        .max
        .as_ref()
        .map(|max| lead_time_max(max, &join_pointer(path, "max")))
        .transpose()?;
    Ok(LeadTime {
        min: parse_duration(&wire.min, &join_pointer(path, "min"))?,
        max,
    })
}

/// A `lead_time` maximum.
fn lead_time_max(wire: &WireLeadTimeMax, path: &str) -> Result<LeadTimeMax, JsonError> {
    Ok(match wire {
        WireLeadTimeMax::Duration(DurationMax { duration }) => {
            LeadTimeMax::Duration(parse_duration(duration, &join_pointer(path, "duration"))?)
        }
        WireLeadTimeMax::Days(DaysMax { days }) => LeadTimeMax::Days(*days),
        WireLeadTimeMax::WorkingDays(WorkingDaysMax {
            working_days,
            calendar,
        }) => LeadTimeMax::WorkingDays {
            count: *working_days,
            calendar: calendar.clone(),
        },
        WireLeadTimeMax::Date(DateMax { date }) => {
            LeadTimeMax::Date(parse_date(date, &join_pointer(path, "date"))?)
        }
    })
}

/// How statuses and tags affect availability.
fn status_policy(wire: &StatusPolicyParams, path: &str) -> Result<StatusPolicy, JsonError> {
    let entries_path = join_pointer(path, "entries");
    let entries = wire
        .entries
        .iter()
        .enumerate()
        .map(|(index, entry)| status_policy_entry(entry, &join_index(&entries_path, index)))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(StatusPolicy { entries })
}

/// One status-policy entry.
fn status_policy_entry(
    wire: &WireStatusPolicyEntry,
    path: &str,
) -> Result<StatusPolicyEntry, JsonError> {
    let entry = StatusPolicyEntry {
        status: wire.status.map(status_of),
        tags: wire
            .matched
            .as_ref()
            .map(|matched| selector(matched, &join_pointer(path, "match")))
            .transpose()?,
        effect: match wire.effect {
            WireStatusEffect::Ignore => StatusEffect::Ignore,
            WireStatusEffect::Block => StatusEffect::Block,
        },
    };
    // An entry that names neither a status nor a selector could never apply while
    // reading as if it would, so it is rejected where it was written.
    entry
        .validate()
        .map_err(|err| JsonError::from_domain(err, path))?;
    Ok(entry)
}

/// The status a policy entry names, as the domain status it means.
fn status_of(status: WireStatus) -> BlockStatus {
    match status {
        WireStatus::Free => BlockStatus::Free,
        WireStatus::Tentative => BlockStatus::Tentative,
        WireStatus::Busy => BlockStatus::Busy,
    }
}

/// A rest rule.
fn rest(wire: &RestParams, path: &str) -> Result<Rest, JsonError> {
    Ok(Rest::new(
        parse_time_of_day(&wire.late_after, &join_pointer(path, "late_after"))?,
        parse_time_of_day(&wire.not_before, &join_pointer(path, "not_before"))?,
    ))
}

/// A cap.
fn cap(wire: &CapParams, path: &str) -> Result<Cap, JsonError> {
    Ok(Cap::new(
        selector(&wire.count, &join_pointer(path, "count"))?,
        match wire.measure {
            WireCapMeasure::Count => CapMeasure::Count,
            WireCapMeasure::Minutes => CapMeasure::Minutes,
        },
        wire.limit,
        match wire.period {
            WireCapPeriod::Day => CapPeriod::Day,
            WireCapPeriod::Week => CapPeriod::Week,
            WireCapPeriod::Month => CapPeriod::Month,
        },
        match wire.per {
            WireCapPer::Each => CapPer::Each,
            WireCapPer::Pooled => CapPer::Pooled,
        },
        rule_zone(&wire.zone, &join_pointer(path, "zone"))?,
        match &wire.week_starts {
            Some(day) => parse_weekday(day, &join_pointer(path, "week_starts"))?,
            None => Weekday::Monday,
        },
    ))
}

/// The rule zone a wire document names.
fn rule_zone(name: &str, path: &str) -> Result<RuleZone, JsonError> {
    match name {
        "participant" => Ok(RuleZone::Participant),
        "event" => Ok(RuleZone::Event),
        other => Ok(RuleZone::Named(zone(other, path)?)),
    }
}

/// The wall-clock ranges a wire document names.
fn wall_ranges(wire: &[String], path: &str) -> Result<Vec<WallRange>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, range)| parse_wall_range(range, &join_index(path, index)))
        .collect()
}

// ---------------------------------------------------------------------------
// Wire to domain as public conversions
// ---------------------------------------------------------------------------

impl TryFrom<&WireRule> for Rule {
    type Error = JsonError;

    fn try_from(wire: &WireRule) -> Result<Self, Self::Error> {
        rule(wire, "")
    }
}

impl TryFrom<WireRule> for Rule {
    type Error = JsonError;

    fn try_from(wire: WireRule) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

// ---------------------------------------------------------------------------
// Domain to wire
// ---------------------------------------------------------------------------

impl From<&Rule> for WireRule {
    fn from(rule: &Rule) -> Self {
        let id = rule.id.clone();
        let who = WireSelector::from(&rule.who);
        let when = WireSelector::from(&rule.when);
        match &rule.kind {
            RuleKind::Window(spec) => Self::Window(WindowRule {
                id,
                who,
                when,
                params: WindowParams::from(spec),
            }),
            RuleKind::Blackout(spec) => Self::Blackout(BlackoutRule {
                id,
                who,
                when,
                params: BlackoutParams::from(spec),
            }),
            RuleKind::Clearance(clearance) => Self::Clearance(ClearanceRule {
                id,
                who,
                when,
                params: ClearanceParams::from(clearance),
            }),
            RuleKind::LeadTime(lead_time) => Self::LeadTime(LeadTimeRule {
                id,
                who,
                when,
                params: LeadTimeParams::from(lead_time),
            }),
            RuleKind::StatusPolicy(policy) => Self::StatusPolicy(StatusPolicyRule {
                id,
                who,
                when,
                params: StatusPolicyParams::from(policy),
            }),
            RuleKind::Rest(rest) => Self::Rest(RestRule {
                id,
                who,
                when,
                params: RestParams::from(rest),
            }),
            RuleKind::Cap(cap) => Self::Cap(CapRule {
                id,
                who,
                when,
                params: CapParams::from(cap),
            }),
            // `RuleKind` is `#[non_exhaustive]`: a kind added after 0.1 has no wire
            // spelling yet, so a rule carrying it cannot be written.
            _ => unreachable!("a rule kind added after 0.1 cannot be written"),
        }
    }
}

impl From<&WindowSpec> for WindowParams {
    fn from(spec: &WindowSpec) -> Self {
        // The domain keeps the hours of each weekday rather than the keys they
        // were written under, so the keys are written back one day at a time.
        let weekly = Weekday::ALL
            .iter()
            .zip(spec.weekly())
            .filter(|(_, hours)| !hours.is_empty())
            .map(|(day, hours)| (day.to_string(), wall_range_names(hours)))
            .collect();
        let dates = spec
            .dates()
            .iter()
            .map(|key| (date_range_name(*key.dates()), wall_range_names(key.hours())))
            .collect();
        Self {
            zone: rule_zone_name(spec.zone()),
            weekly,
            dates,
        }
    }
}

impl From<&BlackoutSpec> for BlackoutParams {
    fn from(sorted: &BlackoutSpec) -> Self {
        Self {
            zone: rule_zone_name(sorted.zone()),
            spans: sorted
                .spans()
                .iter()
                .map(|span| WireSpan(span.start().to_string(), span.end().to_string()))
                .collect(),
        }
    }
}

impl From<&Clearance> for ClearanceParams {
    fn from(clearance: &Clearance) -> Self {
        Self {
            before: format_duration(clearance.before),
            after: format_duration(clearance.after),
            min_gap: format_duration(clearance.min_gap),
        }
    }
}

impl From<&LeadTime> for LeadTimeParams {
    fn from(lead_time: &LeadTime) -> Self {
        Self {
            min: format_duration(lead_time.min),
            max: lead_time.max.as_ref().map(WireLeadTimeMax::from),
        }
    }
}

impl From<&LeadTimeMax> for WireLeadTimeMax {
    fn from(max: &LeadTimeMax) -> Self {
        match max {
            LeadTimeMax::Duration(duration) => Self::Duration(DurationMax {
                duration: format_duration(*duration),
            }),
            LeadTimeMax::Days(days) => Self::Days(DaysMax { days: *days }),
            LeadTimeMax::WorkingDays { count, calendar } => Self::WorkingDays(WorkingDaysMax {
                working_days: *count,
                calendar: calendar.clone(),
            }),
            LeadTimeMax::Date(date) => Self::Date(DateMax {
                date: date.to_string(),
            }),
        }
    }
}

impl From<&StatusPolicy> for StatusPolicyParams {
    fn from(policy: &StatusPolicy) -> Self {
        Self {
            entries: policy
                .entries
                .iter()
                .map(WireStatusPolicyEntry::from)
                .collect(),
        }
    }
}

impl From<&StatusPolicyEntry> for WireStatusPolicyEntry {
    fn from(entry: &StatusPolicyEntry) -> Self {
        Self {
            status: entry.status.map(|status| match status {
                BlockStatus::Free => WireStatus::Free,
                BlockStatus::Tentative => WireStatus::Tentative,
                BlockStatus::Busy => WireStatus::Busy,
            }),
            matched: entry.tags.as_ref().map(WireSelector::from),
            effect: match entry.effect {
                StatusEffect::Ignore => WireStatusEffect::Ignore,
                StatusEffect::Block => WireStatusEffect::Block,
            },
        }
    }
}

impl From<&Rest> for RestParams {
    fn from(rest: &Rest) -> Self {
        Self {
            late_after: rest.late_after.to_string(),
            not_before: rest.not_before.to_string(),
        }
    }
}

impl From<&Cap> for CapParams {
    fn from(cap: &Cap) -> Self {
        Self {
            count: WireSelector::from(&cap.count),
            measure: match cap.measure {
                CapMeasure::Count => WireCapMeasure::Count,
                CapMeasure::Minutes => WireCapMeasure::Minutes,
            },
            limit: cap.limit,
            period: match cap.period {
                CapPeriod::Day => WireCapPeriod::Day,
                CapPeriod::Week => WireCapPeriod::Week,
                CapPeriod::Month => WireCapPeriod::Month,
                // `CapPeriod` is `#[non_exhaustive]`: a period added after 0.1 has
                // no wire spelling yet.
                _ => unreachable!("a cap period added after 0.1 cannot be written"),
            },
            per: match cap.per {
                CapPer::Each => WireCapPer::Each,
                CapPer::Pooled => WireCapPer::Pooled,
            },
            zone: rule_zone_name(&cap.zone),
            week_starts: Some(cap.week_starts.to_string()),
        }
    }
}

/// The wire name of a wall-clock range.
fn wall_range_name(range: WallRange) -> String {
    format!("{}-{}", range.start(), range.end())
}

/// The wire names of a list of wall-clock ranges.
fn wall_range_names(ranges: &[WallRange]) -> Vec<String> {
    ranges.iter().copied().map(wall_range_name).collect()
}

/// The wire key of a date range: the date itself when it covers one.
fn date_range_name(range: DateRange) -> String {
    if range.start() == range.end() {
        range.start().to_string()
    } else {
        format!("{}..{}", range.start(), range.end())
    }
}

/// The wire name of a rule zone selection.
fn rule_zone_name(zone: &RuleZone) -> String {
    match zone {
        RuleZone::Participant => "participant".to_owned(),
        RuleZone::Event => "event".to_owned(),
        RuleZone::Named(name) => name.to_string(),
    }
}
