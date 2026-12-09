use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;
use validator::Validate;

use crate::{EventStatus, EventSubtype, HomeOrAway, SportType};

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct Event {
    pub id: Uuid,
    pub club_id: Uuid,
    /// The visiting club, when the fixture is against another Fishers club.
    /// Known at scheduling time so both sides can be asked who is available.
    pub opponent_club_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub sport: SportType,
    pub event_subtype: EventSubtype,
    pub title: String,
    pub venue_id: Option<Uuid>,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub recurrence_rule: Option<String>,
    pub recurrence_parent_id: Option<Uuid>,
    pub capacity: Option<i32>,
    pub fee_amount_cents: Option<i32>,
    pub fee_currency: String,
    /// A ticketed club event — a dinner, a quiz, presentation night. Distinct
    /// from `fee_amount_cents`, which is what a *player* owes for a fixture.
    pub ticket_price_cents: Option<i32>,
    pub ticket_capacity: Option<i32>,
    /// How many guests one member may bring to a ticketed event.
    pub guests_allowed: i32,
    /// Off, and a ticket is for members of the hosting club only. On, anyone
    /// signed in to Fishers may buy one — which is what a tournament, a finals
    /// day or a fundraiser needs, and what a members' AGM must never be.
    pub tickets_public: bool,
    pub status: EventStatus,
    /// "Called off — ground unplayable after Friday's rain."
    pub status_note: Option<String>,
    /// Set when a postponed fixture gets a new date.
    pub rescheduled_to: Option<DateTime<Utc>>,
    /// Cricket nets extras (lanes, machine, kit) or other sport metadata.
    pub metadata: Value,
    pub created_by: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize, sqlx::FromRow)]
pub struct MatchResult {
    pub event_id: Uuid,
    pub format: Option<String>,
    pub opposition: Option<String>,
    pub home_or_away: Option<HomeOrAway>,
    pub scorecard_json: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct CreateEventRequest {
    pub club_id: Uuid,
    /// Who it is against, when they are a Fishers club — their members get
    /// asked about their availability too.
    pub opponent_club_id: Option<Uuid>,
    pub team_id: Option<Uuid>,
    pub sport: SportType,
    pub event_subtype: EventSubtype,
    #[validate(length(min = 1, max = 200))]
    pub title: String,
    pub venue_id: Option<Uuid>,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    /// iCal RRULE fragment, e.g. `FREQ=WEEKLY;BYDAY=WE`
    pub recurrence_rule: Option<String>,
    pub capacity: Option<i32>,
    pub fee_amount_cents: Option<i32>,
    pub fee_currency: Option<String>,
    /// Set to sell tickets for this one — a dinner, a quiz, a presentation
    /// night. Separate from `fee_amount_cents`, which is what a player owes
    /// for a fixture they were picked for.
    pub ticket_price_cents: Option<i32>,
    pub ticket_capacity: Option<i32>,
    /// How many guests one member may bring. Defaults to none.
    pub guests_allowed: Option<i32>,
    /// Sell to anyone signed in, not only members. Defaults to members only.
    pub tickets_public: Option<bool>,
    pub metadata: Option<Value>,
    /// What it costs, to be shared by whoever comes: `split_total` (a total
    /// divided between them) or `per_player` (the same from each). Optional;
    /// apps that only know `fee_amount_cents` get a `per_player` cost from it.
    pub cost_mode: Option<String>,
    pub cost_amount_cents: Option<i64>,
    pub cost_note: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Validate)]
pub struct UpdateEventRequest {
    pub title: Option<String>,
    /// Absent leaves the ground; `null` takes it off — "not decided yet".
    #[serde(default, deserialize_with = "crate::double_option")]
    pub venue_id: Option<Option<Uuid>>,
    pub start_at: Option<DateTime<Utc>>,
    pub end_at: Option<DateTime<Utc>>,
    pub capacity: Option<i32>,
    pub fee_amount_cents: Option<i32>,
    pub ticket_price_cents: Option<i32>,
    /// Absent leaves the cap; `null` takes it off, which is how the editor
    /// says "no limit" — a blank box.
    #[serde(default, deserialize_with = "crate::double_option")]
    pub ticket_capacity: Option<Option<i32>>,
    pub guests_allowed: Option<i32>,
    pub tickets_public: Option<bool>,
    pub status: Option<EventStatus>,
    pub metadata: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetsMetadata {
    pub facility_type: Option<String>,
    pub lane_count: Option<i32>,
    pub max_players_per_lane: Option<i32>,
    pub bowling_machine: Option<bool>,
    pub kit_needed: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchMetadata {
    pub format: Option<String>,
    pub opposition: Option<String>,
    pub home_or_away: Option<HomeOrAway>,
    pub toss_at: Option<DateTime<Utc>>,
    pub umpires: Option<Vec<String>>,
    pub scorers: Option<Vec<String>>,
}
