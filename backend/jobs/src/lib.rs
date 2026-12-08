//! Background jobs: recurring event materialisation and reminders.

/// Paying the club by bank transfer: who-came prompts, auto-bills, chasing.
pub mod club_payments;
/// Reading the outside cricket scores feed within its daily allowance.
pub mod world_cricket;
/// One outside match in full — fetching and parsing its scorecard.
pub mod world_cricket_detail;

use chrono::{Duration, Utc};
use fishers_db::repos::selection as selection_repo;
use fishers_notifications::{EmailService, PushService};
use sqlx::PgPool;
use tracing::{info, warn};

/// The lock every pod's scheduler competes for. An arbitrary constant; it only
/// has to be the same number in every copy of this binary and not collide with
/// another advisory lock on the same database. Nothing else here takes one.
const TICK_LOCK: i64 = 0x_6669_7368_6572_7301;

/// `plan_on_sale`: whether this ring sells the Club plan, read each tick — the
/// admin page can put it on sale. Where it isn't, nobody is told a free period
/// is ending, because nothing ends.
pub fn spawn_scheduler(
    pool: PgPool,
    push: PushService,
    email: EmailService,
    plan_on_sale: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            interval.tick().await;
            let on_sale = plan_on_sale.load(std::sync::atomic::Ordering::Relaxed);
            if let Err(e) = run_locked_tick(&pool, &push, &email, on_sale).await {
                warn!(error = %e, "job tick failed");
            }
        }
    });
}

/// One pod runs the tick; the rest skip it.
///
/// This scheduler lives in the API process, so there is one of it per replica —
/// and prod runs two. Every job below reads the rows it has not done yet, sends
/// something, and only then marks them. Two ticks overlapping therefore read
/// the same unmarked rows and both send: two "Are you playing?" pushes, two
/// match-fee emails, to real people. int never showed it because int runs a
/// single replica.
///
/// A Postgres advisory lock is the whole fix. Session-level rather than
/// transaction-level, because a tick is five deliberately independent jobs —
/// `run_tick` lets one fail without stopping the rest, and wrapping them in a
/// single transaction to get `pg_try_advisory_xact_lock` would undo that and
/// hold row locks for the length of the tick. So the lock is taken on a
/// connection of its own and released on the way out, whatever happened.
///
/// If a pod dies mid-tick the session goes with it and Postgres drops the lock,
/// so a crash costs one skipped tick rather than a stuck scheduler.
async fn run_locked_tick(
    pool: &PgPool,
    push: &PushService,
    email: &EmailService,
    plan_on_sale: bool,
) -> anyhow::Result<()> {
    let mut conn = pool.acquire().await?;
    let held: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(TICK_LOCK)
        .fetch_one(&mut *conn)
        .await?;
    if !held {
        // Another replica is mid-tick. Not an error — it is the lock working.
        return Ok(());
    }

    let result = run_tick(pool, push, email, plan_on_sale).await;

    // Unlock on the same connection that locked, before it returns to the pool:
    // a connection handed back still holding this would lock out every later
    // tick on every pod until it happened to be recycled.
    if let Err(e) = sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(TICK_LOCK)
        .execute(&mut *conn)
        .await
    {
        warn!(error = %e, "could not release the scheduler lock");
    }
    result
}

/// Each job is isolated: one failing must not stop the rest of the tick, or a
/// single bad fixture would stall reconfirmations for the whole club.
async fn run_tick(
    pool: &PgPool,
    push: &PushService,
    email: &EmailService,
    plan_on_sale: bool,
) -> anyhow::Result<()> {
    if let Err(e) = materialise_recurring(pool).await {
        warn!(error = %e, "materialising recurring fixtures failed");
    }
    if let Err(e) = send_rsvp_reminders(pool, push).await {
        warn!(error = %e, "rsvp reminders failed");
    }
    if let Err(e) = request_reconfirmations(pool, push, email).await {
        warn!(error = %e, "reconfirmation requests failed");
    }
    if let Err(e) = drop_and_promote(pool, push).await {
        warn!(error = %e, "drop and promote failed");
    }
    if let Err(e) = chase_match_fees(pool, push, email).await {
        warn!(error = %e, "fee chasing failed");
    }
    if let Err(e) = club_payments::retire_replaced_accounts(pool, push).await {
        warn!(error = %e, "retiring replaced bank details failed");
    }
    if let Err(e) = club_payments::prompt_who_came(pool, push).await {
        warn!(error = %e, "asking who came failed");
    }
    if let Err(e) = club_payments::auto_bill(pool, push).await {
        warn!(error = %e, "sending bills automatically failed");
    }
    if let Err(e) = club_payments::charge_passes(pool, push).await {
        warn!(error = %e, "charging passes failed");
    }
    if let Err(e) = club_payments::pass_standing_notices(pool, push).await {
        warn!(error = %e, "pass standing notices failed");
    }
    if let Err(e) = club_payments::chase_shares(pool, push).await {
        warn!(error = %e, "chasing unpaid shares failed");
    }
    if let Err(e) = club_payments::nudge_stale_claims(pool, push).await {
        warn!(error = %e, "nudging about unchecked payments failed");
    }
    if let Err(e) = nudge_unfinished_profiles(pool, push, &email.brand.name).await {
        warn!(error = %e, "profile nudges failed");
    }
    if let Err(e) = backfill_match_lines(pool).await {
        warn!(error = %e, "backfilling match lines failed");
    }
    if let Err(e) = send_season_emails(pool, push, email).await {
        warn!(error = %e, "season emails failed");
    }
    if plan_on_sale {
        if let Err(e) = warn_plan_ending(pool, push, email).await {
            warn!(error = %e, "Club plan warnings failed");
        }
    }
    Ok(())
}

/// Tell the people who run a club that its free Club plan is ending: 30, 14
/// and 3 days before, and once it has. Nobody should find out by a button
/// that stopped working. The owner, the secretaries and the treasurers hear
/// it, in the bell, as a push, and by email where there is an address.
async fn warn_plan_ending(pool: &PgPool, push: &PushService, email: &EmailService) -> anyhow::Result<()> {
    use fishers_db::repos::{club_payments, plans, users};

    let now = Utc::now();
    for club in plans::reminder_candidates(pool).await? {
        let left = fishers_domain::days_left(now, club.until);
        // A paid year always gets the 30-day warning; only a short trial skips it.
        let free_days = if club.paid { 365 } else { (club.until - club.created_at).num_days() };
        let Some(days) = fishers_domain::reminder_due(left, free_days, club.sent) else {
            continue;
        };
        // UTC's date is the UK's for the founding date (just before midnight
        // in summer time) and at most an hour out for a new club's trial.
        let date = club.until.format("%-d %B %Y");
        let (title, body) = if club.paid && days == 0 {
            (
                "Your Club plan year has ended".to_string(),
                format!(
                    "{}'s year of the Club plan has ended. Your cricket carries on as before and the books \
                     are still there to read. To carry on, pay for another year or subscribe from the club page.",
                    club.club_name
                ),
            )
        } else if club.paid {
            (
                format!("Club plan: {left} day{} left", if left == 1 { "" } else { "s" }),
                format!(
                    "{}'s year of the Club plan ends on {date}. Pay for another year or subscribe from the \
                     club page to keep statement import, the assistant and new entries in the books.",
                    club.club_name
                ),
            )
        } else if days == 0 {
            (
                "Your free Club plan has ended".to_string(),
                format!(
                    "{}'s free Club plan has ended. Your cricket carries on as before and the books are \
                     still there to read. To add to them, import statements, and use the assistant \
                     without a monthly limit, subscribe from the club page.",
                    club.club_name
                ),
            )
        } else {
            (
                format!("Club plan: {left} day{} left", if left == 1 { "" } else { "s" }),
                format!(
                    "{}'s free Club plan ends on {date}. Running your cricket stays free and the books \
                     stay readable. Subscribe from the club page to keep statement import, the assistant \
                     and new entries in the books — subscribing now costs nothing until {date}.",
                    club.club_name
                ),
            )
        };
        let link = format!("{}/clubs/{}#plan", email.brand.web_base, club.club_id);
        for (user_id, _) in club_payments::money_admins(pool, club.club_id).await? {
            let payload = serde_json::json!({ "url": format!("/clubs/{}#plan", club.club_id), "club_id": club.club_id });
            crate::club_payments::notify(pool, push, user_id, "plan_ending", &title, &body, payload).await;
            if let Some(address) = users::find_by_id(pool, user_id).await?.and_then(|u| u.email) {
                if let Err(e) = email.send(&address, &title, &format!("{body}\n\n{link}")).await {
                    warn!(error = %e, "plan warning email failed");
                }
            }
        }
        // Once, whatever happened: a warning is not retried every five minutes.
        plans::mark_reminder(pool, club.club_id, days).await?;
        info!(club_id = %club.club_id, days, "Club plan warning sent");
    }
    Ok(())
}

/// Each member's season, by email, once their club has closed it. A hundred a
/// tick: a big club takes a few ticks, and a restart picks up where it left
/// off because each one is marked as it goes.
///
/// Everybody also gets it in the bell and as a push — including those with no
/// email address, who would otherwise hear nothing.
async fn send_season_emails(pool: &PgPool, push: &PushService, email: &EmailService) -> anyhow::Result<()> {
    use fishers_db::repos::season as season_repo;

    // With no mail server the emails wait, still queued, until there is one:
    // marking them sent would tell the club they went, and a season closes
    // only once, so they could never be sent again.
    let mail_on = email.enabled();
    let due = season_repo::due_season_emails(pool, 100, mail_on).await?;
    if due.is_empty() {
        return Ok(());
    }
    let mut sent = 0u32;
    // The club's record is the same for everyone in it.
    let mut records: std::collections::HashMap<(uuid::Uuid, i32), fishers_domain::season::SeasonRecordLine> =
        Default::default();
    for d in due {
        if d.pushed_at.is_none() {
            let title = format!("Your {} season at {}", d.season_year, d.club_name);
            let payload = serde_json::json!({
                "url": format!("/stats?season={}&club={}", d.season_year, d.club_id),
                "tag": format!("season:{}:{}", d.club_id, d.season_year),
                "club_id": d.club_id,
                "season": d.season_year,
            });
            if let Err(e) = push
                .send(pool, d.user_id, "season_closed", &title, "The season's over — see how yours went.", payload)
                .await
            {
                warn!(error = %e, "season push failed");
            }
            // Once, whatever happened: a push that failed is not retried into
            // somebody's phone every five minutes.
            season_repo::mark_season_pushed(pool, &d).await?;
        }
        if !mail_on || d.email_done {
            continue;
        }
        // One member's season failing to load must not stop everybody after
        // them, and must not be tried for ever: it counts as an attempt.
        match season_email_for(pool, email, &d, &mut records).await {
            Ok(true) => sent += 1,
            Ok(false) => {}
            Err(e) => {
                warn!(error = %e, user = %d.user_id, "season email failed; will retry");
                season_repo::retry_season_email(pool, &d).await?;
            }
        }
    }
    if sent > 0 {
        info!(sent, "season emails sent");
    }
    Ok(())
}

/// Send one member their season, or settle why not. True when it went.
async fn season_email_for(
    pool: &PgPool,
    email: &EmailService,
    d: &fishers_domain::season::DueSeasonEmail,
    records: &mut std::collections::HashMap<(uuid::Uuid, i32), fishers_domain::season::SeasonRecordLine>,
) -> anyhow::Result<bool> {
    use fishers_db::repos::season as season_repo;
    use fishers_notifications::season_email::{render, SeasonContext};

    let brand = &email.brand;
    let Some(to) = d.email.clone().filter(|e| e.contains('@')) else {
        season_repo::mark_season_email(pool, d, Some("no_email")).await?;
        return Ok(false);
    };
    if d.season_emails_off {
        season_repo::mark_season_email(pool, d, Some("opted_out")).await?;
        return Ok(false);
    }
    let Some(game) = season_repo::player_game(pool, d.user_id, Some(d.season_year), Some(d.club_id)).await?
    else {
        season_repo::mark_season_email(pool, d, Some("no_user")).await?;
        return Ok(false);
    };
    let key = (d.club_id, d.season_year);
    if let std::collections::hash_map::Entry::Vacant(slot) = records.entry(key) {
        slot.insert(season_repo::club_record(pool, d.club_id, d.season_year).await?);
    }
    let page_url = format!("{}/stats?season={}&club={}", brand.web_base, d.season_year, d.club_id);
    let unsubscribe_url = format!("{}/unsubscribe/{}", brand.web_base, d.email_prefs_token);
    let mail = render(
        brand,
        &game,
        &SeasonContext {
            club_name: &d.club_name,
            season: d.season_year,
            record: &records[&key],
            page_url: &page_url,
            unsubscribe_url: &unsubscribe_url,
        },
    );
    // What the mail provider POSTs to when somebody presses its unsubscribe
    // button: the API itself, on the brand's host, with no page in between.
    let one_click = format!("{}/api/v1/email/season/off/{}", brand.web_base, d.email_prefs_token);
    email.send_bulk_html(&to, &mail.subject, &mail.text, &mail.html, &one_click).await?;
    season_repo::mark_season_email(pool, d, None).await?;
    Ok(true)
}

/// Player lines for matches finished before lines existed, a few hundred a
/// tick until there are none left; after that it is one cheap query.
async fn backfill_match_lines(pool: &PgPool) -> anyhow::Result<()> {
    let mut done = 0;
    loop {
        let n = fishers_db::repos::season::backfill_lines(pool, 50).await?;
        done += n;
        if n < 50 || done >= 500 {
            break;
        }
    }
    if done > 0 {
        info!(matches = done, "backfilled player match lines");
    }
    Ok(())
}

/// A nudge to finish the profile: a day after signing up, and once more a few
/// days later if it is still not done. Into the bell, and as a push where the
/// device has one.
///
/// Only accounts made in the last fortnight. Shipping this must not message
/// everybody who ever skipped a field, and an account that has sat untouched
/// for weeks is not waiting on a reminder.
async fn nudge_unfinished_profiles(pool: &PgPool, push: &PushService, app: &str) -> anyhow::Result<()> {
    let due: Vec<(uuid::Uuid,)> = sqlx::query_as(
        r#"
        SELECT id FROM users
        WHERE created_at BETWEEN NOW() - INTERVAL '14 days' AND NOW() - INTERVAL '1 day'
          AND profile_nudges < 2
          AND (profile_nudged_at IS NULL OR profile_nudged_at < NOW() - INTERVAL '3 days')
        ORDER BY created_at
        LIMIT 200
        "#,
    )
    .fetch_all(pool)
    .await?;

    let mut sent = 0u32;
    for (user_id,) in due {
        let Some(user) = fishers_db::repos::users::find_by_id(pool, user_id).await? else {
            continue;
        };
        let strength = fishers_domain::ProfileStrength::of(&user);
        if strength.is_complete() {
            // Done: nothing to say, now or on any later tick.
            sqlx::query("UPDATE users SET profile_nudges = 2 WHERE id = $1")
                .bind(user_id)
                .execute(pool)
                .await?;
            continue;
        }
        let body = format!(
            "You're {}% there. {} so captains and clubs can see who they're picking.",
            strength.percent, strength.next_up
        );
        let payload = serde_json::json!({
            "percent": strength.percent,
            "url": "/profile",
            "tag": "profile-nudge",
        });
        fishers_db::repos::notifications::record(pool, user_id, "profile_nudge", &payload).await?;
        if let Err(e) = push
            .send(pool, user_id, "profile_nudge", &format!("Finish your {app} profile"), &body, payload)
            .await
        {
            warn!(error = %e, "profile nudge push failed");
        }
        sqlx::query(
            "UPDATE users SET profile_nudges = profile_nudges + 1, profile_nudged_at = NOW() WHERE id = $1",
        )
        .bind(user_id)
        .execute(pool)
        .await?;
        sent += 1;
    }
    if sent > 0 {
        info!(count = sent, "profile nudges sent");
    }
    Ok(())
}

/// Ask selected players to reconfirm as the deadline approaches — the point of
/// the whole workflow is that this happens two days out, not on the morning.
async fn request_reconfirmations(
    pool: &PgPool,
    push: &PushService,
    email: &EmailService,
) -> anyhow::Result<()> {
    let pending = selection_repo::unconfirmed_needing_reminder(pool).await?;
    for row in &pending {
        let body = format!(
            "You're picked for {} on {}. Confirm in the app so the captain knows.",
            row.title,
            row.start_at.format("%a %-d %b, %H:%M")
        );
        if let Err(e) = push
            .send(
                pool,
                row.user_id,
                "selection_reconfirm",
                "Confirm you're playing",
                &body,
                serde_json::json!({ "event_id": row.event_id }),
            )
            .await
        {
            warn!(error = %e, "reconfirm push failed");
        }
        // Email needs the address; the push path already has the user id.
        // Somebody who registered with a mobile number has no address, and the
        // push notification is how they hear about it.
        if let Ok(Some(user)) = fishers_db::repos::users::find_by_id(pool, row.user_id).await {
            if let Some(address) = user.email.as_deref() {
                if let Err(e) = email
                    .send(address, &format!("Confirm: {}", row.title), &body)
                    .await
                {
                    warn!(error = %e, "reconfirm email failed");
                }
            }
        }
        selection_repo::mark_reminded(pool, row.event_id, row.user_id).await?;
    }
    if !pending.is_empty() {
        info!(count = pending.len(), "reconfirmation reminders sent");
    }
    Ok(())
}

/// Past the drop deadline, the unconfirmed come out and reserves go in — so a
/// captain isn't chasing eleven people the night before.
async fn drop_and_promote(pool: &PgPool, push: &PushService) -> anyhow::Result<()> {
    let affected = selection_repo::drop_unconfirmed(pool).await?;
    for event_id in affected {
        let policy = match sqlx::query_as::<_, (uuid::Uuid,)>(
            "SELECT club_id FROM events WHERE id = $1",
        )
        .bind(event_id)
        .fetch_one(pool)
        .await
        {
            Ok(row) => selection_repo::policy_for_club(pool, row.0).await?,
            Err(e) => {
                warn!(error = %e, "could not load club policy");
                continue;
            }
        };

        let promoted =
            selection_repo::promote_reserves(pool, event_id, policy.confirm_lead_hours).await?;
        for player in &promoted {
            if let Err(e) = push
                .send(
                    pool,
                    player.user_id,
                    "squad_promoted",
                    "You're in",
                    "A place opened up — you're in the squad. Confirm in the app.",
                    serde_json::json!({ "event_id": event_id }),
                )
                .await
            {
                warn!(error = %e, "promotion push failed");
            }
        }
        if !promoted.is_empty() {
            info!(count = promoted.len(), %event_id, "reserves promoted");
        }
    }
    Ok(())
}

/// Chase unpaid match fees on a schedule, capped per club, so the credit
/// controller never keeps a list.
async fn chase_match_fees(
    pool: &PgPool,
    push: &PushService,
    email: &EmailService,
) -> anyhow::Result<()> {
    let owed = selection_repo::fees_due_chasing(pool).await?;
    for row in &owed {
        let amount = fishers_domain::money::fmt_money(row.fee_amount_cents.unwrap_or(0) as i64, &row.fee_currency);
        let body = format!(
            "{amount} match fee for {} on {} is still outstanding. You can pay in the app.",
            row.title,
            row.start_at.format("%-d %b")
        );
        if let Err(e) = push
            .send(
                pool,
                row.user_id,
                "fee_reminder",
                "Match fee due",
                &body,
                serde_json::json!({ "event_id": row.event_id }),
            )
            .await
        {
            warn!(error = %e, "fee push failed");
        }
        if let Some(address) = row.email.as_deref() {
            if let Err(e) = email
                .send(address, &format!("Match fee for {}", row.title), &body)
                .await
            {
                warn!(error = %e, "fee email failed");
            }
        }
        selection_repo::mark_fee_reminded(pool, row.event_id, row.user_id).await?;
    }
    if !owed.is_empty() {
        info!(count = owed.len(), "match fee reminders sent");
    }
    Ok(())
}

/// Keep every weekly series populated for the next 60 days.
///
/// The first version only ever looked at weeks 1–8 from the series' original
/// date, so a Wednesday nets booking quietly stopped appearing eight weeks after
/// it was created. The window now rolls: each series remembers how far it has
/// been expanded and carries on from there.
async fn materialise_recurring(pool: &PgPool) -> anyhow::Result<()> {
    const HORIZON_DAYS: i64 = 60;

    let parents = sqlx::query_as::<_, (uuid::Uuid, chrono::DateTime<Utc>, Option<String>, Option<chrono::DateTime<Utc>>)>(
        r#"
        SELECT id, start_at, recurrence_rule, recurrence_expanded_to
        FROM events
        WHERE recurrence_rule IS NOT NULL
          AND recurrence_parent_id IS NULL
          AND status = 'scheduled'
        "#,
    )
    .fetch_all(pool)
    .await?;

    let horizon = Utc::now() + Duration::days(HORIZON_DAYS);
    let mut created = 0u32;

    for (parent_id, anchor, rule, expanded_to) in parents {
        let Some(rule) = rule else { continue };
        if !rule.to_uppercase().contains("FREQ=WEEKLY") {
            continue;
        }

        // Start from the later of the anchor and wherever we got to last time,
        // and never create a fixture in the past.
        let resume_from = expanded_to.unwrap_or(anchor).max(Utc::now() - Duration::days(1));
        let mut week = 1i64;
        let mut furthest = expanded_to.unwrap_or(anchor);

        loop {
            let next_start = anchor + Duration::weeks(week);
            week += 1;
            if next_start > horizon {
                break;
            }
            // Guard against a runaway loop on a very old anchor.
            if week > 520 {
                warn!(%parent_id, "recurring series is implausibly old; skipping");
                break;
            }
            if next_start <= resume_from {
                continue;
            }

            let inserted = sqlx::query(
                r#"
                INSERT INTO events (
                    club_id, team_id, sport, event_subtype, title, venue_id,
                    start_at, end_at, recurrence_rule, recurrence_parent_id,
                    capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, status, metadata, created_by
                )
                SELECT
                    club_id, team_id, sport, event_subtype, title, venue_id,
                    start_at + ($2::bigint * INTERVAL '1 week'),
                    end_at + ($2::bigint * INTERVAL '1 week'),
                    NULL, id,
                    capacity, fee_amount_cents, fee_currency,
               ticket_price_cents, ticket_capacity, guests_allowed, 'scheduled', metadata, created_by
                FROM events WHERE id = $1
                  AND NOT EXISTS (
                      SELECT 1 FROM events child
                      WHERE child.recurrence_parent_id = $1
                        AND child.start_at = events.start_at + ($2::bigint * INTERVAL '1 week')
                  )
                "#,
            )
            .bind(parent_id)
            .bind(week - 1)
            .execute(pool)
            .await?;

            created += inserted.rows_affected() as u32;
            furthest = furthest.max(next_start);
        }

        sqlx::query("UPDATE events SET recurrence_expanded_to = $2 WHERE id = $1")
            .bind(parent_id)
            .bind(furthest)
            .execute(pool)
            .await?;
    }

    if created > 0 {
        info!(created, "materialised recurring fixture instances");
    }
    Ok(())
}

/// One nudge per player per fixture, 48 hours out. The first version had no
/// sent-marker and re-sent on every five-minute tick.
async fn send_rsvp_reminders(pool: &PgPool, push: &PushService) -> anyhow::Result<()> {
    let rows = sqlx::query_as::<_, (uuid::Uuid, uuid::Uuid, String)>(
        r#"
        SELECT ei.user_id, e.id, e.title
        FROM event_invites ei
        JOIN events e ON e.id = ei.event_id
        WHERE ei.status = 'invited'
          AND ei.rsvp_reminded_at IS NULL
          AND e.start_at BETWEEN NOW() AND NOW() + INTERVAL '48 hours'
          AND e.status = 'scheduled'
        ORDER BY e.start_at
        LIMIT 200
        "#,
    )
    .fetch_all(pool)
    .await?;

    for (user_id, event_id, title) in &rows {
        if let Err(e) = push
            .send(
                pool,
                *user_id,
                "rsvp_reminder",
                "Are you playing?",
                &format!("Let the captain know about {title}."),
                serde_json::json!({ "event_id": event_id }),
            )
            .await
        {
            warn!(error = %e, "rsvp reminder push failed");
            continue;
        }
        sqlx::query(
            "UPDATE event_invites SET rsvp_reminded_at = NOW()
             WHERE event_id = $1 AND user_id = $2",
        )
        .bind(event_id)
        .bind(user_id)
        .execute(pool)
        .await?;
    }

    if !rows.is_empty() {
        info!(count = rows.len(), "rsvp reminders sent");
    }
    Ok(())
}
