use axum::extract::{Path, Query, State};
use axum::routing::{get, post};
use axum::http::StatusCode;
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use fishers_db::repos::club_payments as payments_repo;
use fishers_db::repos::clubs as clubs_repo;
use fishers_db::repos::events as events_repo;
use fishers_db::repos::events::EventSort;
use fishers_db::repos::invites as invites_repo;
use fishers_domain::money::CostMode;
use fishers_domain::{
    AttendeeSummary, CreateEventRequest, Event, EventInvite, EventStatus, EventSubtype, Permission,
    RsvpRequest, UpdateEventRequest,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use validator::Validate;

use crate::auth::AuthUser;
use crate::error::{ApiError, ApiResult};
use crate::rbac::{
    can_edit_fixture, require_captain_or_secretary, require_club_member, require_event_permission,
    require_fixture_editor, require_permission,
};
use crate::state::AppState;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/events", get(list_events).post(create_event))
        .route("/events/mine", get(my_fixtures))
        .route("/events/mine/clubs", get(my_fixture_clubs))
        .route("/events/{id}", get(get_event).patch(update_event).delete(delete_event))
        .route("/events/{id}/rsvp", post(rsvp))
        .route("/events/{id}/attendees", get(attendees))
        .route("/events/{id}/invite", post(invite_user))
}

#[derive(Debug, Deserialize)]
pub struct EventQuery {
    pub club_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// When true, filter cricket nets + match subtypes (season view).
    pub cricket_season: Option<bool>,
    pub sport: Option<String>,
    pub subtype: Option<String>,
    pub status: Option<String>,
    /// Free text against the fixture title.
    pub q: Option<String>,
    /// `start_at` (default), `title` or `created_at`.
    pub sort: Option<EventSort>,
    /// `asc` (default) or `desc`.
    pub order: Option<String>,
    /// 1-based.
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

async fn create_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Json(body): Json<CreateEventRequest>,
) -> ApiResult<Json<Event>> {
    body.validate()?;
    if body.end_at <= body.start_at {
        return Err(ApiError::bad_request("end_at must be after start_at"));
    }
    require_permission(
        &state,
        body.club_id,
        auth.user_id,
        body.team_id,
        Permission::ManageEvents,
    )
    .await?;
    // Scheduling against another club needs their permission in the sense
    // that it puts the fixture in their diary and asks their players — so it
    // has to be a real club, not an id somebody guessed.
    if let Some(opponent) = body.opponent_club_id {
        if opponent == body.club_id {
            return Err(ApiError::bad_request("a club cannot play itself"));
        }
        if clubs_repo::get_club(&state.pool, opponent).await?.is_none() {
            return Err(ApiError::not_found("that opposition club does not exist"));
        }
    }

    let cost = requested_cost(&body)?;
    let event = events_repo::create_event(&state.pool, auth.user_id, &body).await?;
    if let Some((mode, amount, note)) = cost {
        // Checked above, so only the database can fail here — and the event
        // already exists, so failing the request would invite a duplicate on
        // retry. The cost can be set again from the event.
        let saved = async {
            let mut tx = state.pool.begin().await?;
            payments_repo::upsert_cost(&mut tx, event.id, event.club_id, mode, amount, &event.fee_currency, note.as_deref(), Some(auth.user_id)).await?;
            tx.commit().await
        }
        .await;
        if let Err(error) = saved {
            tracing::error!(%error, event_id = %event.id, "could not save the event's cost");
        }
    }
    // Re-read: saving a cost keeps `fee_amount_cents` in step.
    let event = events_repo::get_event(&state.pool, event.id).await?.unwrap_or(event);
    ask_who_is_available(&state, &event, auth.user_id).await;
    Ok(Json(event))
}

/// The cost a new event was created with, checked before anything is saved.
/// An app that only knows the old per-player fee gets a `per_player` cost.
fn requested_cost(body: &CreateEventRequest) -> ApiResult<Option<(CostMode, i64, Option<String>)>> {
    use fishers_domain::money::{MAX_BILL_CENTS, MAX_SHARE_CENTS};
    let note = body.cost_note.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(str::to_string);
    if note.as_deref().is_some_and(|n| n.chars().count() > 200) {
        return Err(ApiError::bad_request("Keep the cost note to 200 characters"));
    }
    let (mode, amount) = match (body.cost_mode.as_deref(), body.cost_amount_cents) {
        (Some(mode), Some(amount)) => (
            CostMode::parse(mode).ok_or_else(|| ApiError::bad_request("cost_mode is split_total or per_player"))?,
            amount,
        ),
        (None, None) => match body.fee_amount_cents {
            Some(fee) if fee > 0 => (CostMode::PerPlayer, i64::from(fee)),
            _ => return Ok(None),
        },
        _ => return Err(ApiError::bad_request("Send cost_mode and cost_amount_cents together")),
    };
    let cap = if mode == CostMode::PerPlayer { MAX_SHARE_CENTS } else { MAX_BILL_CENTS };
    if amount <= 0 || amount > cap {
        let currency = body.fee_currency.as_deref().unwrap_or("GBP");
        return Err(ApiError::bad_request(format!(
            "The cost has to be more than zero and at most {} a head or {} in total",
            fishers_domain::money::fmt_money(MAX_SHARE_CENTS, currency),
            fishers_domain::money::fmt_money(MAX_BILL_CENTS, currency)
        ))
        .with_code("amount_limit"));
    }
    Ok(Some((mode, amount, note)))
}

/// Put the fixture in front of everyone who might play in it.
///
/// A fixture nobody is told about is a diary entry. Every active member of
/// each side gets an invite row — which is what the selection board reads —
/// and a notification asking whether they can play. Without this a captain
/// picks a side from people who were never asked.
async fn ask_who_is_available(state: &AppState, event: &Event, scheduler: Uuid) {
    let when = event.start_at.format("%a %-d %b, %H:%M");
    let body = if is_practice(event.event_subtype) {
        format!("{when}. Are you coming?")
    } else {
        format!("{when}. Can you play?")
    };
    // A weekly series of nets is scheduled in one go, one event per week.
    // Everyone is still asked about every week — the invite is what puts it
    // in their diary — but only the first week notifies: eight "can you
    // make nets?" pings in a row reads as spam, and the diary carries the rest.
    let quiet = series_index(&event.metadata) > 0;

    for club in [Some(event.club_id), event.opponent_club_id]
        .into_iter()
        .flatten()
    {
        for member in clubs_repo::list_members(&state.pool, club)
            .await
            .unwrap_or_default()
        {
            // The invite is what makes them a candidate for selection; the
            // notification is what makes them aware of it.
            if let Err(error) =
                invites_repo::invite_to_event(&state.pool, event.id, member.user_id, scheduler)
                    .await
            {
                tracing::warn!(%error, "could not invite a member to the fixture");
                continue;
            }
            if member.user_id == scheduler || quiet {
                continue; // they just made it, or the series' first week told them
            }
            state
                .notify(
                    member.user_id,
                    "fixture_scheduled",
                    &event.title,
                    &body,
                    serde_json::json!({
                        "event_id": event.id,
                        "title": event.title,
                        "start_at": event.start_at,
                    }),
                )
                .await;
        }
    }
}

async fn list_events(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<EventQuery>,
) -> ApiResult<Json<events_repo::Page<Event>>> {
    if let Some(club_id) = q.club_id {
        require_club_member(&state, club_id, auth.user_id).await?;
    }

    let order = q.order.as_deref().unwrap_or("asc");
    if !matches!(order, "asc" | "desc") {
        return Err(ApiError::bad_request("order must be asc or desc"));
    }
    if let Some(page) = q.page {
        if page < 1 {
            return Err(ApiError::bad_request("page starts at 1"));
        }
    }
    if let Some(per_page) = q.per_page {
        if !(1..=200).contains(&per_page) {
            return Err(ApiError::bad_request("per_page must be between 1 and 200"));
        }
    }
    // A one-letter search matches most of the table and costs a scan for
    // nothing useful; the club search has the same floor.
    let search = q
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if search.as_deref().is_some_and(|s| s.chars().count() < 2) {
        return Err(ApiError::bad_request("give at least two letters to search on"));
    }

    let filter = events_repo::EventFilter {
        club_id: q.club_id,
        from: q.from,
        to: q.to,
        cricket_season: q.cricket_season.unwrap_or(false),
        sport: q.sport.clone(),
        subtype: q.subtype.clone(),
        status: q.status.clone(),
        search,
        sort: q.sort.unwrap_or_default(),
        descending: order == "desc",
        page: q.page.unwrap_or(1),
        per_page: q.per_page.unwrap_or(20),
    };
    Ok(Json(
        events_repo::list_events(&state.pool, auth.user_id, &filter).await?,
    ))
}

#[derive(Debug, Deserialize)]
struct MineQuery {
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

/// Your fixtures in a window, each with your answer — the calendar's month,
/// or the fixtures list's next few weeks.
#[derive(Debug, Deserialize)]
struct MineClubsQuery {
    /// Part of a club's name. Empty means the first page of all of them.
    q: Option<String>,
    limit: Option<i64>,
}

#[derive(Serialize)]
struct ClubRef {
    id: Uuid,
    name: String,
}

/// The clubs to offer in the fixtures filter. Answered by the database so the
/// screen never has to hold every fixture to know what to put in the list.
async fn my_fixture_clubs(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<MineClubsQuery>,
) -> ApiResult<Json<Vec<ClubRef>>> {
    let term = q.q.unwrap_or_default();
    let found = events_repo::my_fixture_clubs(
        &state.pool,
        auth.user_id,
        term.trim(),
        q.limit.unwrap_or(20),
    )
    .await?;
    Ok(Json(
        found.into_iter().map(|(id, name)| ClubRef { id, name }).collect(),
    ))
}

async fn my_fixtures(
    State(state): State<AppState>,
    auth: AuthUser,
    Query(q): Query<MineQuery>,
) -> ApiResult<Json<Vec<events_repo::MyFixture>>> {
    let from = q.from.unwrap_or_else(|| Utc::now() - chrono::Duration::days(1));
    let to = q.to.unwrap_or(from + chrono::Duration::days(60));
    if to <= from {
        return Err(ApiError::bad_request("to must be after from"));
    }
    // A season and a bit; more is a report, not a screen.
    if to - from > chrono::Duration::days(400) {
        return Err(ApiError::bad_request("ask for at most 400 days at a time"));
    }
    Ok(Json(
        events_repo::my_fixtures(&state.pool, auth.user_id, from, to).await?,
    ))
}

/// A fixture, and whether the person looking may change it — so an app shows
/// Edit and Delete to the people the server will let use them, and nobody
/// else.
#[derive(Debug, Serialize)]
pub struct FixtureView {
    #[serde(flatten)]
    pub event: Event,
    /// Change, call off or delete it.
    pub can_edit: bool,
    /// Ask people, pick the side, call it off — captains, vice captains and
    /// the secretary.
    pub can_manage_squad: bool,
}

impl FixtureView {
    async fn for_viewer(state: &AppState, event: Event, user_id: Uuid) -> ApiResult<Self> {
        let can_edit = can_edit_fixture(state, &event, user_id).await?;
        let can_manage_squad = clubs_repo::effective_membership_role(&state.pool, event.club_id, user_id, event.team_id)
            .await?
            .is_some_and(|role| role.can(Permission::ManageSelection));
        Ok(Self { event, can_edit, can_manage_squad })
    }
}

async fn get_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<FixtureView>> {
    let event = events_repo::get_event(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("event not found"))?;
    require_club_member(&state, event.club_id, auth.user_id).await?;
    Ok(Json(FixtureView::for_viewer(&state, event, auth.user_id).await?))
}

async fn update_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(mut body): Json<UpdateEventRequest>,
) -> ApiResult<Json<FixtureView>> {
    body.validate()?;
    let before = require_fixture_editor(&state, id, auth.user_id).await?;
    if let Some(title) = &body.title {
        let title = title.trim();
        if title.is_empty() {
            return Err(ApiError::bad_request("Give the fixture a name"));
        }
        body.title = Some(title.to_string());
    }
    // Moving a fixture moves all of it: an app that sends only the new start
    // means "same length, new time", and the old end would otherwise be left
    // behind — before the new start, which the table refuses outright.
    let (start_at, end_at) = moved(before.start_at, before.end_at, body.start_at, body.end_at);
    if end_at <= start_at {
        return Err(ApiError::bad_request("The fixture has to finish after it starts"));
    }
    body.start_at = Some(start_at);
    body.end_at = Some(end_at);
    // One of the hosting club's own grounds, not an id from somewhere else.
    if let Some(Some(venue)) = body.venue_id {
        let owner = fishers_db::repos::venue_hire::get_venue_club_id(&state.pool, venue).await?;
        if owner != Some(before.club_id) {
            return Err(ApiError::bad_request("That ground isn't one of this club's"));
        }
    }
    // The editor sends the keys it changed — opposition, home or away — and
    // the rest stay: a series' week, a nets booking, the session note.
    if let Some(patch) = body.metadata.take() {
        body.metadata = Some(merged(&before.metadata, patch));
    }

    let event = events_repo::update_event(&state.pool, id, &body).await?;
    // An app that edits the old per-player fee keeps the cost in step — unless
    // the event is split as a total (that is not a fee a head) or already billed.
    if let Some(fee) = body.fee_amount_cents {
        let cost = payments_repo::cost(&state.pool, id).await?;
        let split = cost.as_ref().is_some_and(|c| c.mode() == CostMode::SplitTotal);
        if !split && payments_repo::live_bill(&state.pool, id).await?.is_none() {
            let mut tx = state.pool.begin().await?;
            if fee > 0 && i64::from(fee) <= fishers_domain::money::MAX_SHARE_CENTS {
                if cost.as_ref().map(|c| c.amount_cents) != Some(i64::from(fee)) {
                    payments_repo::upsert_cost(&mut tx, id, event.club_id, CostMode::PerPlayer, i64::from(fee), &event.fee_currency, None, Some(auth.user_id)).await?;
                }
            } else if fee <= 0 && cost.is_some() {
                payments_repo::delete_cost(&mut tx, id).await?;
            }
            tx.commit().await?;
        }
    }
    let event = events_repo::get_event(&state.pool, id).await?.unwrap_or(event);
    tell_them_it_moved(&state, &before, &event, auth.user_id).await;
    Ok(Json(FixtureView::for_viewer(&state, event, auth.user_id).await?))
}

/// The new start and end, when an edit moves either.
fn moved(
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    new_start: Option<DateTime<Utc>>,
    new_end: Option<DateTime<Utc>>,
) -> (DateTime<Utc>, DateTime<Utc>) {
    match (new_start, new_end) {
        (Some(s), Some(e)) => (s, e),
        (Some(s), None) => (s, s + (end - start)),
        (None, Some(e)) => (start, e),
        (None, None) => (start, end),
    }
}

/// `patch`'s keys over `current`'s; a `null` takes a key off. Anything that is
/// not an object on either side is replaced whole, as before.
fn merged(current: &serde_json::Value, patch: serde_json::Value) -> serde_json::Value {
    match (current, patch) {
        (serde_json::Value::Object(current), serde_json::Value::Object(patch)) => {
            let mut out = current.clone();
            for (key, value) in patch {
                if value.is_null() {
                    out.remove(&key);
                } else {
                    out.insert(key, value);
                }
            }
            serde_json::Value::Object(out)
        }
        (_, patch) => patch,
    }
}

/// A fixture that moves, or moves ground, is news to everybody coming. A new
/// name or a fee is not worth a buzz in somebody's pocket.
async fn tell_them_it_moved(state: &AppState, before: &Event, after: &Event, by: Uuid) {
    let moved = before.start_at != after.start_at;
    let regrounded = before.venue_id != after.venue_id;
    if !(moved || regrounded) || after.start_at < Utc::now() {
        return;
    }
    if matches!(after.status, EventStatus::Cancelled | EventStatus::Completed) {
        return;
    }
    let when = after.start_at.format("%a %-d %b, %H:%M");
    let body = if moved {
        format!("{} has moved. It is now {when}.", after.title)
    } else {
        format!("{} has a new ground. Still {when}.", after.title)
    };
    let people = events_repo::people_to_tell(&state.pool, after.id, by).await.unwrap_or_default();
    for user_id in people {
        state
            .notify_text(user_id, "fixture_update", &after.title, &body, serde_json::json!({ "event_id": after.id }))
            .await;
    }
}

/// Takes a fixture out of the diary — a duplicate, a date entered wrong, a
/// match that was never going to happen.
///
/// One with money or a result on it is called off instead, so the bill, the
/// tickets and the scorecard keep something to point at.
async fn delete_event(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<StatusCode> {
    let event = require_fixture_editor(&state, id, auth.user_id).await?;
    // A platform admin may delete anything: a played fixture goes with its
    // scorecard, a billed one with its bills. Everybody else is told to call
    // it off, so a club's records survive a secretary's mistake.
    let admin = crate::rbac::is_platform_admin(&state, auth.user_id).await?;
    if let Some(reason) = events_repo::delete_blocker(&state.pool, id).await?.filter(|_| !admin) {
        return Err(ApiError::conflict(match reason.as_str() {
            "billed" => "Players have been billed for this fixture, so it can't be deleted. Call it off instead.",
            "paid" | "tickets" => "Money has been paid for this fixture, so it can't be deleted. Call it off instead.",
            "books" => "This fixture is in the club's books, so it can't be deleted. Call it off instead.",
            _ => "This fixture has been scored, so it can't be deleted. Call it off instead.",
        }));
    }
    // Asked before the rows that say who was asked go with it.
    let people = if event.start_at > Utc::now()
        && !matches!(event.status, EventStatus::Cancelled | EventStatus::Completed)
    {
        events_repo::people_to_tell(&state.pool, id, auth.user_id).await?
    } else {
        Vec::new()
    };
    if !events_repo::delete_event(&state.pool, id).await? {
        return Err(ApiError::not_found("event not found"));
    }
    let body = format!(
        "{} on {} is off the fixture list.",
        event.title,
        event.start_at.format("%a %-d %b")
    );
    for user_id in people {
        // No event id: there is nothing left to open. The club is.
        state
            .notify_text(user_id, "fixture_removed", &event.title, &body, serde_json::json!({ "club_id": event.club_id }))
            .await;
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn rsvp(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<RsvpRequest>,
) -> ApiResult<Json<EventInvite>> {
    // Both sides are asked whether they can play, so either side can answer.
    // Checking the home club alone refused every visiting player — who had
    // just been sent "Can you play?" — with a 403.
    let event = events_repo::get_event(&state.pool, id)
        .await?
        .ok_or_else(|| ApiError::not_found("event not found"))?;
    let home = require_permission(&state, event.club_id, auth.user_id, event.team_id, Permission::RespondAsPlayer).await;
    if let Err(refused) = home {
        let Some(away) = event.opponent_club_id else {
            return Err(refused);
        };
        require_permission(&state, away, auth.user_id, None, Permission::RespondAsPlayer).await?;
    }
    let invite = invites_repo::rsvp(&state.pool, id, auth.user_id, body.status).await?;
    tell_the_selectors(&state, id, auth.user_id, body.status).await;
    Ok(Json(invite))
}

/// A captain picking a side needs to know who put their hand up.
///
/// Only the side the player belongs to hears it, and only the people who
/// actually pick — everyone else does not need their evening interrupted by
/// somebody else's availability.
async fn tell_the_selectors(
    state: &AppState,
    event_id: Uuid,
    player: Uuid,
    status: fishers_domain::RsvpStatus,
) {
    let Ok(Some(event)) = events_repo::get_event(&state.pool, event_id).await else {
        return;
    };
    // Which side they are on decides who hears about it.
    let mut theirs = None;
    for club in [Some(event.club_id), event.opponent_club_id]
        .into_iter()
        .flatten()
    {
        if clubs_repo::club_role(&state.pool, club, player)
            .await
            .ok()
            .flatten()
            .is_some()
        {
            theirs = Some(club);
            break;
        }
    }
    let Some(club) = theirs else { return };

    let name = fishers_db::repos::users::find_by_id(&state.pool, player)
        .await
        .ok()
        .flatten()
        .map(|u| u.name)
        .unwrap_or_else(|| "A player".into());
    let answer = match status {
        fishers_domain::RsvpStatus::Going => "is available",
        fishers_domain::RsvpStatus::NotGoing => "cannot play",
        _ => "has not decided",
    };
    let body = format!("{name} {answer} for {}.", event.title);

    for member in clubs_repo::list_members(&state.pool, club)
        .await
        .unwrap_or_default()
    {
        if member.user_id == player
            || !fishers_domain::permissions_for(member.role)
                .contains(&Permission::ManageSelection)
        {
            continue;
        }
        state
            .notify(
                member.user_id,
                "player_responded",
                &event.title,
                &body,
                serde_json::json!({
                    "event_id": event.id,
                    "title": event.title,
                    "start_at": event.start_at,
                    "player": name,
                }),
            )
            .await;
    }
}

async fn attendees(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Vec<AttendeeSummary>>> {
    let (event, _) =
        require_event_permission(&state, id, auth.user_id, Permission::ViewClub).await?;
    let _ = event;
    Ok(Json(
        invites_repo::list_attendees(&state.pool, id).await?,
    ))
}

#[derive(Deserialize)]
struct InviteUserBody {
    user_id: Uuid,
}

/// Captain or club secretary invites someone to play this fixture.
async fn invite_user(
    State(state): State<AppState>,
    auth: AuthUser,
    Path(id): Path<Uuid>,
    Json(body): Json<InviteUserBody>,
) -> ApiResult<Json<EventInvite>> {
    let (event, _) =
        require_event_permission(&state, id, auth.user_id, Permission::InviteToEvent).await?;
    let _ = require_captain_or_secretary(&state, event.club_id, auth.user_id, event.team_id)
        .await?;
    Ok(Json(
        invites_repo::invite_to_event(&state.pool, id, body.user_id, auth.user_id).await?,
    ))
}

/// Nets and training: a session to turn up to, not a side to be picked for.
fn is_practice(subtype: EventSubtype) -> bool {
    matches!(subtype, EventSubtype::Nets | EventSubtype::Training)
}

/// Where this event sits in a weekly series the apps scheduled together
/// (`metadata.series_index`, from 0). A lone event is 0.
fn series_index(metadata: &serde_json::Value) -> u64 {
    metadata.get("series_index").and_then(|v| v.as_u64()).unwrap_or(0)
}

#[cfg(test)]
mod edit_tests {
    use super::*;
    use chrono::TimeZone;
    use serde_json::json;

    fn at(h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 12, 12, h, 0, 0).unwrap()
    }

    #[test]
    fn a_new_start_on_its_own_keeps_the_fixture_s_length() {
        let next_week = at(13) + chrono::Duration::days(7);
        assert_eq!(moved(at(13), at(19), Some(next_week), None), (next_week, next_week + chrono::Duration::hours(6)));
    }

    #[test]
    fn a_start_and_an_end_are_taken_as_given() {
        assert_eq!(moved(at(13), at(19), Some(at(10)), Some(at(12))), (at(10), at(12)));
        assert_eq!(moved(at(13), at(19), None, Some(at(18))), (at(13), at(18)));
        assert_eq!(moved(at(13), at(19), None, None), (at(13), at(19)));
    }

    #[test]
    fn an_edit_changes_the_keys_it_sends_and_keeps_the_rest() {
        let current = json!({"opposition": "Old Town", "series_index": 2, "home_or_away": "home"});
        let out = merged(&current, json!({"opposition": "New Town", "home_or_away": null}));
        assert_eq!(out, json!({"opposition": "New Town", "series_index": 2}));
    }
}

#[cfg(test)]
mod series_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_the_first_week_of_a_series_notifies() {
        assert_eq!(series_index(&json!({})), 0, "a lone event notifies");
        assert_eq!(series_index(&json!({"series_index": 0})), 0, "so does week one");
        assert_eq!(series_index(&json!({"series_index": 3})), 3, "week four does not");
        assert!(is_practice(EventSubtype::Nets) && is_practice(EventSubtype::Training));
        assert!(!is_practice(EventSubtype::LeagueMatch));
    }
}
