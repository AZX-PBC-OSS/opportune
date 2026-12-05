// Reading a long shortlist one page at a time, without narrowing the search.

use opportune::Engine;
use opportune::model::{Goal, Participant, Request, Requirement, Span, Term};
use opportune::time::{Date, Duration, Instant, TimeOfDay, ZoneName};

/// The UTC instant of a civil date and time, for readable request data.
fn utc(date: (i16, i8, i8), clock: (u8, u8)) -> Instant {
    Instant::from_utc(
        Date::new(date.0, date.1, date.2).expect("a valid civil date"),
        TimeOfDay::new(clock.0, clock.1).expect("a valid time of day"),
    )
    .expect("UTC has no transitions")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let zone = ZoneName::utc();
    let window = Span::new(utc((2027, 6, 14), (0, 0)), utc((2027, 6, 16), (0, 0)))?;
    let mut request = Request::new(
        utc((2027, 6, 13), (0, 0)),
        Goal::single(
            zone.clone(),
            window,
            Duration::from_minutes(30),
            Requirement::new(vec![Term::person("ana")]),
        ),
    );
    request
        .participants
        .push(Participant::new("ana", zone).with_calendar(vec![]));

    let engine = Engine::builder().build()?;
    let whole = engine.find_availability(&request)?;
    assert!(!whole.truncated, "the default limit keeps this shortlist whole");
    assert_eq!(whole.next_cursor, None, "a whole answer names no cursor");

    let mut collected = Vec::new();
    let mut cursor = None;
    loop {
        let mut page_request = request.clone();
        page_request.limit = Some(3);
        page_request.cursor = cursor.take();
        let page = engine.find_availability(&page_request)?;
        // A page is a page of the same search, not a narrower one: the date counts
        // a picker renders are the whole window's on every page.
        assert_eq!(page.dates, whole.dates, "every page reports the whole window");
        collected.extend(
            page.offers
                .iter()
                .map(|offer| offer.start().expect("an offer has an event")),
        );
        let Some(next) = page.next_cursor else {
            assert!(!page.truncated, "the page that ends the search is whole");
            break;
        };
        assert!(page.truncated, "only a truncated page names the next one");
        cursor = Some(next);
    }
    let whole_starts: Vec<Instant> = whole
        .offers
        .iter()
        .map(|offer| offer.start().expect("an offer has an event"))
        .collect();
    assert_eq!(collected, whole_starts, "the pages are the unpaginated answer");

    // `limit: 0` is the preview: no offers, the same date counts, and a cursor
    // that resumes inclusively at the first bookable start.
    let mut preview_request = request.clone();
    preview_request.limit = Some(0);
    let preview = engine.find_availability(&preview_request)?;
    assert!(preview.offers.is_empty());
    assert!(preview.truncated);
    assert_eq!(preview.dates, whole.dates);
    let mut resume_request = request.clone();
    resume_request.limit = Some(1);
    resume_request.cursor.clone_from(&preview.next_cursor);
    let first = engine.find_availability(&resume_request)?;
    assert_eq!(first.offers, whole.offers[..1].to_vec());

    // A token that is not canonical is the request's own finding, at the field
    // the caller sent, and the search never starts.
    let mut rejected = request.clone();
    rejected.cursor = Some("not-a-cursor".to_owned());
    let diagnostics = engine.validate(&rejected);
    let finding = diagnostics
        .errors
        .iter()
        .find(|finding| finding.code() == "invalid_cursor")
        .ok_or("the invalid cursor is reported")?;
    assert_eq!(finding.path(), Some("/cursor"));
    Ok(())
}
