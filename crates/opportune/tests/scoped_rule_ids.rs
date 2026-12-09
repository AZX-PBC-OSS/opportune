//! Rule IDs scoped to disjoint participants: two participants may carry rules
//! with the same local ID across every rule kind, each is judged only by its own
//! parameters, and an exclusion cites the shared ID with the participant it
//! applies to.
//!
//! Every test builds a real request, validates it, runs it on a real engine and
//! asserts what a caller acts on, so removing the scoping turns it red.

#![cfg(feature = "bundled-tzdb")]

use opportune::Engine;
use opportune::model::{
    Block, BlockStatus, Cap, CapMeasure, CapPer, CapPeriod, Clearance, Explain, Goal, LeadTime,
    LeadTimeMax, Part, Participant, Proposal, ProposalEvent, Request, Requirement, Response, Rule,
    RuleKind, Span, StatusEffect, StatusPolicy, StatusPolicyEntry, Term,
};
use opportune::presets;
use opportune::reasons::{Excluded, Reason, ReasonCode, ReasonParams};
use opportune::tags::{Role, Selector, Tag};
use opportune::time::{
    BlackoutSpan, BlackoutSpec, Date, Duration, Instant, LocalDateTime, LocalResolution, RuleZone,
    TimeOfDay, WallEnd, Weekday, Weekdays, Zone, ZoneName,
};

/// Monday 14 June 2027, the fixture's first day.
const MONDAY: (i16, i8, i8) = (2027, 6, 14);
/// Tuesday 15 June 2027, the day after the fixture's first day.
const TUESDAY: (i16, i8, i8) = (2027, 6, 15);

fn engine() -> Engine {
    Engine::builder()
        .build()
        .expect("the bundled database builds")
}

fn date(day: (i16, i8, i8)) -> Date {
    Date::new(day.0, day.1, day.2).expect("a fixture date is a real date")
}

fn time(hour: u8, minute: u8) -> TimeOfDay {
    TimeOfDay::new(hour, minute).expect("a fixture time is a time of day")
}

fn tag(path: &str) -> Tag {
    Tag::new(path).expect("a fixture tag is a valid tag")
}

/// The UTC instant of a local date-time.
fn utc(day: (i16, i8, i8), hour: u8, minute: u8) -> Instant {
    let LocalResolution::Unique(instant) = Zone::utc()
        .resolve_local(date(day), time(hour, minute))
        .expect("the fixture instant is inside the supported range")
    else {
        panic!("UTC has no transitions");
    };
    instant
}

fn span(start: Instant, end: Instant) -> Span {
    Span::new(start, end).expect("the fixture span is non-empty")
}

fn block(start: Instant, end: Instant) -> Block {
    Block::new(span(start, end))
}

/// A blocking event carrying `tags`, which a cap counts.
fn tagged_block(start: Instant, end: Instant, tags: &[&str]) -> Block {
    let mut event = block(start, end);
    event.tags = tags.iter().map(|path| tag(path)).collect();
    event
}

/// A participant in UTC whose calendar is `blocks`.
fn host(id: &str, blocks: Vec<Block>) -> Participant {
    let mut participant = Participant::new(id, ZoneName::new("UTC").expect("a fixture zone"));
    participant.calendar = Some(blocks);
    participant
}

/// A `who` selector naming `named`.
fn ids(named: &[&str]) -> Selector {
    Selector::Ids(named.iter().map(|id| (*id).to_owned()).collect())
}

/// A `who` selector naming `named` and drawing on the default host clause, the
/// shape `Rule::and_who` builds.
fn host_ids(named: &[&str]) -> Selector {
    Selector::All(vec![Selector::Role(Role::Host), ids(named)])
}

/// A pooled daily count cap over interviews, scoped to `who`.
fn pooled_cap(limit: u32, who: Selector) -> Rule {
    Rule::new(
        "daily",
        RuleKind::Cap(Cap::new(
            Selector::Tag(tag("interview")),
            CapMeasure::Count,
            limit,
            CapPeriod::Day,
            CapPer::Pooled,
            RuleZone::Event,
            Weekday::Monday,
        )),
    )
    .with_who(who)
}

/// A 30-minute booking needing both hosts, with `tags` on its part.
fn part(tags: &[&str]) -> Part {
    let mut part = Part::new(
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("alice"), Term::person("bob")]),
    );
    part.tags = tags.iter().map(|path| tag(path)).collect();
    part
}

/// A request over `search`, starting at `now`, with an explanation so every
/// exclusion carries its reasons.
fn request(
    now: Instant,
    search: Span,
    participants: Vec<Participant>,
    rules: Vec<Rule>,
    tags: &[&str],
) -> Request {
    let goal = Goal::new(
        ZoneName::new("UTC").expect("a fixture zone"),
        search,
        vec![part(tags)],
    );
    let mut request = Request::new(now, goal);
    request.participants = participants;
    request.rules = rules;
    request.explain = Some(Explain::new(10_000));
    request
}

/// Both hosts free on the 08:00–12:00 search of `day`, under `rules` and a part
/// carrying `tags`.
fn morning(day: (i16, i8, i8), rules: Vec<Rule>, tags: &[&str]) -> Request {
    request(
        utc(MONDAY, 0, 0),
        span(utc(day, 8, 0), utc(day, 12, 0)),
        vec![host("alice", Vec::new()), host("bob", Vec::new())],
        rules,
        tags,
    )
}

fn proposal(start: Instant) -> Proposal {
    Proposal {
        events: vec![ProposalEvent {
            part: "main".to_owned(),
            start,
            assignment: vec![vec!["alice".to_owned()], vec!["bob".to_owned()]],
        }],
    }
}

/// The starts the search offered.
fn offered(response: &Response) -> Vec<Instant> {
    response
        .offers
        .iter()
        .map(|offer| offer.start().expect("an offer has an event"))
        .collect()
}

/// The exclusion of `start`.
fn excluded_at(response: &Response, start: Instant) -> &Excluded {
    response
        .excluded
        .iter()
        .find(|entry| entry.start == start)
        .unwrap_or_else(|| panic!("the search excluded {start}"))
}

/// The first reason reported for `participant`.
fn reason_for<'a>(reasons: &'a [Reason], participant: &str) -> Option<&'a Reason> {
    reasons
        .iter()
        .find(|reason| reason.participant.as_deref() == Some(participant))
}

/// Asserts `start` is excluded for `participant` alone by rule `rule`, and that a
/// confirmation of the same start reports the same unprefixed citation.
fn assert_excluded_by(
    engine: &Engine,
    request: &Request,
    response: &Response,
    start: Instant,
    participant: &str,
    code: ReasonCode,
    rule: &str,
) {
    let entry = excluded_at(response, start);
    assert_eq!(
        entry.reasons.len(),
        1,
        "{start} is excluded by `{participant}`'s own rule only: {:?}",
        entry.reasons
    );
    let reason = reason_for(&entry.reasons, participant).expect("the participant's reason");
    assert_eq!(reason.code, code);
    assert_eq!(
        reason.rule.as_deref(),
        Some(rule),
        "the search cites the shared, unprefixed rule ID"
    );

    let check = engine
        .check_slot(&request.to_slot_check(proposal(start)))
        .expect("the proposed start is structurally valid");
    assert!(!check.valid);
    let confirmed = reason_for(&check.reasons, participant).expect("the confirmed reason");
    assert_eq!(confirmed.code, code);
    assert_eq!(
        confirmed.rule.as_deref(),
        Some(rule),
        "confirmation cites the same rule ID"
    );
}

#[test]
fn window_rules_share_an_id_and_each_host_keeps_its_own_hours() {
    let hours = |from: u8, to: u8, who: Selector| {
        presets::business_hours(
            RuleZone::Participant,
            Weekdays::single(Weekday::Monday),
            time(from, 0),
            WallEnd::Time(time(to, 0)),
        )
        .expect("the fixture hours are ascending")
        .with_id("hours")
        .with_who(who)
    };
    let request = morning(
        MONDAY,
        vec![
            hours(9, 11, ids(&["alice"])),
            hours(10, 12, host_ids(&["bob"])),
        ],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    // 09:00 is alice's hour alone, 11:00 is bob's: each exclusion names the host
    // whose own window closes it.
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 9, 0),
        "bob",
        ReasonCode::OutsideWindow,
        "hours",
    );
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 11, 0),
        "alice",
        ReasonCode::OutsideWindow,
        "hours",
    );
    assert_eq!(
        offered(&response),
        [utc(MONDAY, 10, 0), utc(MONDAY, 10, 30)],
        "the shared hours are the overlap of the two own windows"
    );
}

#[test]
fn blackout_rules_share_an_id_and_each_host_keeps_its_own_closure() {
    let closure = |from: u8, to: u8, who: Selector| {
        Rule::new(
            "away",
            RuleKind::Blackout(BlackoutSpec::new(
                RuleZone::Participant,
                vec![
                    BlackoutSpan::new(
                        LocalDateTime::new(date(MONDAY), time(from, 0)),
                        LocalDateTime::new(date(MONDAY), time(to, 0)),
                    )
                    .expect("the fixture blackout is ascending"),
                ],
            )),
        )
        .with_who(who)
    };
    let request = morning(
        MONDAY,
        vec![
            closure(9, 10, ids(&["alice"])),
            closure(10, 11, host_ids(&["bob"])),
        ],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 9, 0),
        "alice",
        ReasonCode::Blackout,
        "away",
    );
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 10, 0),
        "bob",
        ReasonCode::Blackout,
        "away",
    );
    assert!(
        offered(&response).contains(&utc(MONDAY, 11, 0)),
        "11:00 is inside neither host's closure"
    );
}

#[test]
fn clearance_rules_share_an_id_and_each_host_keeps_its_own_gap() {
    let meeting = block(utc(MONDAY, 11, 0), utc(MONDAY, 11, 30));
    let gap = |before: u32, after: u32, who: Selector| {
        Rule::new(
            "gap",
            RuleKind::Clearance(Clearance {
                before: Duration::from_minutes(before),
                after: Duration::from_minutes(after),
                min_gap: Duration::ZERO,
            }),
        )
        .with_who(who)
    };
    let request = request(
        utc(MONDAY, 0, 0),
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![
            host("alice", vec![meeting.clone()]),
            host("bob", vec![meeting]),
        ],
        vec![gap(30, 0, ids(&["alice"])), gap(0, 30, host_ids(&["bob"]))],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    // 10:30–11:00 finishes where the meeting starts, so the gap the booking needs
    // after itself is the one it crosses: bob's is 30 minutes, alice's none.
    // 11:30 starts where the meeting ends, so the gap it needs before itself
    // decides: alice's is 30 minutes, bob's none.
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 10, 30),
        "bob",
        ReasonCode::Clearance,
        "gap",
    );
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 11, 30),
        "alice",
        ReasonCode::Clearance,
        "gap",
    );
    assert!(
        offered(&response).contains(&utc(MONDAY, 9, 0)),
        "a start far from the meeting keeps the shared gap satisfied"
    );
}

#[test]
fn lead_time_rules_share_an_id_and_each_host_keeps_its_own_bounds() {
    let notice = |min: u32, max: Option<u32>, who: Selector| {
        Rule::new(
            "notice",
            RuleKind::LeadTime(LeadTime {
                min: Duration::from_minutes(min),
                max: max.map(|minutes| LeadTimeMax::Duration(Duration::from_minutes(minutes))),
            }),
        )
        .with_who(who)
    };
    // Alice needs 90 minutes' notice; Bob accepts no start more than two hours
    // out. Both are read from the same instant, so 09:00 is only too early for
    // alice and 10:30 is only too far ahead for bob.
    let now = utc(MONDAY, 8, 0);
    let request = request(
        now,
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![host("alice", Vec::new()), host("bob", Vec::new())],
        vec![
            notice(90, None, ids(&["alice"])),
            notice(0, Some(120), host_ids(&["bob"])),
        ],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 8, 0),
        "alice",
        ReasonCode::LeadTimeMin,
        "notice",
    );
    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 10, 30),
        "bob",
        ReasonCode::LeadTimeMax,
        "notice",
    );
    assert!(
        offered(&response).contains(&utc(MONDAY, 9, 30)),
        "09:30 satisfies alice's notice and bob's horizon"
    );
}

#[test]
fn status_policies_share_an_id_and_each_host_keeps_its_own_verdict() {
    let mut tentative = block(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0));
    tentative.status = BlockStatus::Tentative;
    let mut busy = block(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0));
    busy.status = BlockStatus::Busy;

    let policy = |entries: Vec<StatusPolicyEntry>, who: Selector| {
        Rule::new("policy", RuleKind::StatusPolicy(StatusPolicy { entries })).with_who(who)
    };
    // Each policy states a verdict for both statuses, in the opposite order, so a
    // policy reaching the other host or both hosts reaching one judge would block
    // that host's block instead of ignoring it.
    let request = request(
        utc(MONDAY, 0, 0),
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![host("alice", vec![tentative]), host("bob", vec![busy])],
        vec![
            policy(
                vec![
                    StatusPolicyEntry::status(BlockStatus::Tentative, StatusEffect::Ignore),
                    StatusPolicyEntry::status(BlockStatus::Busy, StatusEffect::Block),
                ],
                ids(&["alice"]),
            ),
            policy(
                vec![
                    StatusPolicyEntry::status(BlockStatus::Busy, StatusEffect::Ignore),
                    StatusPolicyEntry::status(BlockStatus::Tentative, StatusEffect::Block),
                ],
                host_ids(&["bob"]),
            ),
        ],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert!(
        response.excluded.is_empty(),
        "each host's own policy ignores its own block: {:?}",
        response.excluded
    );
    assert_eq!(
        offered(&response),
        [
            utc(MONDAY, 8, 0),
            utc(MONDAY, 8, 30),
            utc(MONDAY, 9, 0),
            utc(MONDAY, 9, 30),
            utc(MONDAY, 10, 0),
            utc(MONDAY, 10, 30),
            utc(MONDAY, 11, 0),
            utc(MONDAY, 11, 30),
        ]
    );
    assert!(
        engine
            .check_slot(&request.to_slot_check(proposal(utc(MONDAY, 9, 0))))
            .expect("the proposed start is structurally valid")
            .valid
    );
}

#[test]
fn rest_rules_share_an_id_and_each_host_keeps_its_own_night() {
    // Alice finishes late and needs until 10:00; Bob finishes later but needs
    // only until 06:00. Neither rule read for the other host leaves the same
    // answer: alice's would block bob, and bob's would free alice.
    let request = request(
        utc(MONDAY, 0, 0),
        span(utc(TUESDAY, 8, 0), utc(TUESDAY, 10, 0)),
        vec![
            host("alice", vec![block(utc(MONDAY, 19, 0), utc(MONDAY, 20, 0))]),
            host("bob", vec![block(utc(MONDAY, 20, 0), utc(MONDAY, 22, 0))]),
        ],
        vec![
            presets::rest(time(18, 0), time(10, 0)).with_who(ids(&["alice"])),
            presets::rest(time(21, 0), time(6, 0)).with_who(host_ids(&["bob"])),
        ],
        &[],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(TUESDAY, 9, 0),
        "alice",
        ReasonCode::Rest,
        "rest",
    );
    assert!(
        offered(&response).is_empty(),
        "every Tuesday morning start is too early for alice alone"
    );
}

#[test]
fn each_cap_rules_share_an_id_and_each_host_keeps_its_own_bucket() {
    let counted = || tagged_block(utc(MONDAY, 7, 0), utc(MONDAY, 7, 30), &["interview"]);
    let cap = |limit: u32, who: Selector| {
        Rule::new(
            "daily",
            RuleKind::Cap(Cap::new(
                Selector::Tag(tag("interview")),
                CapMeasure::Count,
                limit,
                CapPeriod::Day,
                CapPer::Each,
                RuleZone::Participant,
                Weekday::Monday,
            )),
        )
        .with_who(who)
    };
    // Each host already holds one interview today, so the booking fits bob's
    // limit of three and takes alice's of one past it.
    let request = request(
        utc(MONDAY, 0, 0),
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![host("alice", vec![counted()]), host("bob", vec![counted()])],
        vec![cap(1, ids(&["alice"])), cap(3, host_ids(&["bob"]))],
        &["interview"],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 9, 0),
        "alice",
        ReasonCode::CapReached,
        "daily",
    );
    let entry = excluded_at(&response, utc(MONDAY, 9, 0));
    assert_eq!(
        entry.reasons[0].params,
        Some(ReasonParams::CapReached {
            used: 1,
            limit: 1,
            bucket: "2027-06-14".to_owned(),
        }),
        "alice's reason reports her own limit, not bob's"
    );
    assert!(
        reason_for(&entry.reasons, "bob").is_none(),
        "bob's bucket has room, so his own rule reports nothing"
    );
}

#[test]
fn pooled_cap_rules_share_an_id_and_each_pool_keeps_its_own_usage() {
    let counted = || tagged_block(utc(MONDAY, 7, 0), utc(MONDAY, 7, 30), &["interview"]);
    // Two pools that never meet, each keeping its own usage under the same ID:
    // alice's pool holds one of its limit of one, bob's holds one of three.
    let request = request(
        utc(MONDAY, 0, 0),
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![host("alice", vec![counted()]), host("bob", vec![counted()])],
        vec![
            pooled_cap(1, ids(&["alice"])),
            pooled_cap(3, host_ids(&["bob"])),
        ],
        &["interview"],
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert_excluded_by(
        &engine,
        &request,
        &response,
        utc(MONDAY, 9, 0),
        "alice",
        ReasonCode::CapReached,
        "daily",
    );
    let entry = excluded_at(&response, utc(MONDAY, 9, 0));
    assert_eq!(
        entry.reasons[0].params,
        Some(ReasonParams::CapReached {
            used: 1,
            limit: 1,
            bucket: "2027-06-14".to_owned(),
        }),
        "alice's pool counts only its own event"
    );
    assert!(
        reason_for(&entry.reasons, "bob").is_none(),
        "bob's pool has room, so the cached blocked starts are not alice's"
    );
}

#[test]
fn multi_participant_pools_share_an_id_without_sharing_usage_or_blocked_starts() {
    let counted = || tagged_block(utc(MONDAY, 7, 0), utc(MONDAY, 7, 30), &["interview"]);
    let mut request = request(
        utc(MONDAY, 0, 0),
        span(utc(MONDAY, 8, 0), utc(MONDAY, 12, 0)),
        vec![
            host("alice", vec![counted()]),
            host("amy", Vec::new()),
            host("bob", vec![counted()]),
            host("bill", Vec::new()),
        ],
        vec![
            pooled_cap(1, ids(&["alice", "amy"])),
            pooled_cap(3, host_ids(&["bob", "bill"])),
        ],
        &["interview"],
    );
    // Requiring every member makes the search reuse each pool's blocked-start
    // cache for a second member, rather than proving only singleton pools.
    request.goal.parts[0].requirement = Requirement::new(
        ["alice", "amy", "bob", "bill"]
            .into_iter()
            .map(Term::person)
            .collect(),
    );
    let engine = engine();
    assert!(engine.validate(&request).is_valid());
    let response = engine
        .find_availability(&request)
        .expect("the request runs");

    assert!(offered(&response).is_empty());
    let entry = excluded_at(&response, utc(MONDAY, 9, 0));
    assert_eq!(entry.reasons.len(), 2, "only the full pool reports");
    for participant in ["alice", "amy"] {
        let reason = reason_for(&entry.reasons, participant).expect("the full pool's reason");
        assert_eq!(reason.code, ReasonCode::CapReached);
        assert_eq!(reason.rule.as_deref(), Some("daily"));
        assert_eq!(
            reason.params,
            Some(ReasonParams::CapReached {
                used: 1,
                limit: 1,
                bucket: "2027-06-14".to_owned(),
            })
        );
    }
    for participant in ["bob", "bill"] {
        assert!(
            reason_for(&entry.reasons, participant).is_none(),
            "{participant}'s pool has room and must not inherit the other pool's blocked starts"
        );
    }
}
