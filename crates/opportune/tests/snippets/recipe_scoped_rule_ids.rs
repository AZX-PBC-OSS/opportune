// Two hosts with the same local rule IDs, each judged by their own rules.

use opportune::Engine;
use opportune::model::{
    Explain, Goal, Participant, Proposal, ProposalEvent, Request, Requirement, Rule, Span, Term,
};
use opportune::presets;
use opportune::reasons::ReasonCode;
use opportune::tags::Selector;
use opportune::time::{
    Date, Duration, Instant, RuleZone, TimeOfDay, WallEnd, Weekday, Weekdays, ZoneName,
};

/// The UTC instant of a civil date and time, for readable request data.
fn utc(date: (i16, i8, i8), clock: (u8, u8)) -> Instant {
    Instant::from_utc(
        Date::new(date.0, date.1, date.2).expect("a valid civil date"),
        TimeOfDay::new(clock.0, clock.1).expect("a valid time of day"),
    )
    .expect("UTC has no transitions")
}

/// The `hours` window rule, before it is scoped to its participants.
fn hours(from: u8, to: u8) -> Result<Rule, Box<dyn std::error::Error>> {
    Ok(presets::business_hours(
        RuleZone::Participant,
        Weekdays::single(Weekday::Monday),
        TimeOfDay::new(from, 0)?,
        WallEnd::Time(TimeOfDay::new(to, 0)?),
    )?
    .with_id("hours"))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let zone = ZoneName::utc();
    let window = Span::new(utc((2027, 6, 14), (8, 0)), utc((2027, 6, 14), (12, 0)))?;
    let mut request = Request::new(
        utc((2027, 6, 14), (0, 0)),
        Goal::single(
            zone.clone(),
            window,
            Duration::from_minutes(30),
            Requirement::new(vec![Term::person("alice"), Term::person("bob")]),
        ),
    );
    request.participants = vec![
        Participant::new("alice", zone.clone()).with_calendar(vec![]),
        Participant::new("bob", zone.clone()).with_calendar(vec![]),
    ];
    request.explain = Some(Explain::new(10_000));

    // The same ID on both rules: Alice's is bounded by replacing `who` with an ID
    // set, Bob's by narrowing the preset's default host selector to one.
    request
        .rules
        .push(hours(9, 11)?.with_who(Selector::ids(["alice"])));
    request
        .rules
        .push(hours(10, 12)?.and_who(Selector::ids(["bob"])));

    let engine = Engine::builder().build()?;
    assert!(
        engine.validate(&request).is_valid(),
        "disjoint explicit ID sets may share the ID"
    );
    let response = engine.find_availability(&request)?;

    let starts: Vec<Instant> = response
        .offers
        .iter()
        .filter_map(opportune::Offer::start)
        .collect();
    assert_eq!(
        starts,
        [
            utc((2027, 6, 14), (10, 0)),
            utc((2027, 6, 14), (10, 30))
        ],
        "only the hours both hosts work are bookable"
    );

    // 09:00 is inside Alice's hours and outside Bob's, and the reason cites the
    // shared, unprefixed ID beside the participant whose own rule closed it.
    let nine = utc((2027, 6, 14), (9, 0));
    let excluded = response
        .excluded
        .iter()
        .find(|entry| entry.start == nine)
        .ok_or("09:00 is excluded")?;
    let bob = excluded
        .reasons
        .iter()
        .find(|reason| reason.participant.as_deref() == Some("bob"))
        .ok_or("Bob's own hours close 09:00")?;
    assert_eq!(bob.code, ReasonCode::OutsideWindow);
    assert_eq!(bob.rule.as_deref(), Some("hours"));

    // Confirmation cites the same ID for the same participant.
    let proposal = Proposal {
        events: vec![ProposalEvent {
            part: "main".to_owned(),
            start: nine,
            assignment: vec![vec!["alice".to_owned()], vec!["bob".to_owned()]],
        }],
    };
    let check = engine.check_slot(&request.to_slot_check(proposal))?;
    assert!(!check.valid);
    assert!(check.reasons.iter().any(|reason| {
        reason.participant.as_deref() == Some("bob")
            && reason.code == ReasonCode::OutsideWindow
            && reason.rule.as_deref() == Some("hours")
    }));

    // A second `hours` inside Bob's scope overlaps the first and is refused.
    let mut overlapping = request.clone();
    overlapping
        .rules
        .push(hours(10, 12)?.and_who(Selector::ids(["bob"])));
    let duplicate = engine
        .validate(&overlapping)
        .errors
        .into_iter()
        .find(|finding| finding.code() == "rule_id_duplicate")
        .ok_or("the overlapping scope is refused")?;
    assert_eq!(duplicate.path(), Some("/rules/2/id"));
    Ok(())
}
