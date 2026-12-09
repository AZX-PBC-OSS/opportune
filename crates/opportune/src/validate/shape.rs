//! Structural and shape checks: participants, goal, search grid/cursor, zones,
//! working calendars, occurrences, and weights.

use std::collections::{BTreeMap, BTreeSet};

use crate::Engine;
use crate::error::{Diagnostic, Diagnostics, Error, escape_pointer_token};
use crate::eval::resolve_schedule;
use crate::model::{EvalInput, Request};
use crate::time::{GridZone, Instant, TimeZoneDatabase, WorkingCalendar, ZoneSchedule};

/// Resolution artifacts gathered while validating a request's structure.
pub(super) struct StructureResolved<'a> {
    pub(super) participant_ids: BTreeSet<&'a str>,
    pub(super) schedules: Vec<Option<ZoneSchedule>>,
    pub(super) calendars: Option<BTreeMap<String, WorkingCalendar>>,
}

/// The structural checks: what can be wrong with a request's shape.
///
/// Returns the set of declared participant IDs, each participant's resolved
/// schedule (when valid), and the resolved working calendars (when every
/// calendar is valid) so later passes never re-scan or re-resolve them.
pub(super) fn check_structure<'a>(
    engine: &Engine,
    input: EvalInput<'a>,
    diagnostics: &mut Diagnostics,
) -> StructureResolved<'a> {
    let db = engine.time_zone_database();
    let participant_ids = check_participant_shapes(input, diagnostics);
    check_goal_shape(db, input, diagnostics);
    let schedules = check_participant_zones(db, input, diagnostics);
    let calendars = check_calendars(db, input, diagnostics);
    super::rules::check_rules(db, input, &participant_ids, diagnostics);
    check_occurrences(input, diagnostics);
    StructureResolved {
        participant_ids,
        schedules,
        calendars,
    }
}

/// One participant a weight names must be in the request: a weight for somebody
/// absent is a caller's mistake, not an assignment the engine can honour.
///
/// A weight is search-only, so this runs with the search shape and not with the
/// structure every confirmation also checks.
fn check_weights(request: &Request, diagnostics: &mut Diagnostics) {
    let participant_ids: BTreeSet<&str> = request
        .participants
        .iter()
        .map(|participant| participant.id.as_str())
        .collect();
    for id in request.weights.keys() {
        if !participant_ids.contains(id.as_str()) {
            diagnostics.errors.push(
                Diagnostic::new(
                    "participant_unknown",
                    format!("`weights` names participant `{id}`, which the request does not carry"),
                )
                .with_path(format!("/weights/{}", escape_pointer_token(id))),
            );
        }
    }
}

/// Participant IDs must be non-blank and unique, and every block that names an
/// event must name one. Returns the set of declared participant IDs.
fn check_participant_shapes<'a>(
    input: EvalInput<'a>,
    diagnostics: &mut Diagnostics,
) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::new();
    for (index, participant) in input.participants.iter().enumerate() {
        if participant.id.trim().is_empty() {
            diagnostics.errors.push(
                Diagnostic::new(
                    "participant_id_empty",
                    format!(
                        "participant {index} has an empty or whitespace-only ID, so no reason, \
                         weight or assignment could name it"
                    ),
                )
                .with_path(format!("/participants/{index}/id")),
            );
        }
        if !seen.insert(participant.id.as_str()) {
            diagnostics.errors.push(
                Diagnostic::new(
                    "participant_duplicate",
                    format!("participant ID `{}` appears more than once", participant.id),
                )
                .with_path(format!("/participants/{index}/id")),
            );
        }
        for (block_index, block) in participant.blocks().iter().enumerate() {
            if block
                .event_key
                .as_deref()
                .is_some_and(|key| key.trim().is_empty())
            {
                diagnostics.errors.push(
                    Diagnostic::new(
                        "event_key_empty",
                        format!(
                            "block {block_index} of participant `{}` has an empty or \
                             whitespace-only event key, which would merge unrelated events \
                             into one cap count",
                            participant.id
                        ),
                    )
                    .with_path(format!(
                        "/participants/{index}/calendar/{block_index}/event_key"
                    )),
                );
            }
        }
    }
    seen
}

/// The goal: one part and a resolvable event zone.
fn check_goal_shape(db: &TimeZoneDatabase, input: EvalInput<'_>, diagnostics: &mut Diagnostics) {
    match input.parts.len() {
        1 => {}
        count => diagnostics.errors.push(
            Diagnostic::new("part_count", Error::PartCount { parts: count }.to_string())
                .with_path("/goal/parts".to_owned()),
        ),
    }
    for (index, part) in input.parts.iter().enumerate() {
        if part.id.trim().is_empty() {
            diagnostics.errors.push(
                Diagnostic::new(
                    "part_id_empty",
                    format!(
                        "part {index} has an empty or whitespace-only ID, so no proposal event \
                         could name it"
                    ),
                )
                .with_path(format!("/goal/parts/{index}/id")),
            );
        }
        if part.duration.minutes() < 1 {
            diagnostics.errors.push(
                Diagnostic::new(
                    "part_duration_empty",
                    format!(
                        "part `{}` has no length, so it can never be booked",
                        part.id
                    ),
                )
                .with_path(format!("/goal/parts/{index}/duration")),
            );
        }
    }
    if let Err(err) = db.zone(input.zone.as_str()) {
        diagnostics.errors.push(
            Diagnostic::new(err.code(), format!("goal zone `{}`: {err}", input.zone))
                .with_path("/goal/zone".to_owned()),
        );
    }
}

/// The shape of the search a goal describes: one of a grid or candidate starts, a
/// grid zone that resolves, a display zone that resolves, and weights that name
/// participants the request carries.
///
/// A confirmation names the start it proposes and groups nothing by date, so none
/// of these decides anything for it and none of them has to be well formed.
pub(super) fn check_search_shape(
    engine: &Engine,
    request: &Request,
    diagnostics: &mut Diagnostics,
) {
    let db = engine.time_zone_database();
    if let Err(err) = db.zone(request.goal.display_zone.as_str()) {
        diagnostics.errors.push(
            Diagnostic::new(
                err.code(),
                format!("display zone `{}`: {err}", request.goal.display_zone),
            )
            .with_path("/goal/display_zone".to_owned()),
        );
    }
    check_weights(request, diagnostics);
    if request.goal.grid.is_some() && request.goal.candidates.is_some() {
        diagnostics.errors.push(
            Diagnostic::new(
                "grid_and_candidates",
                "a goal cannot have both a grid and candidate starts".to_owned(),
            )
            .with_path("/goal/candidates".to_owned()),
        );
    }
    if let Some(GridZone::Named(name)) = request
        .goal
        .grid
        .as_ref()
        .map(crate::time::Grid::zone_choice)
        && let Err(err) = db.zone(name.as_str())
    {
        diagnostics.errors.push(
            Diagnostic::new(err.code(), format!("grid zone: {err}"))
                .with_path("/goal/grid/zone".to_owned()),
        );
    }
}

/// The resume point `request.cursor` names, or `None` when the request carries
/// none.
///
/// A cursor is search-only: a confirmation names the start it proposes, so an
/// input that cannot be read resumes no search and decides nothing for it. An
/// unresolvable token is reported at the field that wrote it and evaluates as
/// `None`, which only keeps the rejected request from also reading as an
/// unpaginated one — a request carrying an error is never answered.
pub(super) fn check_cursor(request: &Request, diagnostics: &mut Diagnostics) -> Option<Instant> {
    let token = request.cursor.as_deref()?;
    match crate::cursor::decode(token) {
        Ok(from) => Some(from),
        Err(error) => {
            diagnostics.errors.push(
                Diagnostic::new("invalid_cursor", error.to_string())
                    .with_path("/cursor".to_owned()),
            );
            None
        }
    }
}

/// Each participant's home zone and zone periods, returning the resolved
/// schedules so later validation and evaluation stages never re-resolve them.
fn check_participant_zones(
    db: &TimeZoneDatabase,
    input: EvalInput<'_>,
    diagnostics: &mut Diagnostics,
) -> Vec<Option<ZoneSchedule>> {
    let mut schedules = Vec::with_capacity(input.participants.len());
    for (index, participant) in input.participants.iter().enumerate() {
        // The home zone and the periods are checked separately so one unknown
        // name is reported once, against the place it was written.
        match db.zone(participant.zone.as_str()) {
            Err(err) => {
                diagnostics.errors.push(
                    Diagnostic::new(
                        err.code(),
                        format!("participant `{}` zone: {err}", participant.id),
                    )
                    .with_path(format!("/participants/{index}/zone")),
                );
                schedules.push(None);
            }
            Ok(_) => match resolve_schedule(db, participant) {
                Ok(schedule) => schedules.push(Some(schedule)),
                Err(err) => {
                    diagnostics.errors.push(
                        Diagnostic::new(
                            err.code(),
                            format!("participant `{}` zone periods: {err}", participant.id),
                        )
                        .with_path(format!("/participants/{index}/zone_periods")),
                    );
                    schedules.push(None);
                }
            },
        }
    }
    schedules
}

/// The named working calendars: a resolvable zone and a working day to count.
///
/// Returns `Some(calendars)` when every calendar resolved cleanly, so the
/// horizon warnings and evaluation reuse the same `WorkingCalendar`s without
/// re-sorting holidays.
fn check_calendars(
    db: &TimeZoneDatabase,
    input: EvalInput<'_>,
    diagnostics: &mut Diagnostics,
) -> Option<BTreeMap<String, WorkingCalendar>> {
    let mut calendars = BTreeMap::new();
    let mut all_valid = true;
    for (name, calendar) in input.calendars {
        let key = escape_pointer_token(name);
        match db.zone(calendar.zone.as_str()) {
            Ok(zone) => {
                match WorkingCalendar::new(zone, calendar.working_days, calendar.holidays.clone()) {
                    Ok(resolved) => {
                        if all_valid {
                            calendars.insert(name.clone(), resolved);
                        }
                    }
                    Err(err) => {
                        all_valid = false;
                        diagnostics.errors.push(
                            Diagnostic::new(err.code(), format!("calendar `{name}`: {err}"))
                                .with_path(format!("/calendars/{key}/working_days")),
                        );
                    }
                }
            }
            Err(err) => {
                all_valid = false;
                diagnostics.errors.push(
                    Diagnostic::new(err.code(), format!("calendar `{name}` zone: {err}"))
                        .with_path(format!("/calendars/{key}/zone")),
                );
            }
        }
    }
    all_valid.then_some(calendars)
}

/// Occurrences must name at least one participant, their keys must be real, and
/// their keys are unique: two occurrences with one key would be two different
/// spans for the same event.
fn check_occurrences(input: EvalInput<'_>, diagnostics: &mut Diagnostics) {
    let mut seen = BTreeSet::new();
    for (index, occurrence) in input.occurrences.iter().enumerate() {
        let key = occurrence.event_key.trim();
        if key.is_empty() {
            diagnostics.errors.push(
                Diagnostic::new(
                    "event_key_empty",
                    format!(
                        "occurrence {index} has an empty or whitespace-only event key, which \
                         would merge unrelated events into one cap count"
                    ),
                )
                .with_path(format!("/occurrences/{index}/event_key")),
            );
        } else if !seen.insert(occurrence.event_key.as_str()) {
            diagnostics.errors.push(
                Diagnostic::new(
                    "occurrence_key_duplicate",
                    format!(
                        "occurrence event key `{}` appears more than once, so the event would have \
                         two spans",
                        occurrence.event_key
                    ),
                )
                .with_path(format!("/occurrences/{index}/event_key")),
            );
        }
        if occurrence.participants.is_empty() {
            diagnostics.errors.push(
                Diagnostic::new(
                    "occurrence_without_participants",
                    format!(
                        "occurrence `{}` names no participants",
                        occurrence.event_key
                    ),
                )
                .with_path(format!("/occurrences/{index}/participants")),
            );
        }
    }
}
