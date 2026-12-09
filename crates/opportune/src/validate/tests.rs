//! Validation findings point at the exact request field they are about, so a
//! wire layer or an editor can open it. These pin the pointer for each shape of
//! finding — a list element, a nested field, and a key that needs RFC 6901
//! escaping — and pin the pointer a malformed proposal carries.

use crate::Engine;
use crate::error::{Diagnostics, Error};
use crate::model::{
    Block, CalendarSpec, Cap, CapMeasure, CapPer, CapPeriod, Clearance, Explain, Goal, LeadTime,
    LeadTimeMax, Occurrence, Part, Participant, ParticipantTravel, Proposal, Request, Requirement,
    Rule, RuleKind, Span, StatusEffect, StatusPolicy, StatusPolicyEntry, Term, Travel, ZonePeriod,
};
use crate::tags::{Role, Selector, Tag};
use crate::time::{
    Date, Duration, Instant, RuleZone, TimeOfDay, WallEnd, WallRange, Weekday, Weekdays,
    WindowSpec, ZoneName,
};

fn engine() -> Engine {
    Engine::builder()
        .build()
        .expect("the bundled database builds")
}

fn zone() -> ZoneName {
    ZoneName::new("UTC").unwrap()
}

fn at(minutes: i64) -> Instant {
    Instant::from_minutes(Instant::MIN.minutes() + minutes).unwrap()
}

fn span(from: i64, until: i64) -> Span {
    Span::new(at(from), at(until)).unwrap()
}

fn tag(path: &str) -> Tag {
    Tag::new(path).unwrap()
}

/// A request that validates cleanly, so each test can break exactly one
/// thing.
fn base() -> Request {
    let mut participant = Participant::new("ana", zone());
    participant.calendar = Some(Vec::new());
    let part = Part::new(
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("ana")]),
    );
    let mut request = Request::new(at(0), Goal::new(zone(), span(0, 24 * 60), vec![part]));
    request.participants = vec![participant];
    request
}

/// The path of the first finding with `code`, whether it is an error or a
/// warning.
fn path(diagnostics: &Diagnostics, code: &str) -> Option<String> {
    diagnostics
        .errors
        .iter()
        .chain(&diagnostics.warnings)
        .find(|finding| finding.code() == code)
        .and_then(|finding| finding.path().map(str::to_owned))
}

#[test]
fn a_participant_finding_points_at_the_participant_field() {
    let engine = engine();

    // A participant at an index other than the first.
    let mut request = base();
    request.participants.push(Participant::new(
        "bo",
        ZoneName::new("Mars/Olympus").unwrap(),
    ));
    assert_eq!(
        path(&engine.validate(&request), "zone_unknown").as_deref(),
        Some("/participants/1/zone")
    );

    // A duplicate ID is reported at the later entry.
    let mut request = base();
    request.participants.push(Participant::new("ana", zone()));
    assert_eq!(
        path(&engine.validate(&request), "participant_duplicate").as_deref(),
        Some("/participants/1/id")
    );

    // An occurrence that names nobody.
    let mut request = base();
    request.occurrences = vec![Occurrence {
        event_key: "evt".to_owned(),
        span: span(0, 60),
        tags: Vec::new(),
        participants: Vec::new(),
    }];
    assert_eq!(
        path(
            &engine.validate(&request),
            "occurrence_without_participants"
        )
        .as_deref(),
        Some("/occurrences/0/participants")
    );
}

#[test]
fn a_goal_finding_points_at_the_goal_field() {
    let engine = engine();

    // The goal's own fields.
    let mut request = base();
    request.goal.zone = ZoneName::new("Mars/Olympus").unwrap();
    assert_eq!(
        path(&engine.validate(&request), "zone_unknown").as_deref(),
        Some("/goal/zone")
    );

    let mut request = base();
    request.goal.parts[0].duration = Duration::ZERO;
    assert_eq!(
        path(&engine.validate(&request), "part_duration_empty").as_deref(),
        Some("/goal/parts/0/duration")
    );

    let mut request = base();
    request.goal.parts.clear();
    assert_eq!(
        path(&engine.validate(&request), "part_count").as_deref(),
        Some("/goal/parts")
    );

    // A goal that names both a grid and candidate starts is reported at the
    // field that makes the pair impossible.
    let mut request = base();
    request.goal.grid = Some(
        crate::time::Grid::new(
            Duration::from_minutes(15),
            TimeOfDay::MIDNIGHT,
            crate::time::GridZone::Event,
        )
        .unwrap(),
    );
    request.goal.candidates = Some(vec![at(0)]);
    assert_eq!(
        path(&engine.validate(&request), "grid_and_candidates").as_deref(),
        Some("/goal/candidates")
    );

    // A requirement term and a travel override, at their indices.
    let mut request = base();
    request.goal.parts[0]
        .requirement
        .terms
        .push(Term::person("bo"));
    assert_eq!(
        path(&engine.validate(&request), "participant_unknown").as_deref(),
        Some("/goal/parts/0/requirement/all/1")
    );

    let mut request = base();
    request.goal.parts[0].travel = Travel {
        before: Duration::ZERO,
        after: Duration::ZERO,
        by_participant: [(
            "x/y".to_owned(),
            ParticipantTravel {
                before: Duration::ZERO,
                after: Duration::ZERO,
            },
        )]
        .into_iter()
        .collect(),
    };
    assert_eq!(
        path(&engine.validate(&request), "participant_unknown").as_deref(),
        Some("/goal/parts/0/travel/by_participant/x~1y")
    );
}

/// A rule ID collides with another only while the two rules can judge the
/// same participant: disjoint explicit ID sets keep both, and a rule that
/// bounds no IDs keeps the ID to itself.
#[test]
fn rule_ids_may_repeat_only_for_disjoint_participants() {
    let engine = engine();
    let ids = |named: &[&str]| Selector::Ids(named.iter().map(|id| (*id).to_owned()).collect());
    let buffer = |who: Selector| {
        Rule::new("buffer", RuleKind::Clearance(Clearance::default())).with_who(who)
    };
    // The part names `ana`; `bo` and `cy` are extra hosts the same request
    // knows about, so a rule can scope itself to any of them.
    let mut request = base();
    request.participants.push(Participant::new("bo", zone()));
    request.participants.push(Participant::new("cy", zone()));

    // Bare `ids` sets that do not meet keep the ID.
    request.rules = vec![buffer(ids(&["ana"])), buffer(ids(&["bo"]))];
    assert!(
        engine.validate(&request).errors.is_empty(),
        "disjoint `ids` sets share an ID"
    );

    // So does an `andWho`-style `all`, which bounds the ID through its `ids`
    // clause alone, and an `any` whose every clause names IDs.
    request.rules = vec![
        buffer(Selector::All(vec![
            Selector::Role(Role::Host),
            ids(&["ana"]),
        ])),
        buffer(ids(&["bo"])),
        buffer(Selector::Any(vec![ids(&["cy"])])),
    ];
    assert!(
        engine.validate(&request).errors.is_empty(),
        "three rules on one ID, each bounded to its own participants"
    );

    // `exceptWho(ids(...))` leaves the IDs the rule keeps.
    request.rules = vec![
        buffer(Selector::All(vec![
            ids(&["ana", "bo"]),
            Selector::Not(Box::new(ids(&["bo"]))),
        ])),
        buffer(ids(&["bo"])),
    ];
    assert!(
        engine.validate(&request).errors.is_empty(),
        "subtracting `bo` leaves `ana`, so `bo`'s rule is disjoint"
    );

    // A shared participant is a duplicate, and the message names it.
    request.rules = vec![buffer(ids(&["ana", "bo"])), buffer(ids(&["bo"]))];
    let diagnostics = engine.validate(&request);
    assert_eq!(
        path(&diagnostics, "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );
    let message = diagnostics
        .errors
        .iter()
        .find(|finding| finding.code() == "rule_id_duplicate")
        .map(|finding| finding.message().to_owned())
        .expect("the overlap is reported");
    assert!(
        message.contains("`bo`"),
        "the overlap names the participant both rules select: {message}"
    );

    // The same participant twice, in either order of the two forms.
    request.rules = vec![buffer(ids(&["ana"])), buffer(ids(&["ana"]))];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );
    // A third rule is checked against every earlier claim, not only the
    // immediately preceding rule: this one meets the first but not the second.
    request.rules = vec![
        buffer(ids(&["ana"])),
        buffer(ids(&["bo"])),
        buffer(ids(&["ana"])),
    ];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/2/id")
    );
    request.rules = vec![
        buffer(ids(&["ana"])),
        Rule::new("buffer", RuleKind::Clearance(Clearance::default())),
    ];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );
    request.rules = vec![
        Rule::new("buffer", RuleKind::Clearance(Clearance::default())),
        buffer(ids(&["ana"])),
    ];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );

    // A pool-wide duplicate is still one ID twice, even with no participants
    // at all to scope anything to.
    request.participants.clear();
    request.rules = vec![
        Rule::new("buffer", RuleKind::Clearance(Clearance::default())),
        Rule::new("buffer", RuleKind::Clearance(Clearance::default())),
    ];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );

    // An empty ID is no identity at all, so two scoped rules still collide.
    request.rules = vec![buffer(ids(&["ana"])), buffer(ids(&["bo"]))];
    for rule in &mut request.rules {
        rule.id = " ".to_owned();
    }
    let diagnostics = engine.validate(&request);
    assert_eq!(
        path(&diagnostics, "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );
}

#[test]
fn a_pool_wide_collision_does_not_invent_an_overlapping_participant() {
    let engine = engine();
    let mut request = base();
    request.rules = vec![
        Rule::new("buffer", RuleKind::Clearance(Clearance::default()))
            .with_who(Selector::Tag(tag("team/absent"))),
        Rule::new("buffer", RuleKind::Clearance(Clearance::default()))
            .with_who(Selector::ids(["ana"])),
    ];

    let diagnostics = engine.validate(&request);
    let duplicate = diagnostics
        .errors
        .iter()
        .find(|finding| finding.code() == "rule_id_duplicate")
        .expect("the unbounded and scoped rules collide conservatively");
    assert_eq!(duplicate.path(), Some("/rules/1/id"));
    assert_eq!(
        duplicate.message(),
        "rule ID `buffer` appears more than once",
        "the tag-scoped rule selects nobody, so it cannot select `ana`"
    );
}

#[test]
fn a_rule_finding_points_at_the_rule_and_field() {
    let engine = engine();

    // A rule's ID, zone, calendar and status-policy entry, at their index.
    let mut request = base();
    request.rules = vec![
        Rule::new("r", RuleKind::Clearance(Clearance::default())),
        Rule::new("r", RuleKind::Clearance(Clearance::default())),
    ];
    assert_eq!(
        path(&engine.validate(&request), "rule_id_duplicate").as_deref(),
        Some("/rules/1/id")
    );

    let mut request = base();
    request.rules = vec![
        Rule::new("good", RuleKind::Clearance(Clearance::default())),
        Rule::new(
            "zoned",
            RuleKind::Window(
                WindowSpec::new(
                    RuleZone::Named(ZoneName::new("Mars/Olympus").unwrap()),
                    Vec::new(),
                    Vec::new(),
                )
                .unwrap(),
            ),
        ),
    ];
    assert_eq!(
        path(&engine.validate(&request), "zone_unknown").as_deref(),
        Some("/rules/1/params/zone")
    );

    let mut request = base();
    request.rules = vec![Rule::new(
        "horizon",
        RuleKind::LeadTime(LeadTime {
            min: Duration::ZERO,
            max: Some(LeadTimeMax::WorkingDays {
                count: 3,
                calendar: "org".to_owned(),
            }),
        }),
    )];
    assert_eq!(
        path(&engine.validate(&request), "calendar_unknown").as_deref(),
        Some("/rules/0/params/max/calendar")
    );

    let mut request = base();
    request.rules = vec![Rule::new(
        "policy",
        RuleKind::StatusPolicy(StatusPolicy {
            entries: vec![
                StatusPolicyEntry::status(
                    crate::model::BlockStatus::Tentative,
                    StatusEffect::Ignore,
                ),
                StatusPolicyEntry {
                    status: None,
                    tags: None,
                    effect: StatusEffect::Ignore,
                },
            ],
        }),
    )];
    assert_eq!(
        path(&engine.validate(&request), "status_policy_entry_empty").as_deref(),
        Some("/rules/0/params/entries/1")
    );

    // A status-policy entry's tag selector is the entry's `match`.
    let mut request = base();
    request.rules = vec![Rule::new(
        "policy",
        RuleKind::StatusPolicy(StatusPolicy {
            entries: vec![StatusPolicyEntry::tags(
                Selector::ids(["ana"]),
                StatusEffect::Block,
            )],
        }),
    )];
    assert_eq!(
        path(&engine.validate(&request), "selector_not_for_items").as_deref(),
        Some("/rules/0/params/entries/0/match")
    );
}

#[test]
fn a_keyed_finding_escapes_the_pointer_token() {
    let engine = engine();

    // A calendar key and a weight key are opaque strings, so a `/` or `~` in
    // one is escaped in the pointer.
    let mut request = base();
    request.calendars.insert(
        "org/eu".to_owned(),
        CalendarSpec {
            zone: ZoneName::new("Mars/Olympus").unwrap(),
            working_days: Weekdays::weekdays(),
            holidays: Vec::new(),
        },
    );
    assert_eq!(
        path(&engine.validate(&request), "zone_unknown").as_deref(),
        Some("/calendars/org~1eu/zone")
    );

    let mut request = base();
    request.calendars.insert(
        "org~eu".to_owned(),
        CalendarSpec {
            zone: ZoneName::new("Mars/Olympus").unwrap(),
            working_days: Weekdays::weekdays(),
            holidays: Vec::new(),
        },
    );
    assert_eq!(
        path(&engine.validate(&request), "zone_unknown").as_deref(),
        Some("/calendars/org~0eu/zone")
    );

    let mut request = base();
    request.weights.insert("a/b".to_owned(), 1);
    assert_eq!(
        path(&engine.validate(&request), "participant_unknown").as_deref(),
        Some("/weights/a~1b")
    );
}

#[test]
fn a_limit_finding_points_at_the_limited_field() {
    // The request-level limits.
    let mut request = base();
    request.explain = Some(Explain::new(1));
    let limited = Engine::builder()
        .limits(crate::Limits::default().with_max_explain_limit(0))
        .build()
        .unwrap();
    assert_eq!(
        path(&limited.validate(&request), "explain_limit").as_deref(),
        Some("/explain/limit")
    );

    let mut request = base();
    request.participants[0].calendar = Some(vec![Block::new(span(0, 30))]);
    let limited = Engine::builder()
        .limits(crate::Limits::default().with_max_blocks_per_participant(0))
        .build()
        .unwrap();
    assert_eq!(
        path(&limited.validate(&request), "blocks_limit").as_deref(),
        Some("/participants/0/calendar")
    );

    let request = base();
    let limited = Engine::builder()
        .limits(
            crate::Limits::default()
                .with_max_search_window_days(0)
                .with_max_candidate_starts(0),
        )
        .build()
        .unwrap();
    let diagnostics = limited.validate(&request);
    assert_eq!(
        path(&diagnostics, "search_window_limit").as_deref(),
        Some("/goal/search_window")
    );
    assert_eq!(
        path(&diagnostics, "candidates_limit").as_deref(),
        Some("/goal/grid"),
        "a grid that generates too many starts is reported at the grid"
    );

    // Caller-supplied candidates are reported at their own field.
    let mut request = base();
    request.goal.grid = None;
    request.goal.candidates = Some(vec![at(0)]);
    let diagnostics = limited.validate(&request);
    assert_eq!(
        path(&diagnostics, "candidates_limit").as_deref(),
        Some("/goal/candidates")
    );
}

#[test]
fn a_warning_points_at_the_clause_it_is_about() {
    let engine = engine();

    let mut request = base();
    request.rules = vec![
        Rule::new("interview", RuleKind::Clearance(Clearance::default()))
            .with_when(Selector::tag(tag("interview"))),
    ];
    assert_eq!(
        path(&engine.validate(&request), "when_matches_no_part").as_deref(),
        Some("/rules/0/when")
    );

    let mut request = base();
    request.rules = vec![
        Rule::new("sales", RuleKind::Clearance(Clearance::default()))
            .with_who(Selector::tag(tag("team/sales"))),
    ];
    assert_eq!(
        path(
            &engine.validate(&request),
            "selector_matches_no_participant"
        )
        .as_deref(),
        Some("/rules/0/who")
    );

    let mut request = base();
    request.goal.parts[0].requirement.terms =
        vec![Term::at_least(1, Selector::tag(tag("pool/missing")))];
    assert_eq!(
        path(
            &engine.validate(&request),
            "selector_matches_no_participant"
        )
        .as_deref(),
        Some("/goal/parts/0/requirement/all/0")
    );
}

#[test]
fn a_malformed_proposal_points_at_the_field_that_does_not_fit() {
    let engine = engine();
    let mut request = base();
    request
        .participants
        .push(Participant::attendee("bo", zone()));
    request.goal.parts[0].requirement.terms = vec![Term::person("ana")];

    let check = |proposal: Proposal| {
        engine
            .check_slot(&request.to_slot_check(proposal))
            .expect_err("the proposal does not fit")
    };

    let unknown_part = check(Proposal::single("other", at(0), vec![Vec::new()]));
    assert_eq!(unknown_part.path(), Some("/proposal/events/0/part"));
    assert_eq!(unknown_part.code(), "proposal_part_unknown");

    let wrong_terms = check(Proposal::single("main", at(0), Vec::new()));
    assert_eq!(wrong_terms.path(), Some("/proposal/events/0/assignment"));
    assert_eq!(wrong_terms.code(), "proposal_term_count");

    let wrong_hosts = check(Proposal::single("main", at(0), vec![Vec::new()]));
    assert_eq!(wrong_hosts.path(), Some("/proposal/events/0/assignment/0"));
    assert_eq!(wrong_hosts.code(), "proposal_host_count");

    let unknown_host = check(Proposal::single(
        "main",
        at(0),
        vec![vec!["ghost".to_owned()]],
    ));
    assert_eq!(
        unknown_host.path(),
        Some("/proposal/events/0/assignment/0/0")
    );
    assert_eq!(unknown_host.code(), "proposal_host_unknown");

    let attendee = check(Proposal::single("main", at(0), vec![vec!["bo".to_owned()]]));
    assert_eq!(attendee.path(), Some("/proposal/events/0/assignment/0/0"));
    assert_eq!(attendee.code(), "proposal_host_attendee");

    // A proposal missing the request's only part.
    let missing = engine
        .check_slot(&request.to_slot_check(Proposal { events: Vec::new() }))
        .expect_err("the proposal carries no event");
    assert_eq!(missing.path(), Some("/proposal/events"));
    assert_eq!(missing.code(), "proposal_part_missing");
}

#[test]
fn a_cap_reason_path_points_at_the_cap_rule() {
    // A pooled cap in the participant zone is reported at the zone it named,
    // which is the field the rule cannot combine.
    let mut request = base();
    let cap = Cap::new(
        Selector::True,
        CapMeasure::Count,
        2,
        CapPeriod::Day,
        CapPer::Pooled,
        RuleZone::Participant,
        Weekday::Monday,
    );
    request.rules = vec![Rule::new("pooled", RuleKind::Cap(cap))];
    assert_eq!(
        path(&engine().validate(&request), "cap_pooled_participant_zone").as_deref(),
        Some("/rules/0/params/zone")
    );
}

/// A participant's zone periods are reported where they were written.
#[test]
fn an_overlapping_zone_period_points_at_the_periods_list() {
    let mut request = base();
    request.participants[0].zone_periods = vec![
        ZonePeriod::new(zone(), at(60), at(120)).unwrap(),
        ZonePeriod::new(zone(), at(90), at(180)).unwrap(),
    ];
    assert_eq!(
        path(&engine().validate(&request), "zone_periods_overlap").as_deref(),
        Some("/participants/0/zone_periods")
    );
}

/// The wall-clock types a request carries are exported error types too, and
/// `Error` wraps them so `?` reads cleanly. Each keeps its own stable code.
#[test]
fn the_model_errors_convert_into_the_crate_error() {
    let window =
        WallRange::new(TimeOfDay::MIDNIGHT, WallEnd::Time(TimeOfDay::MIDNIGHT)).unwrap_err();
    assert_eq!(Error::from(window).code(), "window_range_empty");

    let tag = Tag::new("").unwrap_err();
    assert_eq!(Error::from(tag).code(), "tag_empty");

    let blackout = crate::time::BlackoutSpan::new(
        crate::time::LocalDateTime::new(Date::new(2027, 3, 10).unwrap(), TimeOfDay::MIDNIGHT),
        crate::time::LocalDateTime::new(Date::new(2027, 3, 10).unwrap(), TimeOfDay::MIDNIGHT),
    )
    .unwrap_err();
    assert_eq!(Error::from(blackout).code(), "blackout_span_empty");
}
