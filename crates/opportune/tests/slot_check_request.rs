//! Confirming one proposed booking through the stateless [`SlotCheckRequest`].
//!
//! A confirmation carries its own goal and embedding proposal and no search-only
//! field. These tests build that input directly, and project one from a search
//! `Request`, proving the confirmation path needs no search request, no search
//! fields and no synthetic request carrying placeholder values.

#![cfg(feature = "bundled-tzdb")]

use opportune::model::{
    Block, CalendarSpec, Cap, CapMeasure, CapPer, CapPeriod, Explain, Goal, LeadTime, LeadTimeMax,
    Occurrence, Part, Participant, Proposal, ProposalEvent, Request, Requirement, Rule, RuleKind,
    SlotCheckGoal, SlotCheckRequest, Span, Term, Travel,
};
use opportune::presets;
use opportune::reasons::ReasonCode;
use opportune::tags::{Selector, Tag};
use opportune::time::{
    Date, Duration, Grid, GridZone, Instant, RuleZone, TimeOfDay, Weekday, Weekdays, ZoneName,
};
use opportune::{Engine, Error, Limits};

fn zone() -> ZoneName {
    ZoneName::new("UTC").expect("UTC is a zone")
}

fn utc(day: (i16, i8, i8), hour: u8, minute: u8) -> Instant {
    Instant::from_utc(
        Date::new(day.0, day.1, day.2).expect("a valid civil date"),
        TimeOfDay::new(hour, minute).expect("a valid time of day"),
    )
    .expect("UTC has no transitions")
}

fn monday(hour: u8, minute: u8) -> Instant {
    utc((2027, 6, 14), hour, minute)
}

fn tuesday(hour: u8, minute: u8) -> Instant {
    utc((2027, 6, 15), hour, minute)
}

fn span(start: Instant, end: Instant) -> Span {
    Span::new(start, end).expect("the fixture span is non-empty")
}

fn tag(path: &str) -> Tag {
    Tag::new(path).expect("a valid tag")
}

/// A confirmation booking `start` for the one host `ana`.
fn proposal(start: Instant) -> Proposal {
    Proposal::single("main", start, vec![vec!["ana".to_owned()]])
}

fn host(id: &str) -> Participant {
    Participant::new(id, zone()).with_calendar(Vec::new())
}

/// A stateless confirmation: only the confirmation fields, no search-only one.
fn stateless(now: Instant, part: Part, proposal: Proposal) -> SlotCheckRequest {
    SlotCheckRequest::new(now, SlotCheckGoal::single_part(zone(), part), proposal)
        .with_participants(vec![host("ana")])
}

fn simple_part() -> Part {
    Part::new(
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("ana")]),
    )
}

fn verdict(slot: &SlotCheckRequest) -> opportune::model::SlotCheck {
    Engine::builder()
        .build()
        .expect("the bundled database builds")
        .check_slot(slot)
        .expect("the request is well formed")
}

fn invalid(slot: &SlotCheckRequest) -> Vec<opportune::Diagnostic> {
    let error = Engine::builder()
        .build()
        .expect("the bundled database builds")
        .check_slot(slot)
        .expect_err("the request is rejected");
    let Error::InvalidRequest { errors } = error else {
        panic!("the request is rejected by validation, not as a proposal");
    };
    errors
}

fn malformed(slot: &SlotCheckRequest) -> Error {
    Engine::builder()
        .build()
        .expect("the bundled database builds")
        .check_slot(slot)
        .expect_err("the proposal does not fit")
}

#[test]
fn a_stateless_request_confirms_with_only_confirmation_fields() {
    let check = verdict(&stateless(
        monday(0, 0),
        simple_part(),
        proposal(monday(9, 0)),
    ));
    assert!(check.valid);
    assert!(check.reasons.is_empty());
    assert!(check.flags.is_empty());
    assert!(check.reserve.is_empty());
    assert!(check.warnings.is_empty());

    // A participant with no calendar is judged free, and the answer says its
    // availability is unknown rather than silently trusting it.
    let mut unknown = stateless(monday(0, 0), simple_part(), proposal(monday(9, 0)));
    unknown.participants[0].calendar = None;
    let check = verdict(&unknown);
    assert!(check.valid);
    assert_eq!(check.flags, [opportune::model::OfferFlag::CalendarUnknown]);
}

#[test]
fn the_confirmation_goal_builds_one_part_and_reads_it_back() {
    let single = SlotCheckGoal::single(
        zone(),
        Duration::from_minutes(45),
        Requirement::new(vec![Term::person("ana")]),
    );
    assert_eq!(single.part().map(|part| part.id.as_str()), Some("main"));
    assert_eq!(
        single.part().map(|part| part.duration),
        Some(Duration::from_minutes(45))
    );

    let list = SlotCheckGoal::new(zone(), vec![simple_part(), simple_part()]);
    assert!(
        list.part().is_none(),
        "a goal with more than one part has no single part to confirm"
    );
}

#[test]
fn projecting_a_search_request_confirms_identically_whatever_the_search_fields_are() {
    let part = Part::new(
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("ana")]),
    )
    .with_travel(Travel::new(
        Duration::from_minutes(15),
        Duration::from_minutes(15),
    ));
    let mut goal = Goal::single_part(zone(), span(monday(0, 0), monday(23, 0)), part);
    goal.candidates = Some(vec![monday(11, 0), monday(9, 0)]);
    let mut request = Request::new(monday(10, 0), goal);
    request.participants = vec![Participant::new("ana", zone())];
    // A rule scoped to a tag nobody carries produces a confirmation warning, so
    // the comparison covers warnings as well as verdict, reasons, flags and
    // holds.
    request.rules = vec![
        presets::business_hours(
            RuleZone::Participant,
            Weekdays::range(Weekday::Monday, Weekday::Friday),
            TimeOfDay::new(9, 0).expect("a valid time"),
            TimeOfDay::new(17, 0).expect("a valid time"),
        )
        .expect("a valid window")
        .with_who(Selector::tag(tag("team/nobody"))),
        Rule::new(
            "horizon",
            RuleKind::LeadTime(LeadTime {
                min: Duration::ZERO,
                max: Some(LeadTimeMax::WorkingDays {
                    count: 1,
                    calendar: "ops".to_owned(),
                }),
            }),
        ),
    ];
    request.calendars.insert(
        "ops".to_owned(),
        CalendarSpec {
            zone: zone(),
            working_days: Weekdays::weekdays(),
            holidays: Vec::new(),
        },
    );

    let baseline_valid = verdict(&request.to_slot_check(proposal(monday(11, 0))));
    let baseline_past = verdict(&request.to_slot_check(proposal(monday(9, 0))));
    assert!(baseline_valid.valid);
    assert_eq!(
        baseline_valid.flags,
        [opportune::model::OfferFlag::CalendarUnknown]
    );
    assert!(!baseline_valid.reserve.is_empty(), "travel is held");
    assert!(!baseline_valid.warnings.is_empty(), "the rule warns");
    assert!(!baseline_past.valid);
    assert_eq!(baseline_past.reasons[0].code, ReasonCode::LeadTimeMin);

    // Every search-only field is now invalid, redundant, unreadable or absent,
    // and none of it may change the confirmation.
    let mut polluted = request.clone();
    polluted.goal.grid = Some(
        Grid::new(
            Duration::from_minutes(15),
            TimeOfDay::new(9, 0).expect("a valid time"),
            GridZone::Named(ZoneName::new("Mars/Olympus").expect("a zone-shaped name")),
        )
        .expect("a valid grid"),
    );
    polluted.goal.display_zone = ZoneName::new("Mars/Olympus").expect("a zone-shaped name");
    polluted.goal.search_window = Span::EVERYTHING;
    polluted.weights.insert("ghost".to_owned(), 5);
    polluted.limit = Some(0);
    polluted.explain = Some(Explain::new(usize::MAX));
    polluted.cursor = Some("not a cursor".to_owned());

    assert_eq!(
        request.to_slot_check(proposal(monday(11, 0))),
        polluted.to_slot_check(proposal(monday(11, 0))),
        "search-only fields never reach the confirmation input"
    );
    assert_eq!(
        verdict(&polluted.to_slot_check(proposal(monday(11, 0)))),
        baseline_valid
    );
    assert_eq!(
        verdict(&polluted.to_slot_check(proposal(monday(9, 0)))),
        baseline_past
    );
}

/// A confirmation rejected by validation names the finding at its own field, so
/// a caller can open the part it wrote rather than the search it did not.
#[test]
fn validation_still_rejects_an_invalid_slot_check_request() {
    let engine_with = |limits: Limits| {
        Engine::builder()
            .limits(limits)
            .build()
            .expect("the bundled database builds")
    };
    let slot = stateless(monday(0, 0), simple_part(), proposal(monday(9, 0)));
    let errors = engine_with(Limits::default().with_max_participants(0))
        .check_slot(&slot)
        .expect_err("the request holds a participant");
    let Error::InvalidRequest { errors: findings } = errors else {
        panic!("a rejected request carries its diagnostics");
    };
    assert_eq!(findings[0].code(), "participants_limit");

    let errors = engine_with(Limits::default().with_max_duration_minutes(10))
        .check_slot(&slot)
        .expect_err("the booking is longer than the maximum");
    let Error::InvalidRequest { errors: findings } = errors else {
        panic!("a rejected request carries its diagnostics");
    };
    assert_eq!(findings[0].code(), "part_duration_too_long");

    let mut unknown_zone = slot.clone();
    unknown_zone.goal.zone = ZoneName::new("Mars/Olympus").expect("a zone-shaped name");
    assert_eq!(invalid(&unknown_zone)[0].code(), "zone_unknown");

    let mut unknown_host = slot.clone();
    unknown_host.goal.parts[0].requirement = Requirement::new(vec![Term::person("ghost")]);
    assert_eq!(invalid(&unknown_host)[0].code(), "participant_unknown");

    let mut empty_key = slot.clone();
    empty_key.occurrences = vec![Occurrence {
        event_key: " ".to_owned(),
        span: span(monday(8, 0), monday(8, 30)),
        tags: Vec::new(),
        participants: vec!["ana".to_owned()],
    }];
    assert_eq!(invalid(&empty_key)[0].code(), "event_key_empty");

    let mut empty_exclusion = slot.clone();
    empty_exclusion.exclude_event_keys = vec!["  ".to_owned()];
    assert_eq!(invalid(&empty_exclusion)[0].code(), "event_key_empty");

    let mut missing_calendar = slot.clone();
    missing_calendar.rules = vec![Rule::new(
        "horizon",
        RuleKind::LeadTime(LeadTime {
            min: Duration::ZERO,
            max: Some(LeadTimeMax::WorkingDays {
                count: 3,
                calendar: "ops".to_owned(),
            }),
        }),
    )];
    missing_calendar.calendars.insert(
        "unused".to_owned(),
        CalendarSpec {
            zone: zone(),
            working_days: Weekdays::weekdays(),
            holidays: Vec::new(),
        },
    );
    assert_eq!(invalid(&missing_calendar)[0].code(), "calendar_unknown");
}

/// Confirmation evaluates the same rules a search does, so a stateless input
/// carries blocks, caps, rest and travel into its verdict and its holds.
#[test]
fn evaluation_still_enforces_blocks_caps_rest_and_travel_on_a_stateless_request() {
    // A block on the host's calendar excludes the proposed start.
    let mut blocked = stateless(monday(0, 0), simple_part(), proposal(monday(9, 15)));
    blocked.participants[0].calendar = Some(vec![Block::new(span(monday(9, 0), monday(9, 30)))]);
    let check = verdict(&blocked);
    assert!(!check.valid);
    assert_eq!(check.reasons[0].code, ReasonCode::Blocked);

    // An existing counted event fills the daily cap the booking would enter.
    let mut counted = simple_part();
    counted.tags = vec![tag("interview")];
    let mut capped =
        stateless(monday(0, 0), counted, proposal(monday(14, 0))).with_occurrences(vec![
            Occurrence::new(
                "interview-1",
                span(monday(9, 0), monday(9, 30)),
                vec!["ana".to_owned()],
            )
            .expect("a well-formed occurrence")
            .with_tags(vec![tag("interview")]),
        ]);
    capped.rules = vec![Rule::new(
        "daily",
        RuleKind::Cap(Cap::new(
            Selector::Tag(tag("interview")),
            CapMeasure::Count,
            1,
            CapPeriod::Day,
            CapPer::Each,
            RuleZone::Event,
            Weekday::Monday,
        )),
    )];
    let check = verdict(&capped);
    assert!(!check.valid);
    assert_eq!(check.reasons[0].code, ReasonCode::CapReached);

    // Activity late on the day before excludes an early start under a rest rule.
    let mut rested = stateless(tuesday(0, 0), simple_part(), proposal(tuesday(9, 0)));
    rested.participants[0].calendar = Some(vec![Block::new(span(monday(18, 30), monday(19, 0)))]);
    rested.rules = vec![presets::rest(
        TimeOfDay::new(18, 0).expect("a valid time"),
        TimeOfDay::new(10, 0).expect("a valid time"),
    )];
    let check = verdict(&rested);
    assert!(!check.valid);
    assert_eq!(check.reasons[0].code, ReasonCode::Rest);

    // Travel the booking needs is judged like the booking, and a clear start
    // returns the holds to write.
    let travelled = Part::new(
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("ana")]),
    )
    .with_travel(Travel::new(
        Duration::from_minutes(20),
        Duration::from_minutes(20),
    ));
    let mut conflict = stateless(monday(0, 0), travelled.clone(), proposal(monday(9, 30)));
    conflict.participants[0].calendar = Some(vec![Block::new(span(monday(9, 0), monday(9, 15)))]);
    let check = verdict(&conflict);
    assert!(!check.valid);
    assert_eq!(check.reasons[0].code, ReasonCode::Travel);

    let clear = verdict(&stateless(monday(0, 0), travelled, proposal(monday(9, 30))));
    assert!(clear.valid);
    assert_eq!(
        clear
            .reserve
            .iter()
            .map(|hold| (hold.span.start(), hold.span.end()))
            .collect::<Vec<_>>(),
        [
            (monday(9, 10), monday(9, 30)),
            (monday(10, 0), monday(10, 20)),
        ]
    );
}

#[test]
fn projection_preserves_occurrences_and_exclusions_for_caps() {
    let mut part = simple_part();
    part.tags = vec![tag("interview")];
    let mut request = Request::new(
        monday(0, 0),
        Goal::single_part(zone(), span(monday(0, 0), monday(23, 0)), part),
    );
    request.participants = vec![host("ana")];
    request.rules = vec![Rule::new(
        "daily",
        RuleKind::Cap(Cap::new(
            Selector::Tag(tag("interview")),
            CapMeasure::Count,
            1,
            CapPeriod::Day,
            CapPer::Each,
            RuleZone::Event,
            Weekday::Monday,
        )),
    )];
    request.occurrences = vec![
        Occurrence::new(
            "existing",
            span(monday(9, 0), monday(9, 30)),
            vec!["ana".to_owned()],
        )
        .expect("a well-formed occurrence")
        .with_tags(vec![tag("interview")]),
    ];

    let capped = verdict(&request.to_slot_check(proposal(monday(14, 0))));
    assert!(!capped.valid);
    assert_eq!(capped.reasons[0].code, ReasonCode::CapReached);

    request.exclude_event_keys.push("existing".to_owned());
    assert!(
        verdict(&request.to_slot_check(proposal(monday(14, 0)))).valid,
        "the same occurrence does not count when it is the booking being moved"
    );
}

#[test]
fn event_exclusions_apply_to_a_stateless_confirmation() {
    let mut moved = stateless(monday(0, 0), simple_part(), proposal(monday(9, 0)));
    let mut old_booking = Block::new(span(monday(9, 0), monday(9, 30)));
    old_booking.event_key = Some("booking-to-move".to_owned());
    moved.participants[0].calendar = Some(vec![old_booking]);

    assert!(!verdict(&moved).valid);
    assert!(
        verdict(&moved.exclude_event_key("booking-to-move")).valid,
        "the event being rescheduled does not block its replacement"
    );
}

#[test]
fn working_calendars_bound_a_stateless_confirmation() {
    let friday = utc((2027, 6, 11), 0, 0);
    let request = |start| {
        stateless(friday, simple_part(), proposal(start))
            .with_rules(vec![Rule::new(
                "horizon",
                RuleKind::LeadTime(LeadTime {
                    min: Duration::ZERO,
                    max: Some(LeadTimeMax::WorkingDays {
                        count: 1,
                        calendar: "ops".to_owned(),
                    }),
                }),
            )])
            .with_calendars(
                [(
                    "ops".to_owned(),
                    CalendarSpec {
                        zone: zone(),
                        working_days: Weekdays::weekdays(),
                        holidays: Vec::new(),
                    },
                )]
                .into_iter()
                .collect(),
            )
    };

    assert!(
        verdict(&request(monday(9, 0))).valid,
        "Monday is the first working day after Friday"
    );
    let check = verdict(&request(tuesday(9, 0)));
    assert!(!check.valid);
    assert_eq!(check.reasons[0].code, ReasonCode::LeadTimeMax);
}

/// Every proposal shape a confirmation can reject reports a pointer rooted at
/// `/proposal`, beside the request fields rather than at their own root.
#[test]
fn every_malformed_proposal_reports_a_proposal_pointer() {
    let base = stateless(monday(0, 0), simple_part(), proposal(monday(9, 0)));
    let pointer = |slot: &SlotCheckRequest| {
        malformed(slot)
            .path()
            .map(str::to_owned)
            .expect("a malformed proposal points at a field")
    };

    let mut unknown_part = base.clone();
    unknown_part.proposal = Proposal::single("other", monday(9, 0), vec![vec!["ana".to_owned()]]);
    assert_eq!(pointer(&unknown_part), "/proposal/events/0/part");

    let mut duplicated_part = base.clone();
    duplicated_part.proposal = Proposal {
        events: vec![
            ProposalEvent {
                part: "main".to_owned(),
                start: monday(9, 0),
                assignment: vec![vec!["ana".to_owned()]],
            },
            ProposalEvent {
                part: "main".to_owned(),
                start: monday(9, 0),
                assignment: vec![vec!["ana".to_owned()]],
            },
        ],
    };
    assert_eq!(pointer(&duplicated_part), "/proposal/events/1/part");

    let mut missing_part = base.clone();
    missing_part.proposal = Proposal { events: Vec::new() };
    assert_eq!(pointer(&missing_part), "/proposal/events");

    let mut wrong_term_count = base.clone();
    wrong_term_count.proposal = Proposal::single("main", monday(9, 0), Vec::new());
    assert_eq!(pointer(&wrong_term_count), "/proposal/events/0/assignment");

    let mut wrong_host_count = base.clone();
    wrong_host_count.proposal = Proposal::single("main", monday(9, 0), vec![Vec::new()]);
    assert_eq!(
        pointer(&wrong_host_count),
        "/proposal/events/0/assignment/0"
    );

    let mut unknown_host = base.clone();
    unknown_host.proposal = Proposal::single("main", monday(9, 0), vec![vec!["ghost".to_owned()]]);
    assert_eq!(pointer(&unknown_host), "/proposal/events/0/assignment/0/0");

    let mut attendee_assigned = base.clone();
    attendee_assigned
        .participants
        .push(Participant::attendee("bo", zone()));
    attendee_assigned.proposal =
        Proposal::single("main", monday(9, 0), vec![vec!["bo".to_owned()]]);
    assert_eq!(
        pointer(&attendee_assigned),
        "/proposal/events/0/assignment/0/0"
    );

    let mut host_mismatch = base.clone();
    host_mismatch.participants.push(host("cy"));
    host_mismatch.goal.parts[0].requirement = Requirement::new(vec![Term::person("ana")]);
    host_mismatch.proposal = Proposal::single("main", monday(9, 0), vec![vec!["cy".to_owned()]]);
    assert_eq!(pointer(&host_mismatch), "/proposal/events/0/assignment/0/0");

    let mut duplicated_host = base.clone();
    duplicated_host.participants.push(host("cy"));
    duplicated_host.goal.parts[0].requirement = Requirement::new(vec![
        Term::at_least(1, Selector::True),
        Term::at_least(1, Selector::True),
    ]);
    duplicated_host.proposal = Proposal::single(
        "main",
        monday(9, 0),
        vec![vec!["ana".to_owned()], vec!["ana".to_owned()]],
    );
    assert_eq!(
        pointer(&duplicated_host),
        "/proposal/events/0/assignment/1/0"
    );

    let mut out_of_range = base.clone();
    out_of_range.proposal = proposal(Instant::MAX);
    assert_eq!(pointer(&out_of_range), "/proposal/events/0/start");
}

/// `Request::to_slot_check` copies the confirmation fields and no search field,
/// so a search request whose search-only configuration validation would reject
/// still projects a confirmable slot.
#[test]
fn a_projection_drops_a_search_configuration_the_confirmation_never_reads() {
    let mut goal = Goal::single(
        zone(),
        span(monday(0, 0), monday(23, 0)),
        Duration::from_minutes(30),
        Requirement::new(vec![Term::person("ana")]),
    );
    // Both a grid and candidate starts is a search error, and the grid zone is
    // unknown; neither is a confirmation field.
    goal.candidates = Some(vec![monday(9, 0)]);
    goal.grid = Some(
        Grid::new(
            Duration::from_minutes(15),
            TimeOfDay::new(9, 0).expect("a valid time"),
            GridZone::Named(ZoneName::new("Mars/Olympus").expect("a zone-shaped name")),
        )
        .expect("a valid grid"),
    );
    let mut request = Request::new(monday(0, 0), goal);
    request.participants = vec![host("ana")];

    let engine = Engine::builder()
        .build()
        .expect("the bundled database builds");
    assert_eq!(
        engine.find_availability(&request).unwrap_err().code(),
        "invalid_request",
        "the search configuration is rejected"
    );
    assert!(
        engine
            .check_slot(&request.to_slot_check(proposal(monday(9, 0))))
            .expect("the confirmation reads no search field")
            .valid
    );
}
