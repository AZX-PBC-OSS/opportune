//! Confirming one proposed booking: what is being booked, the proposal itself,
//! and the request data confirmation depends on.
//!
//! A confirmation carries no search-only fields. There is no search window, grid,
//! candidate list, display zone, weight map, offer limit, explanation or cursor,
//! because none of them decides anything about a booking whose start the caller
//! names. [`SlotCheckRequest`] is therefore the whole input to
//! [`Engine::check_slot`](crate::Engine::check_slot), and
//! [`Request::to_slot_check`] projects a search request down to it when a caller
//! already holds one.

use std::collections::BTreeMap;

use crate::model::{
    CalendarSpec, Goal, Occurrence, Part, Participant, Proposal, Request, Requirement, Rule,
};
use crate::time::{Duration, Instant, ZoneName};

/// What is being booked at confirmation time: its parts and its event zone.
///
/// It carries the fields confirmation reads and none of the fields only a search
/// does: [`Goal::search_window`], [`Goal::grid`], [`Goal::candidates`] and
/// [`Goal::display_zone`] have no confirmation equivalent.
///
/// ```
/// use opportune::model::{Requirement, SlotCheckGoal, Term};
/// use opportune::time::{Duration, ZoneName};
///
/// let goal = SlotCheckGoal::single(
///     ZoneName::new("UTC").unwrap(),
///     Duration::from_minutes(30),
///     Requirement::new(vec![Term::person("ana")]),
/// );
/// assert_eq!(goal.parts[0].id, "main");
/// assert_eq!(goal.part().map(|part| part.id.as_str()), Some("main"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotCheckGoal {
    /// What is being booked. Version 1 requires exactly one part.
    pub parts: Vec<Part>,
    /// The event zone: what rules that say `zone: event` are read in.
    pub zone: ZoneName,
}

impl SlotCheckGoal {
    /// A confirmation goal over `parts` in `zone`.
    #[must_use]
    pub fn new(zone: ZoneName, parts: Vec<Part>) -> Self {
        Self { parts, zone }
    }

    /// A goal with one part, the shortcut for the common single-meeting case.
    ///
    /// It builds exactly what [`SlotCheckGoal::new`] with one [`Part::new`]
    /// builds.
    #[must_use]
    pub fn single(zone: ZoneName, duration: Duration, requirement: Requirement) -> Self {
        Self::new(zone, vec![Part::new(duration, requirement)])
    }

    /// A goal in `zone` with `part` as its only part, keeping the part's own ID,
    /// tags and travel.
    #[must_use]
    pub fn single_part(zone: ZoneName, part: Part) -> Self {
        Self::new(zone, vec![part])
    }

    /// The goal's only part, which version 1 requires.
    #[must_use]
    pub fn part(&self) -> Option<&Part> {
        match self.parts.as_slice() {
            [only] => Some(only),
            _ => None,
        }
    }
}

/// One booking proposed for confirmation: the current instant, what is being
/// booked, the proposal, and the request data the check depends on.
///
/// It holds no search-only field, so a confirmation cannot carry a search window,
/// grid, candidate list, display zone, weights, offer limit, explanation or
/// cursor for the engine to ignore.
///
/// ```
/// # #[cfg(feature = "bundled-tzdb")] {
/// use opportune::Engine;
/// use opportune::model::{
///     Participant, Proposal, Requirement, SlotCheckGoal, SlotCheckRequest, Term,
/// };
/// use opportune::time::{Duration, Instant, ZoneName};
///
/// let engine = Engine::builder().build().unwrap();
/// let zone = ZoneName::new("UTC").unwrap();
/// let goal = SlotCheckGoal::single(
///     zone.clone(),
///     Duration::from_minutes(30),
///     Requirement::new(vec![Term::person("ana")]),
/// );
/// let request = SlotCheckRequest::new(
///     Instant::MIN,
///     goal,
///     Proposal::single("main", Instant::MIN, vec![vec!["ana".to_owned()]]),
/// )
/// .with_participants(vec![Participant::new("ana", zone).with_calendar(Vec::new())]);
///
/// assert!(engine.check_slot(&request).unwrap().valid);
/// # }
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotCheckRequest {
    /// The current instant, rounded up to the next minute.
    pub now: Instant,
    /// What is being booked.
    pub goal: SlotCheckGoal,
    /// The booking proposed for confirmation.
    pub proposal: Proposal,
    /// Everyone the request knows about.
    pub participants: Vec<Participant>,
    /// The final rule list, combined by the engine's fixed semantics.
    pub rules: Vec<Rule>,
    /// The caller's bookings and sessions, and any other events it can identify.
    pub occurrences: Vec<Occurrence>,
    /// The caller's event keys for the events it is moving, which the engine
    /// ignores wherever an existing event would otherwise block time, trigger
    /// `rest` activity or count toward a cap. Empty by default, so naming none
    /// changes nothing.
    pub exclude_event_keys: Vec<String>,
    /// Named working calendars, by name.
    pub calendars: BTreeMap<String, CalendarSpec>,
}

impl SlotCheckRequest {
    /// A confirmation with no participants, rules or occurrences.
    #[must_use]
    pub fn new(now: Instant, goal: SlotCheckGoal, proposal: Proposal) -> Self {
        Self {
            now,
            goal,
            proposal,
            participants: Vec::new(),
            rules: Vec::new(),
            occurrences: Vec::new(),
            exclude_event_keys: Vec::new(),
            calendars: BTreeMap::new(),
        }
    }

    /// The confirmation with `participants` replacing the list it carries.
    #[must_use]
    pub fn with_participants(mut self, participants: Vec<Participant>) -> Self {
        self.participants = participants;
        self
    }

    /// The confirmation with `rules` replacing the final rule list it carries.
    #[must_use]
    pub fn with_rules(mut self, rules: Vec<Rule>) -> Self {
        self.rules = rules;
        self
    }

    /// The confirmation with `occurrences` replacing the ones it carries.
    #[must_use]
    pub fn with_occurrences(mut self, occurrences: Vec<Occurrence>) -> Self {
        self.occurrences = occurrences;
        self
    }

    /// The confirmation with `keys` replacing the event keys it excludes.
    #[must_use]
    pub fn with_exclude_event_keys(mut self, keys: Vec<String>) -> Self {
        self.exclude_event_keys = keys;
        self
    }

    /// The confirmation excluding one more event key: the event being rescheduled.
    #[must_use]
    pub fn exclude_event_key(mut self, key: impl Into<String>) -> Self {
        self.exclude_event_keys.push(key.into());
        self
    }

    /// The confirmation with `calendars` replacing the working calendars it
    /// carries.
    #[must_use]
    pub fn with_calendars(mut self, calendars: BTreeMap<String, CalendarSpec>) -> Self {
        self.calendars = calendars;
        self
    }

    /// The shared fields confirmation and evaluation read, borrowed from this
    /// request.
    pub(crate) fn eval_input(&self) -> super::EvalInput<'_> {
        super::EvalInput {
            now: self.now,
            parts: &self.goal.parts,
            zone: &self.goal.zone,
            participants: &self.participants,
            rules: &self.rules,
            occurrences: &self.occurrences,
            exclude_event_keys: &self.exclude_event_keys,
            calendars: &self.calendars,
        }
    }
}

impl Goal {
    /// The confirmation goal this search goal describes, dropping the fields only
    /// a search reads: the search window, the grid, the candidate starts and the
    /// display zone.
    #[must_use]
    pub fn to_slot_check(&self) -> SlotCheckGoal {
        SlotCheckGoal::new(self.zone.clone(), self.parts.clone())
    }
}

impl Request {
    /// This search request as a confirmation of `proposal`: the shared
    /// confirmation fields are copied, and every search-only field is dropped.
    ///
    /// A caller that already holds a search [`Request`] uses this to confirm one
    /// of its offers without the search-only fields reaching the confirmation,
    /// including a search field the engine would reject in a search.
    ///
    /// ```
    /// use opportune::model::{Goal, Proposal, Request, Span};
    /// use opportune::time::{Instant, ZoneName};
    ///
    /// let goal = Goal::new(
    ///     ZoneName::new("UTC").unwrap(),
    ///     Span::new(Instant::MIN, Instant::MAX).unwrap(),
    ///     Vec::new(),
    /// );
    /// let mut request = Request::new(Instant::MIN, goal).with_limit(5).with_explain(10);
    /// request.goal.display_zone = ZoneName::new("Europe/London").unwrap();
    ///
    /// let check = request.to_slot_check(Proposal::single("main", Instant::MAX, Vec::new()));
    /// assert_eq!(check.goal.zone, request.goal.zone);
    /// assert_eq!(check.proposal.events.len(), 1);
    /// ```
    #[must_use]
    pub fn to_slot_check(&self, proposal: Proposal) -> SlotCheckRequest {
        SlotCheckRequest {
            now: self.now,
            goal: self.goal.to_slot_check(),
            proposal,
            participants: self.participants.clone(),
            rules: self.rules.clone(),
            occurrences: self.occurrences.clone(),
            exclude_event_keys: self.exclude_event_keys.clone(),
            calendars: self.calendars.clone(),
        }
    }
}
