//! Conversions for participants, zone periods, blocks, occurrences and calendars.

use std::collections::BTreeMap;

use opportune::model::{
    Block, BlockStatus, CalendarSpec, Occurrence, Participant, ParticipantKind, ZonePeriod,
};
use opportune::tags::Role;
use opportune::time::{Duration, Weekdays};

use crate::error::{JsonError, join_index, join_pointer};
use crate::primitives::{
    InstantRounding, format_duration, parse_date, parse_duration, parse_instant, parse_working_days,
};
use crate::wire::{
    WireBlock, WireBlockStatus, WireCalendarSpec, WireOccurrence, WireParticipant,
    WireParticipantKind, WireRole, WireSpan, WireZonePeriod,
};

use super::selector::kind_of;
use super::{span, tag_names, tags, zone};

// ---------------------------------------------------------------------------
// Wire to domain
// ---------------------------------------------------------------------------

/// The participants a wire document describes.
pub(super) fn participants(
    wire: &[WireParticipant],
    path: &str,
) -> Result<Vec<Participant>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, participant)| participant_of(participant, &join_index(path, index)))
        .collect()
}

/// One participant.
fn participant_of(wire: &WireParticipant, path: &str) -> Result<Participant, JsonError> {
    let mut participant = Participant::new(
        wire.id.clone(),
        zone(&wire.zone, &join_pointer(path, "zone"))?,
    );
    participant.kind = wire.kind.map_or(ParticipantKind::Person, kind_of);
    participant.role = match wire.role {
        Some(WireRole::Attendee) => Role::Attendee,
        Some(WireRole::Host) | None => Role::Host,
    };
    participant.tags = tags(&wire.tags, &join_pointer(path, "tags"))?;
    participant.zone_periods =
        zone_periods(&wire.zone_periods, &join_pointer(path, "zone_periods"))?;
    participant.calendar = wire
        .calendar
        .as_ref()
        .map(|blocks| {
            let blocks_path = join_pointer(path, "calendar");
            blocks
                .iter()
                .enumerate()
                .map(|(index, block)| block_of(block, &join_index(&blocks_path, index)))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    Ok(participant)
}

/// The zone periods a wire document describes.
fn zone_periods(wire: &[WireZonePeriod], path: &str) -> Result<Vec<ZonePeriod>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, period)| {
            let period_path = join_index(path, index);
            ZonePeriod::new(
                zone(&period.zone, &join_pointer(&period_path, "zone"))?,
                parse_instant(
                    &period.from,
                    InstantRounding::Exact,
                    &join_pointer(&period_path, "from"),
                )?,
                parse_instant(
                    &period.until,
                    InstantRounding::Exact,
                    &join_pointer(&period_path, "until"),
                )?,
            )
            .map_err(|err| JsonError::from_domain(err, &period_path))
        })
        .collect()
}

/// One block.
fn block_of(wire: &WireBlock, path: &str) -> Result<Block, JsonError> {
    let mut block = Block::new(span(
        &wire.span,
        InstantRounding::Floor,
        InstantRounding::Ceil,
        &join_pointer(path, "span"),
    )?);
    block.status = block_status(wire.status.as_str());
    block.all_day = wire.all_day;
    block.tags = tags(&wire.tags, &join_pointer(path, "tags"))?;
    if let Some(key) = wire.event_key.clone() {
        block = block
            .with_event_key(key)
            .map_err(|err| JsonError::from_domain(err, &join_pointer(path, "event_key")))?;
    }
    block.travel_before = travel_duration(
        wire.travel_before.as_deref(),
        &join_pointer(path, "travel_before"),
    )?;
    block.travel_after = travel_duration(
        wire.travel_after.as_deref(),
        &join_pointer(path, "travel_after"),
    )?;
    Ok(block)
}

/// The status a block string names: `free`, `tentative`, or `busy`, with any
/// unrecognized provider status defaulting fail-closed to `busy`. A
/// status-policy entry's status is a closed set instead — see
/// [`WireStatus`](crate::wire::WireStatus).
fn block_status(wire: &str) -> BlockStatus {
    match wire {
        "free" => BlockStatus::Free,
        "tentative" => BlockStatus::Tentative,
        _ => BlockStatus::Busy,
    }
}

/// The travel a block carries, which is none when the field is absent.
fn travel_duration(wire: Option<&str>, path: &str) -> Result<Duration, JsonError> {
    match wire {
        Some(duration) => parse_duration(duration, path),
        None => Ok(Duration::ZERO),
    }
}

/// The occurrences a wire document describes.
pub(super) fn occurrences(
    wire: &[WireOccurrence],
    path: &str,
) -> Result<Vec<Occurrence>, JsonError> {
    wire.iter()
        .enumerate()
        .map(|(index, occurrence)| occurrence_of(occurrence, &join_index(path, index)))
        .collect()
}

/// One occurrence.
fn occurrence_of(wire: &WireOccurrence, path: &str) -> Result<Occurrence, JsonError> {
    let mut occurrence = Occurrence::new(
        wire.event_key.clone(),
        span(
            &wire.span,
            InstantRounding::Exact,
            InstantRounding::Exact,
            &join_pointer(path, "span"),
        )?,
        wire.participants.clone(),
    )
    .map_err(|err| {
        // A key failure is about the key's own field; a requirement with no
        // participants is about the list.
        let at = if err.code() == "event_key_empty" {
            join_pointer(path, "event_key")
        } else {
            join_pointer(path, "participants")
        };
        JsonError::from_domain(err, &at)
    })?;
    occurrence.tags = tags(&wire.tags, &join_pointer(path, "tags"))?;
    Ok(occurrence)
}

/// The working calendars a wire document describes.
pub(super) fn calendars(
    wire: &BTreeMap<String, WireCalendarSpec>,
    path: &str,
) -> Result<BTreeMap<String, CalendarSpec>, JsonError> {
    wire.iter()
        .map(|(name, calendar)| {
            Ok((
                name.clone(),
                calendar_of(calendar, &join_pointer(path, name))?,
            ))
        })
        .collect()
}

/// One working calendar.
pub(crate) fn calendar_of(wire: &WireCalendarSpec, path: &str) -> Result<CalendarSpec, JsonError> {
    Ok(CalendarSpec {
        zone: zone(&wire.zone, &join_pointer(path, "zone"))?,
        working_days: match &wire.working_days {
            Some(days) => parse_working_days(days, &join_pointer(path, "working_days"))?,
            None => Weekdays::NONE,
        },
        holidays: wire
            .holidays
            .iter()
            .enumerate()
            .map(|(index, holiday)| {
                parse_date(holiday, &join_index(&join_pointer(path, "holidays"), index))
            })
            .collect::<Result<Vec<_>, _>>()?,
    })
}

// ---------------------------------------------------------------------------
// Wire to domain as public conversions
// ---------------------------------------------------------------------------

impl TryFrom<&WireCalendarSpec> for CalendarSpec {
    type Error = JsonError;

    fn try_from(wire: &WireCalendarSpec) -> Result<Self, Self::Error> {
        calendar_of(wire, "")
    }
}

impl TryFrom<WireCalendarSpec> for CalendarSpec {
    type Error = JsonError;

    fn try_from(wire: WireCalendarSpec) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireParticipant> for Participant {
    type Error = JsonError;

    fn try_from(wire: &WireParticipant) -> Result<Self, Self::Error> {
        participant_of(wire, "")
    }
}

impl TryFrom<WireParticipant> for Participant {
    type Error = JsonError;

    fn try_from(wire: WireParticipant) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireBlock> for Block {
    type Error = JsonError;

    fn try_from(wire: &WireBlock) -> Result<Self, Self::Error> {
        block_of(wire, "")
    }
}

impl TryFrom<WireBlock> for Block {
    type Error = JsonError;

    fn try_from(wire: WireBlock) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

impl TryFrom<&WireOccurrence> for Occurrence {
    type Error = JsonError;

    fn try_from(wire: &WireOccurrence) -> Result<Self, Self::Error> {
        occurrence_of(wire, "")
    }
}

impl TryFrom<WireOccurrence> for Occurrence {
    type Error = JsonError;

    fn try_from(wire: WireOccurrence) -> Result<Self, Self::Error> {
        Self::try_from(&wire)
    }
}

// ---------------------------------------------------------------------------
// Domain to wire
// ---------------------------------------------------------------------------

impl From<&Participant> for WireParticipant {
    fn from(participant: &Participant) -> Self {
        Self {
            id: participant.id.clone(),
            kind: Some(match participant.kind {
                ParticipantKind::Person => WireParticipantKind::Person,
                ParticipantKind::Resource => WireParticipantKind::Resource,
            }),
            role: Some(match participant.role {
                Role::Host => WireRole::Host,
                Role::Attendee => WireRole::Attendee,
            }),
            tags: tag_names(&participant.tags),
            zone: participant.zone.to_string(),
            zone_periods: participant
                .zone_periods
                .iter()
                .map(WireZonePeriod::from)
                .collect(),
            calendar: participant
                .calendar
                .as_ref()
                .map(|blocks| blocks.iter().map(WireBlock::from).collect()),
        }
    }
}

impl From<&ZonePeriod> for WireZonePeriod {
    fn from(period: &ZonePeriod) -> Self {
        Self {
            zone: period.zone().to_string(),
            from: period.from().to_string(),
            until: period.until().to_string(),
        }
    }
}

impl From<&Block> for WireBlock {
    fn from(block: &Block) -> Self {
        Self {
            span: WireSpan::from(&block.span),
            status: WireBlockStatus::from(block.status.as_str()),
            all_day: block.all_day,
            tags: tag_names(&block.tags),
            event_key: block.event_key.clone(),
            travel_before: (block.travel_before != Duration::ZERO)
                .then(|| format_duration(block.travel_before)),
            travel_after: (block.travel_after != Duration::ZERO)
                .then(|| format_duration(block.travel_after)),
        }
    }
}

impl From<&Occurrence> for WireOccurrence {
    fn from(occurrence: &Occurrence) -> Self {
        Self {
            event_key: occurrence.event_key.clone(),
            span: WireSpan::from(&occurrence.span),
            tags: tag_names(&occurrence.tags),
            participants: occurrence.participants.clone(),
        }
    }
}

impl From<&CalendarSpec> for WireCalendarSpec {
    fn from(calendar: &CalendarSpec) -> Self {
        Self {
            zone: calendar.zone.to_string(),
            working_days: (!calendar.working_days.is_empty())
                .then(|| weekday_names(calendar.working_days)),
            holidays: calendar.holidays.iter().map(ToString::to_string).collect(),
        }
    }
}

/// The wire names of a set of weekdays, in Monday-first order.
fn weekday_names(days: Weekdays) -> String {
    let names: Vec<String> = days.iter().map(|day| day.to_string()).collect();
    names.join(",")
}
