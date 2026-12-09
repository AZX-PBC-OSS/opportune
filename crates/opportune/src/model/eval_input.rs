//! The fields confirmation and evaluation share, borrowed once from whichever
//! request carries them.
//!
//! A search [`Request`](crate::model::Request) and a
//! [`SlotCheckRequest`](crate::model::SlotCheckRequest) hold the same working
//! data beside their own shapes: the instant the caller is asking from, what is
//! being booked, who is involved, the rules, the occurrences, the event keys it
//! excludes and the working calendars. [`EvalInput`] borrows exactly those eight
//! fields, so shared validation and evaluation read one view rather than being
//! written twice or reached through a synthetic request carrying placeholder
//! search fields.

use std::collections::BTreeMap;

use crate::model::{CalendarSpec, Occurrence, Part, Participant, Rule};
use crate::time::{Instant, ZoneName};

/// The shared request fields, borrowed from the request they belong to.
#[derive(Clone, Copy)]
pub(crate) struct EvalInput<'a> {
    /// The current instant, rounded up to the next minute.
    pub(crate) now: Instant,
    /// What is being booked.
    pub(crate) parts: &'a [Part],
    /// The event zone: what rules that say `zone: event` are read in.
    pub(crate) zone: &'a ZoneName,
    /// Everyone the request knows about.
    pub(crate) participants: &'a [Participant],
    /// The final rule list.
    pub(crate) rules: &'a [Rule],
    /// The caller's bookings, sessions and identifiable other events.
    pub(crate) occurrences: &'a [Occurrence],
    /// The caller's event keys for the events it is moving.
    pub(crate) exclude_event_keys: &'a [String],
    /// Named working calendars, by name.
    pub(crate) calendars: &'a BTreeMap<String, CalendarSpec>,
}

impl<'a> EvalInput<'a> {
    /// The request's only part, which version 1 requires.
    pub(crate) fn part(&self) -> Option<&'a Part> {
        match self.parts {
            [only] => Some(only),
            _ => None,
        }
    }
}
