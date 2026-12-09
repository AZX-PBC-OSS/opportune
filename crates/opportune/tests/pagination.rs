//! End-to-end tests for native cursor pagination: a request carrying
//! `Request::cursor` resumes the search it was cut from, so following
//! `Response::next_cursor` page by page reproduces the unpaginated answer's
//! offers exactly, while every page keeps the whole window's date counts,
//! warnings and exclusions.
//!
//! Every test drives the public `Engine`, so deleting the pagination behaviour it
//! covers — the cursor codec, the resume skip, the next-cursor computation, or
//! the validation that ties them together — turns it red.
//!
//! Everything here needs the bundled database for its zone matrix, so the file is
//! compiled only when the feature is on.

#![cfg(feature = "bundled-tzdb")]

use std::collections::BTreeMap;

use opportune::model::{
    Block, Explain, Goal, Offer, Part, Participant, Request, Requirement, Response, Rule, RuleKind,
    Span, Term,
};
use opportune::tags::{Selector, Tag};
use opportune::time::{
    Date, Duration, Grid, GridZone, Instant, LocalResolution, RuleZone, TimeOfDay, WallEnd,
    WallRange, Weekday, Weekdays, WeeklyKey, WindowSpec, ZoneName,
};
use opportune::{Engine, Error};

/// `count` minutes after the earliest supported instant, `1975-01-01T00:00Z`.
fn minutes(count: i64) -> Instant {
    Instant::from_minutes(Instant::MIN.minutes() + count).unwrap()
}

fn span(start: Instant, end: Instant) -> Span {
    Span::new(start, end).unwrap()
}

fn name(zone: &str) -> ZoneName {
    ZoneName::new(zone).unwrap()
}

fn engine() -> Engine {
    Engine::builder().build().unwrap()
}

fn free_participant(id: &str, zone: &str) -> Participant {
    let mut participant = Participant::new(id, name(zone));
    participant.calendar = Some(Vec::new());
    participant
}

/// A request over `window` for a `duration`-minute booking of `terms`, with the
/// participants carrying the calendars they were built with and no rules.
fn request_over(
    window: Span,
    duration: Duration,
    terms: Vec<Term>,
    participants: Vec<Participant>,
) -> Request {
    let part = Part::new(duration, Requirement::new(terms));
    let mut request = Request::new(minutes(0), Goal::new(name("UTC"), window, vec![part]));
    request.participants = participants;
    request
}

/// A one-host request over `window`, with an explanation limit wide enough that
/// the whole window's exclusions fit.
fn single_host_request(window: Span, participant: Participant, rules: Vec<Rule>) -> Request {
    let mut request = request_over(
        window,
        Duration::from_minutes(30),
        vec![Term::person(participant.id.clone())],
        vec![participant],
    );
    request.rules = rules;
    request.explain = Some(Explain::new(10_000));
    request
}

/// A window open 09:00–17:00 on every local day, in the goal's zone.
fn business_window() -> WindowSpec {
    let hours = WallRange::new(
        TimeOfDay::new(9, 0).unwrap(),
        WallEnd::Time(TimeOfDay::new(17, 0).unwrap()),
    )
    .unwrap();
    WindowSpec::new(
        RuleZone::Participant,
        vec![
            WeeklyKey::new(
                Weekdays::range(Weekday::Monday, Weekday::Sunday),
                vec![hours],
            )
            .unwrap(),
        ],
        Vec::new(),
    )
    .unwrap()
}

/// The documented cursor token for `from`: unpadded `base64url` of
/// `v1:<minutes>`. Cases address a page start the engine has not itself handed
/// back — before the window, past its end, or between two candidates — which no
/// response can produce.
fn cursor_at(from: Instant) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let payload = format!("v1:{}", from.minutes());
    let mut token = String::new();
    for quantum in payload.as_bytes().chunks(3) {
        let second = quantum.get(1).copied().unwrap_or(0);
        let third = quantum.get(2).copied().unwrap_or(0);
        let packed = (u32::from(quantum[0]) << 16) | (u32::from(second) << 8) | u32::from(third);
        token.push(char::from(ALPHABET[(packed >> 18) as usize & 0x3f]));
        token.push(char::from(ALPHABET[(packed >> 12) as usize & 0x3f]));
        if quantum.len() > 1 {
            token.push(char::from(ALPHABET[(packed >> 6) as usize & 0x3f]));
        }
        if quantum.len() > 2 {
            token.push(char::from(ALPHABET[packed as usize & 0x3f]));
        }
    }
    token
}

/// The start instants of the response's offers.
fn offer_starts(response: &Response) -> Vec<Instant> {
    response
        .offers
        .iter()
        .map(|offer| offer.start().unwrap())
        .collect()
}

/// Every page of `request` at `page_limit` offers, following `next_cursor` until
/// the search stops truncating.
///
/// The walk is bounded by the unpaginated offer count, so a cursor that failed to
/// advance fails the test rather than hanging it.
fn pages(engine: &Engine, request: &Request, page_limit: usize) -> Vec<Response> {
    let whole = engine.find_availability(request).unwrap();
    let bound = whole.offers.len() + 1;
    let mut pages = Vec::new();
    let mut cursor = None;
    loop {
        let mut page_request = request.clone();
        page_request.limit = Some(page_limit);
        page_request.cursor = cursor.take();
        let page = engine.find_availability(&page_request).unwrap();
        assert!(
            pages.len() < bound,
            "the cursor did not advance past {} offers at limit {page_limit}",
            whole.offers.len()
        );
        assert_eq!(
            page.next_cursor.is_some(),
            page.truncated,
            "next_cursor must be present exactly when the page is truncated"
        );
        cursor.clone_from(&page.next_cursor);
        pages.push(page);
        if cursor.is_none() {
            return pages;
        }
    }
}

/// Asserts a page keeps the whole window's answer: the date counts, warnings and
/// exclusions are computed over the entire search window, not just the page.
fn assert_window_answer_is_invariant(page: &Response, whole: &Response, context: &str) {
    assert_eq!(page.dates, whole.dates, "{context}: dates");
    assert_eq!(page.warnings, whole.warnings, "{context}: warnings");
    assert_eq!(page.excluded, whole.excluded, "{context}: excluded");
    assert_eq!(
        page.excluded_truncated, whole.excluded_truncated,
        "{context}: excluded_truncated"
    );
}

/// Asserts following the pages at `page_limit` concatenates to the unpaginated
/// answer, offer for offer, and that every page repeats the window-wide answer.
fn assert_pagination_preserves_the_answer(engine: &Engine, request: &Request, page_limit: usize) {
    let whole = engine.find_availability(request).unwrap();
    assert!(!whole.truncated, "the case's own limit must not truncate");
    assert_eq!(whole.next_cursor, None);
    assert!(
        !whole.offers.is_empty(),
        "the case produces offers, so pagination has something to walk"
    );
    let context = format!("limit {page_limit}");
    let pages = pages(engine, request, page_limit);
    let concatenated: Vec<Offer> = pages.iter().flat_map(|page| page.offers.clone()).collect();
    assert_eq!(concatenated, whole.offers, "{context}: offers");
    assert_eq!(
        pages.iter().map(|page| page.offers.len()).sum::<usize>(),
        whole.offers.len(),
        "{context}: every offer is returned exactly once"
    );
    for (index, page) in pages.iter().enumerate() {
        assert_window_answer_is_invariant(page, &whole, &format!("{context} page {index}"));
    }
    // Every page but the last is truncated and holds exactly the page limit; the
    // last stops the search, whether or not it fills the page.
    for page in &pages[..pages.len() - 1] {
        assert!(page.truncated, "{context}: a non-final page is truncated");
        assert_eq!(page.offers.len(), page_limit, "{context}: a full page");
    }
    let last = pages.last().unwrap();
    assert!(
        !last.truncated,
        "{context}: the final page is not truncated"
    );
}

#[test]
fn a_standard_grid_paginates_to_the_unpaginated_sequence() {
    let request = single_host_request(
        span(minutes(0), minutes(2 * 24 * 60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    for page_limit in [1, 2, 5, 10] {
        assert_pagination_preserves_the_answer(&engine(), &request, page_limit);
    }
}

#[test]
fn a_custom_grid_paginates_across_both_daylight_saving_transitions() {
    // 2027's transitions in `America/Los_Angeles`: spring forward on 14 March
    // (a 23-hour day) and fall back on 7 November (a 25-hour day).
    let zone = name("America/Los_Angeles");
    let local = engine().time_zone_database().zone(zone.as_str()).unwrap();
    let mut counts = Vec::new();
    for (month, day) in [(3, 14), (11, 7)] {
        let date = Date::new(2027, month, day).unwrap();
        let next = date.plus_days(1).unwrap();
        let midnight = |date: Date| match local.resolve_local(date, TimeOfDay::MIDNIGHT).unwrap() {
            LocalResolution::Unique(instant) => instant,
            other => panic!("{date} has a unique local midnight: {other:?}"),
        };
        let window = span(midnight(date), midnight(next));
        let mut request = single_host_request(
            window,
            free_participant("host", "America/Los_Angeles"),
            Vec::new(),
        );
        request.goal.zone = zone.clone();
        request.goal.display_zone = zone.clone();
        request.goal.grid = Some(
            Grid::new(
                Duration::from_minutes(20),
                TimeOfDay::MIDNIGHT,
                GridZone::Named(zone.clone()),
            )
            .unwrap(),
        );
        for page_limit in [1, 3, 7] {
            assert_pagination_preserves_the_answer(&engine(), &request, page_limit);
        }
        let offers = engine().find_availability(&request).unwrap().offers.len();
        counts.push(offers);
    }
    // A 23-hour day holds fewer candidate starts than a 25-hour one, so the
    // walk above crossed a real transition rather than an ordinary day.
    assert!(
        counts[0] < counts[1],
        "the spring-forward day ({}) must be shorter than the fall-back day ({})",
        counts[0],
        counts[1]
    );
}

#[test]
fn explicitly_spaced_candidates_paginate_at_one_minute_steps() {
    let starts: Vec<Instant> = (0..40).map(minutes).collect();
    let mut request = single_host_request(
        span(minutes(0), minutes(60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    request.goal.candidates = Some(starts);
    for page_limit in [1, 4] {
        assert_pagination_preserves_the_answer(&engine(), &request, page_limit);
    }
}

#[test]
fn weighted_panel_assignments_are_identical_on_every_page() {
    let participants = [
        free_participant("alice", "UTC"),
        free_participant("bob", "UTC"),
        free_participant("carol", "UTC"),
    ];
    let mut request = request_over(
        span(minutes(0), minutes(24 * 60)),
        Duration::from_minutes(30),
        vec![Term::at_least(2, Selector::True)],
        participants.to_vec(),
    );
    request.explain = Some(Explain::new(10_000));
    let weights: BTreeMap<String, i32> = [("alice", 5), ("bob", 1), ("carol", 3)]
        .into_iter()
        .map(|(id, weight)| (id.to_owned(), weight))
        .collect();
    request.weights = weights;

    // The heaviest pair is chosen at every start, so the pages must agree with
    // the unpaginated answer on the assignment, not only on the starts.
    for page_limit in [1, 4, 9] {
        assert_pagination_preserves_the_answer(&engine(), &request, page_limit);
    }
    let whole = engine().find_availability(&request).unwrap();
    for offer in &whole.offers {
        assert_eq!(
            offer.events[0].assignment,
            vec![vec!["alice".to_owned(), "carol".to_owned()]],
            "the heaviest pair is assigned"
        );
    }
}

#[test]
fn a_zero_offer_limit_resumes_at_the_first_bookable_start() {
    let request = single_host_request(
        span(minutes(0), minutes(24 * 60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let whole = engine().find_availability(&request).unwrap();

    let mut empty_page = request.clone();
    empty_page.limit = Some(0);
    let page = engine().find_availability(&empty_page).unwrap();
    assert!(page.offers.is_empty());
    assert!(page.truncated, "bookable starts remain, so the page is cut");
    assert_window_answer_is_invariant(&page, &whole, "zero offer limit");

    // Resuming with a real limit returns the whole sequence from its first offer:
    // a zero-limit page hands back an inclusive cursor rather than one past the
    // first offer, which would drop it.
    let mut resumed = request.clone();
    resumed.cursor = page.next_cursor;
    resumed.limit = Some(whole.offers.len());
    let resumed = engine().find_availability(&resumed).unwrap();
    assert_eq!(resumed.offers, whole.offers);
    assert!(!resumed.truncated);
    assert_eq!(resumed.next_cursor, None);
}

#[test]
fn a_zero_offer_limit_with_nothing_bookable_has_no_next_cursor() {
    let participant = {
        let mut participant = free_participant("host", "UTC");
        participant.calendar = Some(vec![Block::new(span(minutes(0), minutes(24 * 60)))]);
        participant
    };
    let mut request =
        single_host_request(span(minutes(0), minutes(24 * 60)), participant, Vec::new());
    request.limit = Some(0);
    let page = engine().find_availability(&request).unwrap();
    assert!(page.offers.is_empty());
    assert!(!page.truncated);
    assert_eq!(page.next_cursor, None);
}

#[test]
fn a_cursor_before_the_search_window_answers_the_first_page() {
    let request = single_host_request(
        span(minutes(60), minutes(24 * 60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let mut before = request.clone();
    before.cursor = Some(cursor_at(minutes(0)));
    before.limit = Some(5);
    let page = engine().find_availability(&before).unwrap();

    let mut first = request.clone();
    first.limit = Some(5);
    let first = engine().find_availability(&first).unwrap();
    assert_eq!(page.offers, first.offers);
    let whole = engine().find_availability(&request).unwrap();
    assert_window_answer_is_invariant(&page, &whole, "before the window");
}

#[test]
fn a_cursor_at_or_past_the_search_window_ends_the_search_without_losing_the_window_answer() {
    let request = single_host_request(
        span(minutes(0), minutes(24 * 60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let whole = engine().find_availability(&request).unwrap();
    for from in [minutes(24 * 60), Instant::MAX] {
        let mut page_request = request.clone();
        page_request.cursor = Some(cursor_at(from));
        page_request.limit = Some(5);
        let page = engine().find_availability(&page_request).unwrap();
        assert!(
            page.offers.is_empty(),
            "no start remains at or past the cursor"
        );
        assert!(!page.truncated);
        assert_eq!(page.next_cursor, None);
        // The window-wide answer is still the whole window's: a caller rendering a
        // calendar from the last page is not told every day is empty.
        assert_window_answer_is_invariant(&page, &whole, "past the window");
    }
}

#[test]
fn a_cursor_between_two_candidates_resumes_at_the_next_one() {
    let mut request = single_host_request(
        span(minutes(0), minutes(120)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    request.goal.candidates = Some(vec![minutes(0), minutes(30), minutes(60), minutes(90)]);
    let mut page_request = request.clone();
    // The documented token format lets a caller name an instant the grid never
    // produces; the next start at or after it is the first one offered.
    page_request.cursor = Some(cursor_at(minutes(15)));
    let page = engine().find_availability(&page_request).unwrap();
    assert_eq!(
        offer_starts(&page),
        [minutes(30), minutes(60), minutes(90)],
        "the start before the cursor is skipped and the next one is offered"
    );
}

#[test]
fn a_cancellation_between_pages_surfaces_the_freed_start_without_repeating_the_last_offer() {
    // The one-minute block at 00:30 keeps that start out of page 1, so page 1
    // emits 00:00 and records 01:00 as the first unreturned start.
    let held = {
        let mut participant = free_participant("host", "UTC");
        participant.calendar = Some(vec![Block::new(span(minutes(30), minutes(31)))]);
        participant
    };
    let mut request = single_host_request(span(minutes(0), minutes(120)), held, Vec::new());
    request.goal.candidates = Some(vec![minutes(0), minutes(30), minutes(60), minutes(90)]);
    request.limit = Some(1);

    let first_page = engine().find_availability(&request).unwrap();
    assert_eq!(offer_starts(&first_page), [minutes(0)]);
    assert!(first_page.truncated);
    let cursor = first_page.next_cursor.clone().expect("page 1 truncates");

    // The block is cancelled between the pages: the freed start lies after the
    // last offer the caller already has and before the first unreturned start.
    let freed = free_participant("host", "UTC");
    let mut second_page_request = request.clone();
    second_page_request.participants = vec![freed];
    second_page_request.cursor = Some(cursor);
    second_page_request.limit = Some(3);
    let second_page = engine().find_availability(&second_page_request).unwrap();
    assert_eq!(
        offer_starts(&second_page),
        [minutes(30), minutes(60), minutes(90)],
        "the freed start arrives on the next page and 00:00 is not repeated"
    );
}

#[test]
fn a_booking_between_pages_neither_repeats_nor_shifts_later_offers() {
    let request = {
        let mut request = single_host_request(
            span(minutes(0), minutes(120)),
            free_participant("host", "UTC"),
            Vec::new(),
        );
        request.limit = Some(1);
        request
    };
    let first_page = engine().find_availability(&request).unwrap();
    assert_eq!(offer_starts(&first_page), [minutes(0)]);
    let cursor = first_page.next_cursor.clone().expect("page 1 truncates");

    // The caller books the second candidate between pages, so that start drops
    // out; every later start keeps its position.
    let booked = {
        let mut participant = free_participant("host", "UTC");
        participant.calendar = Some(vec![Block::new(span(minutes(30), minutes(60)))]);
        participant
    };
    let mut second_page_request = request.clone();
    second_page_request.participants = vec![booked];
    second_page_request.cursor = Some(cursor);
    second_page_request.limit = Some(2);
    let second_page = engine().find_availability(&second_page_request).unwrap();
    assert_eq!(
        offer_starts(&second_page),
        [minutes(60), minutes(90)],
        "the booked start is gone and later offers are not shifted"
    );
}

#[test]
fn an_invalid_cursor_is_rejected_at_the_cursor_field() {
    let request = single_host_request(
        span(minutes(0), minutes(60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    for token in [
        "",
        " ",
        "not base64url!",
        "djE6MTAwMDAwMDAwMA==",
        "v2:1000000",
        "djE6MDA",
        "AAAA",
        &"A".repeat(10 * 1024),
    ] {
        let mut invalid = request.clone();
        invalid.cursor = Some(token.to_owned());

        let diagnostics = engine().validate(&invalid);
        assert_eq!(
            diagnostics
                .errors
                .iter()
                .map(|error| (error.code(), error.path()))
                .collect::<Vec<_>>(),
            [("invalid_cursor", Some("/cursor"))],
            "{token:?}"
        );

        let error = engine().find_availability(&invalid).unwrap_err();
        assert_eq!(error.code(), "invalid_request", "{token:?}");
        let Error::InvalidRequest { errors } = error else {
            panic!("a rejected search is an invalid_request: {token:?}");
        };
        assert_eq!(
            errors
                .iter()
                .map(|error| (error.code(), error.path()))
                .collect::<Vec<_>>(),
            [("invalid_cursor", Some("/cursor"))],
            "{token:?}"
        );
    }
}

#[test]
fn a_valid_cursor_passes_validation() {
    let request = single_host_request(
        span(minutes(0), minutes(60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let cursor = cursor_at(minutes(30));
    let with_cursor = request.with_cursor(cursor.clone());
    assert_eq!(with_cursor.cursor, Some(cursor));
    assert!(engine().validate(&with_cursor).is_valid());
}

#[test]
fn confirming_a_booking_ignores_the_cursor() {
    let request = single_host_request(
        span(minutes(0), minutes(60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let offer = engine().find_availability(&request).unwrap().offers[0].clone();

    // A confirmation judges the start it proposes, not where a search would
    // resume, so even an unreadable cursor decides nothing for it.
    let mut unreadable = request.clone();
    unreadable.cursor = Some("not a cursor".to_owned());
    assert!(!engine().validate(&unreadable).is_valid());
    let check = engine()
        .check_slot(&unreadable.to_slot_check(offer.to_proposal()))
        .unwrap();
    assert!(check.valid);
    assert!(check.reasons.is_empty());

    // A readable cursor past every start does not stop the proposed booking from
    // being confirmed either.
    let mut past = request.clone();
    past.cursor = Some(cursor_at(Instant::MAX));
    let check = engine()
        .check_slot(&past.to_slot_check(offer.to_proposal()))
        .unwrap();
    assert!(check.valid);
}

#[test]
fn a_later_page_still_counts_the_offers_on_earlier_dates() {
    let request = single_host_request(
        span(minutes(0), minutes(2 * 24 * 60)),
        free_participant("host", "UTC"),
        Vec::new(),
    );
    let whole = engine().find_availability(&request).unwrap();
    assert_eq!(whole.offers.len(), 96, "48 starts a day over two days");

    let mut second_day = request.clone();
    second_day.limit = Some(48);
    let first = engine().find_availability(&second_day).unwrap();
    let cursor = first.next_cursor.clone().expect("the first day truncates");
    second_day.cursor = Some(cursor);
    let page = engine().find_availability(&second_day).unwrap();

    assert_eq!(
        page.offers[0].start(),
        Some(minutes(24 * 60)),
        "the page starts on the second day"
    );
    assert_eq!(
        page.dates[0].offers, 48,
        "a calendar built from this page still counts the first day's offers"
    );
    assert_eq!(page.dates, whole.dates);
}

#[test]
fn the_windows_exclusions_repeat_on_every_page() {
    // The block excludes the starts it covers, so every page explains them — and a
    // narrow explanation limit cuts the list short identically on each page.
    let held = {
        let mut participant = free_participant("host", "UTC");
        participant.calendar = Some(vec![Block::new(span(minutes(60), minutes(3 * 60)))]);
        participant
    };
    for (explain_limit, cut_short) in [(10_000, false), (2, true)] {
        let mut request =
            single_host_request(span(minutes(0), minutes(6 * 60)), held.clone(), Vec::new());
        request.explain = Some(Explain::new(explain_limit));
        let whole = engine().find_availability(&request).unwrap();
        assert!(
            !whole.excluded.is_empty(),
            "the block leaves excluded starts to explain"
        );
        assert_eq!(
            whole.excluded_truncated, cut_short,
            "explanation limit {explain_limit}"
        );
        assert_pagination_preserves_the_answer(&engine(), &request, 5);
    }
}

#[test]
fn a_window_wide_warning_repeats_on_every_page() {
    // A rule whose `when` matches no part is warned about once per request, and
    // the warning must not change with the page.
    let inert = Rule::new("never", RuleKind::Window(business_window()))
        .with_when(Selector::Tag(Tag::new("absent").unwrap()));
    let request = single_host_request(
        span(minutes(0), minutes(24 * 60)),
        free_participant("host", "UTC"),
        vec![inert],
    );
    let whole = engine().find_availability(&request).unwrap();
    assert!(
        whole
            .warnings
            .iter()
            .any(|warning| warning.code() == "when_matches_no_part"),
        "the case carries a window-wide warning: {:?}",
        whole.warnings
    );
    assert!(!whole.offers.is_empty(), "the inert rule leaves offers");
    for page_limit in [1, 5] {
        assert_pagination_preserves_the_answer(&engine(), &request, page_limit);
    }
}
