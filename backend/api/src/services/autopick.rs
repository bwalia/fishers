//! The match week on autopilot: for clubs that switch it on, the assistant
//! picks each match's side a set number of hours before the start.
//!
//! What happens next is the club's `selection_autonomy`: `auto_publish`
//! announces the side straight away; `suggest` puts it in the club thread as a
//! proposal the captain publishes with one tap. Either way the captains hear
//! about it. Availability requests, reconfirmations, reserves and fee chasing
//! already run on their own (`fishers_jobs`); this is the step that needed a
//! person.
//!
//! Each fixture is tried once (`events.autopicked_at`), whatever happens, so a
//! failing run is never retried into a bill or a captain's phone.

use fishers_db::repos::{agent as agent_repo, clubs as clubs_repo, events as events_repo, selection as selection_repo};
use fishers_domain::ProposalPayload;
use serde_json::json;
use tracing::{info, warn};
use uuid::Uuid;

use crate::state::AppState;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(600));
        loop {
            interval.tick().await;
            // No model, nothing to do — and nothing claimed, so fixtures are
            // still picked if the key arrives before they start.
            if !state.agent.is_enabled() {
                continue;
            }
            match selection_repo::autopick_due(&state.pool, 20).await {
                Ok(due) => {
                    for event_id in due {
                        if let Err(error) = pick(&state, event_id).await {
                            warn!(%event_id, %error, "autopick failed");
                        }
                    }
                }
                Err(error) => warn!(%error, "could not look for sides to pick"),
            }
        }
    });
}

async fn pick(state: &AppState, event_id: Uuid) -> anyhow::Result<()> {
    if !selection_repo::claim_autopick(&state.pool, event_id).await? {
        return Ok(());
    }
    let Some(event) = events_repo::get_event(&state.pool, event_id).await? else {
        return Ok(());
    };
    // The run is the captain's, as if they had pressed the button: the team's
    // captain first, then the club's secretaries.
    let mut captains = clubs_repo::captain_ids(&state.pool, event.club_id, event.team_id).await?;
    if captains.is_empty() {
        captains = clubs_repo::officers(&state.pool, event.club_id).await?;
    }
    let Some(&requested_by) = captains.first() else {
        return Ok(());
    };

    let (view, run) = match crate::routes::selection::pick_with_assistant(state, &event, requested_by).await {
        Ok(picked) => picked,
        // Out of free runs, no club thread, the club turned selection off:
        // the captain picks as they always have.
        Err(error) => {
            info!(%event_id, error = %error.message, "autopick skipped");
            return Ok(());
        }
    };
    let selected: Vec<Uuid> = view.selected.iter().map(|c| c.user_id).collect();
    if selected.is_empty() {
        return Ok(());
    }

    let (title, body, url) = if view.published {
        (
            format!("Side announced: {}", event.title),
            "The assistant picked the side and told the players. You can still change it.".to_string(),
            format!("/events/{event_id}/selection"),
        )
    } else {
        let Some((run_id, conversation_id)) = run else {
            return Ok(());
        };
        let payload = ProposalPayload {
            user_ids: selected,
            reserves: view.reserves.iter().map(|c| c.user_id).collect(),
            message: view.announcement.clone(),
            publish_selection: true,
            ..Default::default()
        };
        agent_repo::insert_proposal(
            &state.pool,
            run_id,
            conversation_id,
            "squad",
            None,
            Some(event_id),
            serde_json::to_value(&payload)?,
            view.concerns.as_deref().unwrap_or("Picked from availability, form and reliability."),
            view.confidence.as_deref().unwrap_or("medium"),
        )
        .await?;
        (
            format!("Side ready: {}", event.title),
            "The assistant has picked the side. Check it in the club chat and publish it with one tap.".to_string(),
            format!("/chat/{conversation_id}"),
        )
    };
    for captain in captains {
        state.notify_text(captain, "autopick", &title, &body, json!({ "event_id": event_id, "url": url })).await;
    }
    info!(%event_id, published = view.published, "autopick done");
    Ok(())
}
