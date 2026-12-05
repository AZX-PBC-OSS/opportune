//! Property tests: paginating a generated search must return the same offers, in
//! the same order and with the same assignments, as the unpaginated search, while
//! every page keeps the whole window's date counts, warnings and exclusions.
//!
//! The comparison is three-way. The unpaginated answer is checked against the
//! reference oracle (which decides every candidate start from the specification,
//! sharing none of the engine's interval or matching code), and the concatenated
//! pages are checked against that answer offer for offer. A pagination bug
//! therefore has to agree with both the engine's own unpaginated pass and the
//! oracle to pass, and a bug in either shows up here rather than in a shared blind
//! spot.

use std::sync::OnceLock;

use opportune::Engine;
use opportune::model::{Offer, Request, Response};
use opportune::time::{Instant, TimeZoneDatabase};
use opportune_testkit::a1::{A1Case, A1Oracle, Decision as A1Decision};
use opportune_testkit::a2::{A2Case, A2Oracle, Decision as A2Decision, offered_starts};
use opportune_testkit::generators::{a1_case, a2_case};
use proptest::prelude::*;

fn database() -> &'static TimeZoneDatabase {
    static DATABASE: OnceLock<TimeZoneDatabase> = OnceLock::new();
    DATABASE.get_or_init(|| TimeZoneDatabase::bundled().expect("the bundled database is present"))
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    ENGINE.get_or_init(|| {
        Engine::builder()
            .build()
            .expect("the bundled database builds")
    })
}

/// A page size that walks a handful of pages whatever the case's size: small
/// enough that truncation is the rule, large enough that the walk stays cheap.
fn page_size(offers: usize) -> usize {
    (offers / 4).max(1)
}

/// Asserts a page keeps the whole window's answer, comparing the fields a caller
/// renders a calendar or an explanation from.
fn assert_page_is_window_wide(page: &Response, whole: &Response) -> Result<(), TestCaseError> {
    prop_assert_eq!(
        page.next_cursor.is_some(),
        page.truncated,
        "next_cursor is present exactly when the page is truncated"
    );
    prop_assert_eq!(&page.dates, &whole.dates, "dates");
    prop_assert_eq!(&page.warnings, &whole.warnings, "warnings");
    prop_assert_eq!(&page.excluded, &whole.excluded, "excluded");
    prop_assert_eq!(
        page.excluded_truncated,
        whole.excluded_truncated,
        "excluded_truncated"
    );
    Ok(())
}

/// Follows `next_cursor` from the first page until the search stops truncating,
/// asserting each page keeps the window-wide answer.
fn walk(engine: &Engine, request: &Request, whole: &Response) -> Result<Vec<Offer>, TestCaseError> {
    let mut offers = Vec::new();
    let mut cursor = None;
    let mut walked_pages = 0_usize;
    loop {
        let mut page_request = request.clone();
        page_request.limit = Some(page_size(whole.offers.len()));
        page_request.cursor = cursor.take();
        let page = engine.find_availability(&page_request).unwrap();
        assert_page_is_window_wide(&page, whole)?;
        offers.extend(page.offers.iter().cloned());
        walked_pages += 1;
        prop_assert!(
            walked_pages <= whole.offers.len() + 1,
            "the cursor walk did not terminate within the possible page count"
        );
        prop_assert!(
            offers.len() <= whole.offers.len(),
            "the page sequence returned more offers than the unpaginated answer"
        );
        cursor = page.next_cursor;
        if cursor.is_none() {
            prop_assert!(
                whole.offers.len() <= 1 || walked_pages >= 2,
                "the page size split a multi-offer answer into pages"
            );
            return Ok(offers);
        }
    }
}

/// Asserts a zero offer limit names the first bookable start, and that resuming
/// from it returns the whole unpaginated sequence.
fn assert_zero_limit_resumes(
    engine: &Engine,
    request: &Request,
    whole: &Response,
) -> Result<(), TestCaseError> {
    let mut zero = request.clone();
    zero.limit = Some(0);
    let page = engine.find_availability(&zero).unwrap();
    assert_page_is_window_wide(&page, whole)?;
    prop_assert!(
        page.offers.is_empty(),
        "a zero offer limit returns no offers"
    );
    let Some(cursor) = page.next_cursor else {
        prop_assert!(
            whole.offers.is_empty(),
            "a search with bookable starts must hand back a cursor"
        );
        return Ok(());
    };
    prop_assert!(!whole.offers.is_empty(), "a cursor implies bookable starts");
    let mut resumed = request.clone();
    resumed.limit = Some(whole.offers.len());
    resumed.cursor = Some(cursor);
    let resumed = engine.find_availability(&resumed).unwrap();
    prop_assert_eq!(
        &resumed.offers,
        &whole.offers,
        "the zero-limit cursor resumes the sequence"
    );
    prop_assert!(
        !resumed.truncated,
        "the whole sequence fits the resumed limit"
    );
    Ok(())
}

fn a1_pagination_is_the_unpaginated_answer(case: &A1Case) -> Result<(), TestCaseError> {
    let request = case.to_request();
    let whole = engine().find_availability(&request).unwrap();
    prop_assert!(!whole.truncated, "the case's offer limit truncated");

    let oracle = A1Oracle::new(case, database());
    let expected: Vec<Instant> = oracle
        .decisions()
        .into_iter()
        .filter(|(_, decision)| matches!(decision, A1Decision::Offered))
        .map(|(start, _)| start)
        .collect();
    prop_assert_eq!(
        offered_starts(&whole),
        expected,
        "the unpaginated answer and the oracle"
    );

    let pages = walk(engine(), &request, &whole)?;
    prop_assert_eq!(
        &pages,
        &whole.offers,
        "the pages concatenate to the unpaginated offers"
    );
    assert_zero_limit_resumes(engine(), &request, &whole)
}

fn a2_pagination_is_the_unpaginated_answer(case: &A2Case) -> Result<(), TestCaseError> {
    if !case.statically_fillable() {
        return Ok(());
    }
    let request = case.to_request();
    let whole = engine().find_availability(&request).unwrap();
    prop_assert!(!whole.truncated, "the case's offer limit truncated");

    let oracle = A2Oracle::new(case, database());
    let expected: Vec<Instant> = oracle
        .decisions()
        .into_iter()
        .filter(|(_, decision)| matches!(decision, A2Decision::Offered { .. }))
        .map(|(start, _)| start)
        .collect();
    prop_assert_eq!(
        offered_starts(&whole),
        expected,
        "the unpaginated answer and the oracle"
    );

    let pages = walk(engine(), &request, &whole)?;
    prop_assert_eq!(
        &pages,
        &whole.offers,
        "the pages concatenate to the unpaginated offers"
    );
    assert_zero_limit_resumes(engine(), &request, &whole)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn a1_pagination_is_the_unpaginated_answer_and_the_oracle(case in a1_case()) {
        a1_pagination_is_the_unpaginated_answer(&case)?;
    }

    #[test]
    fn a2_pagination_is_the_unpaginated_answer_and_the_oracle(case in a2_case()) {
        a2_pagination_is_the_unpaginated_answer(&case)?;
    }
}
