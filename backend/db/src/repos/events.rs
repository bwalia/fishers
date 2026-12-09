use chrono::{DateTime, Utc};
use fishers_domain::{CreateEventRequest, Event, EventStatus, MatchResult, UpdateEventRequest};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

pub async fn create_event(
    pool: &PgPool,
    created_by: Uuid,
    req: &CreateEventRequest,
) -> Result<Event, sqlx::Error> {
    let metadata = req.metadata.clone().unwrap_or_else(|| json!({}));
    let currency = req
        .fee_currency
        .clone()
        .unwrap_or_else(|| "GBP".to_string());

    sqlx::query_as::<_, Event>(
        r#"
        INSERT INTO events (
            club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
            start_at, end_at, recurrence_rule, capacity, fee_amount_cents,
            fee_currency, ticket_price_cents, ticket_capacity, guests_allowed,
            tickets_public, status, metadata, created_by
        )
        VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,COALESCE($16,0),
                COALESCE($17,FALSE),'scheduled',$18,$19)
        RETURNING id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
                  start_at, end_at, recurrence_rule, recurrence_parent_id,
                  capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public, status, status_note,
                  rescheduled_to, metadata, created_by, created_at, updated_at
        "#,
    )
    .bind(req.club_id)
    .bind(req.opponent_club_id)
    .bind(req.team_id)
    .bind(req.sport)
    .bind(req.event_subtype)
    .bind(&req.title)
    .bind(req.venue_id)
    .bind(req.start_at)
    .bind(req.end_at)
    .bind(&req.recurrence_rule)
    .bind(req.capacity)
    .bind(req.fee_amount_cents)
    .bind(currency)
    .bind(req.ticket_price_cents)
    .bind(req.ticket_capacity)
    .bind(req.guests_allowed)
    .bind(req.tickets_public)
    .bind(metadata)
    .bind(created_by)
    .fetch_one(pool)
    .await
}

pub async fn get_event(pool: &PgPool, event_id: Uuid) -> Result<Option<Event>, sqlx::Error> {
    sqlx::query_as::<_, Event>(
        r#"
        SELECT id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
               start_at, end_at, recurrence_rule, recurrence_parent_id,
               capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public, status, status_note,
               rescheduled_to, metadata, created_by, created_at, updated_at
        FROM events WHERE id = $1
        "#,
    )
    .bind(event_id)
    .fetch_optional(pool)
    .await
}

/// Fixtures the user is entitled to see. Without a `club_id` this is every
/// club they belong to — never the whole table.
/// A page of results, with the total so a list can say "21–40 of 143" rather
/// than leaving the reader to guess whether there is more.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub has_more: bool,
}

/// What a list can be ordered by.
///
/// An enum rather than a string, because the only safe way to put a column
/// name into SQL is to never take one from the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventSort {
    #[default]
    StartAt,
    Title,
    CreatedAt,
}

impl EventSort {
    fn column(self) -> &'static str {
        match self {
            Self::StartAt => "e.start_at",
            // Case-insensitive, or "aardvark" sorts after "Zebra".
            Self::Title => "LOWER(e.title)",
            Self::CreatedAt => "e.created_at",
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct EventFilter {
    pub club_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    /// Cricket nets and match subtypes only — the season view.
    pub cricket_season: bool,
    pub sport: Option<String>,
    pub subtype: Option<String>,
    pub status: Option<String>,
    /// Matched against the title.
    pub search: Option<String>,
    pub sort: EventSort,
    pub descending: bool,
    /// 1-based.
    pub page: i64,
    pub per_page: i64,
}

/// Fixtures this person can see, filtered, sorted and paged in the database.
///
/// Everything a list screen needs happens here rather than in the browser:
/// a club with five seasons of history is not something to download and then
/// filter, and "showing 20 of 143" needs a count the client cannot work out
/// from a truncated page.
pub async fn list_events(
    pool: &PgPool,
    viewer_id: Uuid,
    filter: &EventFilter,
) -> Result<Page<Event>, sqlx::Error> {
    // Built once and used for both the count and the page, so the two can
    // never disagree about what is being asked for.
    let mut where_sql = String::from(
        r#"
        WHERE e.status <> 'cancelled'
          AND (
            EXISTS (
              SELECT 1 FROM club_members cm
              WHERE cm.club_id = e.club_id AND cm.user_id = $1 AND cm.status = 'active'
            )
            -- The visiting club has to see the fixture too. Without this the
            -- opposition captain cannot open the match they are being asked to
            -- agree terms for, and any notification about it leads nowhere.
            OR EXISTS (
              SELECT 1 FROM cricket_matches m
              JOIN club_members cm ON cm.club_id = m.opponent_club_id
                                  AND cm.user_id = $1 AND cm.status = 'active'
              WHERE m.event_id = e.id
            )
          )
        "#,
    );

    let mut next = 2;
    let mut bind = |used: bool| {
        used.then(|| {
            let p = next;
            next += 1;
            p
        })
    };
    let club_p = bind(filter.club_id.is_some());
    let from_p = bind(filter.from.is_some());
    let to_p = bind(filter.to.is_some());
    let sport_p = bind(filter.sport.is_some());
    let subtype_p = bind(filter.subtype.is_some());
    let status_p = bind(filter.status.is_some());
    let search_p = bind(filter.search.is_some());

    if let Some(p) = club_p {
        where_sql.push_str(&format!(" AND e.club_id = ${p}"));
    }
    if let Some(p) = from_p {
        where_sql.push_str(&format!(" AND e.start_at >= ${p}"));
    }
    if let Some(p) = to_p {
        where_sql.push_str(&format!(" AND e.start_at <= ${p}"));
    }
    if let Some(p) = sport_p {
        where_sql.push_str(&format!(" AND e.sport::TEXT = ${p}"));
    }
    if let Some(p) = subtype_p {
        where_sql.push_str(&format!(" AND e.event_subtype::TEXT = ${p}"));
    }
    if let Some(p) = status_p {
        where_sql.push_str(&format!(" AND e.status::TEXT = ${p}"));
    }
    if let Some(p) = search_p {
        where_sql.push_str(&format!(" AND e.title ILIKE '%' || ${p} || '%'"));
    }
    if filter.cricket_season {
        where_sql.push_str(
            " AND e.sport = 'cricket' \
              AND e.event_subtype IN ('nets','friendly','league_match','tournament')",
        );
    }

    /// Every filter binds in the same order for both queries.
    macro_rules! bind_filters {
        ($q:expr) => {{
            let mut q = $q.bind(viewer_id);
            if let Some(v) = filter.club_id {
                q = q.bind(v);
            }
            if let Some(v) = filter.from {
                q = q.bind(v);
            }
            if let Some(v) = filter.to {
                q = q.bind(v);
            }
            if let Some(v) = filter.sport.as_deref() {
                q = q.bind(v.to_string());
            }
            if let Some(v) = filter.subtype.as_deref() {
                q = q.bind(v.to_string());
            }
            if let Some(v) = filter.status.as_deref() {
                q = q.bind(v.to_string());
            }
            if let Some(v) = filter.search.as_deref() {
                q = q.bind(v.to_string());
            }
            q
        }};
    }

    // The query borrows the string, so it has to outlive the statement.
    let count_sql = format!("SELECT COUNT(*) FROM events e {where_sql}");
    let total: i64 = bind_filters!(sqlx::query_scalar::<_, i64>(&count_sql))
        .fetch_one(pool)
        .await?;

    let per_page = filter.per_page.clamp(1, 200);
    let page = filter.page.max(1);
    let offset = (page - 1) * per_page;
    let direction = if filter.descending { "DESC" } else { "ASC" };
    // `id` breaks ties, or two fixtures at the same time can swap between
    // pages and one of them is never seen.
    let sql = format!(
        r#"
        SELECT e.id, e.club_id, e.opponent_club_id, e.team_id, e.sport, e.event_subtype, e.title, e.venue_id,
               e.start_at, e.end_at, e.recurrence_rule, e.recurrence_parent_id,
               e.capacity, e.fee_amount_cents, e.fee_currency,
               e.ticket_price_cents, e.ticket_capacity, e.guests_allowed, e.tickets_public, e.status, e.status_note,
               e.rescheduled_to, e.metadata, e.created_by, e.created_at, e.updated_at
        FROM events e
        {where_sql}
        ORDER BY {} {direction}, e.id {direction}
        LIMIT ${} OFFSET ${}
        "#,
        filter.sort.column(),
        next,
        next + 1,
    );

    let items = bind_filters!(sqlx::query_as::<_, Event>(&sql))
        .bind(per_page)
        .bind(offset)
        .fetch_all(pool)
        .await?;

    Ok(Page {
        has_more: offset + (items.len() as i64) < total,
        items,
        total,
        page,
        per_page,
    })
}

/// The next few fixtures, for a club's public page. No viewer, because there
/// is not one — this is what a passer-by sees.
pub async fn upcoming_for_club(
    pool: &PgPool,
    club_id: Uuid,
    limit: i64,
) -> Result<Vec<Event>, sqlx::Error> {
    sqlx::query_as::<_, Event>(
        r#"
        SELECT id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
               start_at, end_at, recurrence_rule, recurrence_parent_id,
               capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public, status, status_note,
               rescheduled_to, metadata, created_by, created_at, updated_at
        FROM events
        WHERE (club_id = $1 OR opponent_club_id = $1)
          AND status = 'scheduled'
          AND start_at >= NOW()
        ORDER BY start_at
        LIMIT $2
        "#,
    )
    .bind(club_id)
    .bind(limit.clamp(1, 20))
    .fetch_all(pool)
    .await
}

pub async fn update_event(
    pool: &PgPool,
    event_id: Uuid,
    req: &UpdateEventRequest,
) -> Result<Event, sqlx::Error> {
    let current = get_event(pool, event_id)
        .await?
        .ok_or(sqlx::Error::RowNotFound)?;

    let title = req.title.clone().unwrap_or(current.title);
    let venue_id = req.venue_id.unwrap_or(current.venue_id);
    let start_at = req.start_at.unwrap_or(current.start_at);
    let end_at = req.end_at.unwrap_or(current.end_at);
    let capacity = req.capacity.or(current.capacity);
    let fee = req.fee_amount_cents.or(current.fee_amount_cents);
    let status = req.status.unwrap_or(current.status);
    let metadata = req.metadata.clone().unwrap_or(current.metadata);

    sqlx::query_as::<_, Event>(
        r#"
        UPDATE events SET
            title = $2, venue_id = $3, start_at = $4, end_at = $5,
            capacity = $6, fee_amount_cents = $7, status = $8,
            metadata = $9,
            -- COALESCE: the editor sends only what it changed, and a null must
            -- not wipe a price somebody has already sold tickets at.
            ticket_price_cents = COALESCE($10, ticket_price_cents),
            -- Three states, not two: a null here is the editor clearing the
            -- cap, and COALESCE had no way to tell that from an untouched
            -- field, so a capped event could never be uncapped again.
            ticket_capacity = CASE WHEN $14 THEN $11 ELSE ticket_capacity END,
            guests_allowed = COALESCE($12, guests_allowed),
            tickets_public = COALESCE($13, tickets_public),
            updated_at = NOW()
        WHERE id = $1
        RETURNING id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
                  start_at, end_at, recurrence_rule, recurrence_parent_id,
                  capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public, status, status_note,
                  rescheduled_to, metadata, created_by, created_at, updated_at
        "#,
    )
    .bind(event_id)
    .bind(title)
    .bind(venue_id)
    .bind(start_at)
    .bind(end_at)
    .bind(capacity)
    .bind(fee)
    .bind(status)
    .bind(metadata)
    .bind(req.ticket_price_cents)
    .bind(req.ticket_capacity.flatten())
    .bind(req.guests_allowed)
    .bind(req.tickets_public)
    .bind(req.ticket_capacity.is_some())
    .fetch_one(pool)
    .await
}

pub async fn cancel_event(pool: &PgPool, event_id: Uuid) -> Result<Event, sqlx::Error> {
    sqlx::query_as::<_, Event>(
        r#"
        UPDATE events SET status = $2, updated_at = NOW() WHERE id = $1
        RETURNING id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id,
                  start_at, end_at, recurrence_rule, recurrence_parent_id,
                  capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public, status, status_note,
                  rescheduled_to, metadata, created_by, created_at, updated_at
        "#,
    )
    .bind(event_id)
    .bind(EventStatus::Cancelled)
    .fetch_one(pool)
    .await
}

/// Why this fixture must be called off rather than deleted, if it must.
///
/// Money and results outlive a fixture: a bill, a paid ticket, a payment, a
/// line in the club's books or a scored match all point at it, and deleting
/// would either fail on them or quietly take them along. Calling it off keeps
/// all of that and still tells everybody it is not happening.
pub async fn delete_blocker(pool: &PgPool, event_id: Uuid) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar::<_, Option<String>>(
        r#"
        SELECT CASE
          WHEN EXISTS (SELECT 1 FROM event_bills WHERE event_id = $1) THEN 'billed'
          WHEN EXISTS (SELECT 1 FROM payments WHERE event_id = $1
                         AND status IN ('succeeded', 'refunded')) THEN 'paid'
          WHEN EXISTS (SELECT 1 FROM event_tickets WHERE event_id = $1
                         AND status = 'paid') THEN 'tickets'
          WHEN EXISTS (SELECT 1 FROM club_account_transactions WHERE event_id = $1)
            OR EXISTS (SELECT 1 FROM club_account_debts WHERE event_id = $1) THEN 'books'
          WHEN EXISTS (SELECT 1 FROM match_results WHERE event_id = $1)
            OR EXISTS (SELECT 1 FROM player_match_lines WHERE event_id = $1)
            OR EXISTS (SELECT 1 FROM cricket_matches WHERE event_id = $1
                         AND status NOT IN ('scheduled', 'preparing', 'toss',
                                            'selecting_xi', 'ready')) THEN 'scored'
        END
        "#,
    )
    .bind(event_id)
    .fetch_one(pool)
    .await
}

/// Everybody asked to a fixture who has not already said they cannot come —
/// the people who would otherwise turn up to a fixture that is gone.
pub async fn people_to_tell(
    pool: &PgPool,
    event_id: Uuid,
    except: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar::<_, Uuid>(
        "SELECT user_id FROM event_invites
         WHERE event_id = $1 AND user_id <> $2 AND status <> 'not_going'",
    )
    .bind(event_id)
    .bind(except)
    .fetch_all(pool)
    .await
}

/// Removes the fixture and what only it needed: who was asked, its chat
/// thread, an unstarted scorecard, a cost nobody was billed for. Check
/// [`delete_blocker`] first.
/// Delete a fixture and everything that hangs off it: invites, its match and
/// scorecard, tickets, costs. Its bills go first, because they are the one
/// table that refuses to follow a fixture out. Payments, orders and the books'
/// entries stay, unlinked: a club's money history is never rewritten here.
///
/// Only a platform admin reaches this with bills or a scorecard still
/// attached; everybody else is stopped by `delete_blocker` first.
pub async fn delete_event(pool: &PgPool, event_id: Uuid) -> Result<bool, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM event_bills WHERE event_id = $1")
        .bind(event_id)
        .execute(&mut *tx)
        .await?;
    let done = sqlx::query("DELETE FROM events WHERE id = $1")
        .bind(event_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(done.rows_affected() > 0)
}

pub async fn upsert_match_result(
    pool: &PgPool,
    result: &MatchResult,
) -> Result<MatchResult, sqlx::Error> {
    sqlx::query_as::<_, MatchResult>(
        r#"
        INSERT INTO match_results (event_id, format, opposition, home_or_away, scorecard_json)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (event_id) DO UPDATE SET
            format = EXCLUDED.format,
            opposition = EXCLUDED.opposition,
            home_or_away = EXCLUDED.home_or_away,
            scorecard_json = EXCLUDED.scorecard_json
        RETURNING event_id, format, opposition, home_or_away, scorecard_json, created_at
        "#,
    )
    .bind(result.event_id)
    .bind(&result.format)
    .bind(&result.opposition)
    .bind(result.home_or_away)
    .bind(&result.scorecard_json)
    .fetch_one(pool)
    .await
}

/// Create a tour, tournament or "next few weeks" block, pulling in fixtures.
pub async fn create_fixture_block(
    pool: &PgPool,
    created_by: Uuid,
    req: &fishers_domain::CreateFixtureBlockRequest,
) -> Result<fishers_domain::FixtureBlock, sqlx::Error> {
    let mut tx = pool.begin().await?;
    let set = &req.settings;
    let block = sqlx::query_as::<_, fishers_domain::FixtureBlock>(&format!(
        r#"
        INSERT INTO fixture_blocks (
            club_id, team_id, name, kind, starts_on, ends_on, created_by,
            description, venue_id, max_entrants, entry_deadline, entry_fee_cents,
            players_per_side, guest_players_allowed, age_group, gender,
            conditions, rules_notes
        )
        VALUES ($1, $2, $3, COALESCE($4, 'block'), $5, $6, $7,
                $8, $9, $10, $11, $12,
                COALESCE($13, 11), COALESCE($14, 0),
                COALESCE($15, 'open'), COALESCE($16, 'open'),
                $17, $18)
        RETURNING {}
        "#,
        crate::repos::tournament::BLOCK_COLS
    ))
    .bind(req.club_id)
    .bind(req.team_id)
    .bind(&req.name)
    .bind(&req.kind)
    .bind(req.starts_on)
    .bind(req.ends_on)
    .bind(created_by)
    .bind(&set.description)
    .bind(set.venue_id)
    .bind(set.max_entrants)
    .bind(set.entry_deadline)
    .bind(set.entry_fee_cents)
    .bind(set.players_per_side)
    .bind(set.guest_players_allowed)
    .bind(&set.age_group)
    .bind(&set.gender)
    .bind(set.conditions.as_ref().map(serde_json::to_value).transpose()
        .unwrap_or_default())
    .bind(&set.rules_notes)
    .fetch_one(&mut *tx)
    .await?;

    if !req.event_ids.is_empty() {
        sqlx::query("UPDATE events SET fixture_block_id = $1 WHERE id = ANY($2) AND club_id = $3")
            .bind(block.id)
            .bind(&req.event_ids)
            .bind(req.club_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;
    Ok(block)
}

pub async fn list_fixture_blocks(
    pool: &PgPool,
    club_id: Uuid,
) -> Result<Vec<fishers_domain::FixtureBlock>, sqlx::Error> {
    sqlx::query_as::<_, fishers_domain::FixtureBlock>(&format!(
        "SELECT {} FROM fixture_blocks WHERE club_id = $1
         ORDER BY starts_on DESC NULLS LAST, created_at DESC",
        crate::repos::tournament::BLOCK_COLS
    ))
    .bind(club_id)
    .fetch_all(pool)
    .await
}

/// Fixtures in a block, in playing order.
pub async fn list_block_events(
    pool: &PgPool,
    block_id: Uuid,
) -> Result<Vec<fishers_domain::Event>, sqlx::Error> {
    sqlx::query_as::<_, fishers_domain::Event>(
        r#"
        SELECT id, club_id, opponent_club_id, team_id, sport, event_subtype, title, venue_id, start_at, end_at,
               recurrence_rule, recurrence_parent_id, capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, tickets_public,
               status, status_note, rescheduled_to, metadata, created_by, created_at, updated_at
        FROM events
        WHERE fixture_block_id = $1 AND status <> 'cancelled'
        ORDER BY start_at
        "#,
    )
    .bind(block_id)
    .fetch_all(pool)
    .await
}

/// A fixture as one player sees it: when, who against, where — and what they
/// said. What both the fixtures list and the availability calendar are drawn
/// from, so the two can never disagree about whether you are playing.
#[derive(Debug, serde::Serialize, sqlx::FromRow)]
pub struct MyFixture {
    pub event_id: Uuid,
    pub title: String,
    pub sport: String,
    pub event_subtype: String,
    pub status: String,
    pub start_at: DateTime<Utc>,
    pub end_at: DateTime<Utc>,
    pub club_id: Uuid,
    pub club_name: String,
    pub opponent_club_id: Option<Uuid>,
    pub opponent_club_name: Option<String>,
    pub venue_name: Option<String>,
    /// The scorecard, once the fixture has one.
    pub match_id: Option<Uuid>,
    /// `going` | `maybe` | `not_going`; absent until they answer.
    pub my_answer: Option<String>,
    pub fee_amount_cents: Option<i32>,
    pub ticket_price_cents: Option<i32>,
    /// What the scheduling app put on it — a session's note, and where it
    /// sits in a weekly series (`series_index`, `series_count`), which the
    /// list shows as "Week 3 of 8".
    pub metadata: serde_json::Value,
}

/// Every fixture of either side the player belongs to, starting in
/// `[from, to)`, soonest first. Cancelled ones are left out, as in the list.
/// The clubs somebody's own fixtures are against or for, for the filter on
/// the fixtures screen.
///
/// Searched and counted here rather than gathered from the fixtures already on
/// screen: a player in a league with a hundred matches has as many clubs as
/// they have opponents, and a row of buttons one per club stops being a filter
/// somewhere around the eighth.
pub async fn my_fixture_clubs(
    pool: &PgPool,
    user_id: Uuid,
    q: &str,
    limit: i64,
) -> Result<Vec<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as::<_, (Uuid, String)>(
        r#"
        SELECT c.id, c.name
          FROM clubs c
         WHERE c.id IN (
                 SELECT e.club_id FROM events e
                   JOIN event_invites ei ON ei.event_id = e.id AND ei.user_id = $1
                 UNION
                 SELECT e.opponent_club_id FROM events e
                   JOIN event_invites ei ON ei.event_id = e.id AND ei.user_id = $1
               )
           AND ($2 = '' OR c.name ILIKE '%' || $2 || '%')
         ORDER BY c.name
         LIMIT $3
        "#,
    )
    .bind(user_id)
    .bind(q)
    .bind(limit.clamp(1, 100))
    .fetch_all(pool)
    .await
}

pub async fn my_fixtures(
    pool: &PgPool,
    user_id: Uuid,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<MyFixture>, sqlx::Error> {
    sqlx::query_as::<_, MyFixture>(
        r#"
        SELECT e.id AS event_id, e.title,
               e.sport::TEXT AS sport, e.event_subtype::TEXT AS event_subtype,
               e.status::TEXT AS status, e.start_at, e.end_at,
               e.club_id, c.name AS club_name,
               COALESCE(e.opponent_club_id, m.opponent_club_id) AS opponent_club_id,
               oc.name AS opponent_club_name,
               v.name AS venue_name,
               m.id AS match_id,
               -- 'invited' is the question, not an answer.
               CASE WHEN i.status IN ('going', 'maybe', 'not_going') THEN i.status::TEXT END AS my_answer,
               e.fee_amount_cents, e.ticket_price_cents, e.metadata
        FROM events e
        JOIN clubs c ON c.id = e.club_id
        LEFT JOIN cricket_matches m ON m.event_id = e.id
        LEFT JOIN clubs oc ON oc.id = COALESCE(e.opponent_club_id, m.opponent_club_id)
        LEFT JOIN venues v ON v.id = e.venue_id
        LEFT JOIN event_invites i ON i.event_id = e.id AND i.user_id = $1
        WHERE e.status <> 'cancelled'
          AND e.start_at >= $2 AND e.start_at < $3
          AND EXISTS (
            SELECT 1 FROM club_members cm
            WHERE cm.user_id = $1 AND cm.status = 'active'
              AND cm.club_id IN (e.club_id, e.opponent_club_id, m.opponent_club_id)
          )
        ORDER BY e.start_at, e.title
        "#,
    )
    .bind(user_id)
    .bind(from)
    .bind(to)
    .fetch_all(pool)
    .await
}
