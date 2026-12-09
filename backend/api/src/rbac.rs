//! HTTP-layer RBAC helpers — resolve club/team role then check [`Permission`].

use fishers_db::repos::clubs as clubs_repo;
use fishers_db::repos::events as events_repo;
use fishers_db::repos::plans as plans_repo;
use fishers_domain::{club_plan, Permission, PlanFeature, UserRole};
use uuid::Uuid;

use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

pub async fn role_in_club(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
) -> ApiResult<UserRole> {
    clubs_repo::club_role(&state.pool, club_id, user_id)
        .await?
        .ok_or_else(|| ApiError::forbidden("not a club member"))
}

pub async fn require_club_member(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
) -> ApiResult<UserRole> {
    let role = role_in_club(state, club_id, user_id).await?;
    if role.can(Permission::ViewClub) {
        Ok(role)
    } else {
        Err(ApiError::forbidden("not allowed to view this club"))
    }
}

pub async fn require_club_permission(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
    permission: Permission,
) -> ApiResult<UserRole> {
    let role = role_in_club(state, club_id, user_id).await?;
    if role.can(permission) {
        Ok(role)
    } else {
        Err(ApiError::forbidden(format!(
            "{} cannot {} — needs club secretary or captain",
            role.display_name(),
            permission.as_str()
        )))
    }
}

/// Club role, raised by team captaincy when `team_id` is set.
pub async fn require_permission(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
    team_id: Option<Uuid>,
    permission: Permission,
) -> ApiResult<UserRole> {
    let role = clubs_repo::effective_membership_role(&state.pool, club_id, user_id, team_id)
        .await?
        .ok_or_else(|| ApiError::forbidden("not a club member"))?;
    if role.can(permission) {
        Ok(role)
    } else {
        Err(ApiError::forbidden(format!(
            "{} cannot {} — ask a club secretary or captain",
            role.display_name(),
            permission.as_str()
        )))
    }
}

pub async fn require_event_permission(
    state: &AppState,
    event_id: Uuid,
    user_id: Uuid,
    permission: Permission,
) -> ApiResult<(fishers_domain::Event, UserRole)> {
    let event = events_repo::get_event(&state.pool, event_id)
        .await?
        .ok_or_else(|| ApiError::not_found("event not found"))?;
    let role = require_permission(
        state,
        event.club_id,
        user_id,
        event.team_id,
        permission,
    )
    .await?;
    Ok((event, role))
}

/// Who may change or delete a fixture: whoever set it up, while they are still
/// in the club, and anyone who runs fixtures for it — its team's captain, a
/// club captain, the secretary.
///
/// The creator counts on their own. A captain who stands down keeps the
/// fixtures they put in the diary; without that, the person who made the
/// mistake is the one person who cannot fix it.
pub fn may_edit_fixture(role: Option<UserRole>, is_creator: bool) -> bool {
    match role {
        None => false,
        Some(role) => is_creator || role.can(Permission::ManageEvents),
    }
}

/// Whether `user_id` may edit or delete this fixture, for the apps to decide
/// whether to show the buttons at all.
pub async fn can_edit_fixture(
    state: &AppState,
    event: &fishers_domain::Event,
    user_id: Uuid,
) -> ApiResult<bool> {
    let role =
        clubs_repo::effective_membership_role(&state.pool, event.club_id, user_id, event.team_id)
            .await?;
    Ok(may_edit_fixture(role, event.created_by == user_id))
}

/// The fixture, when `user_id` may edit or delete it.
pub async fn require_fixture_editor(
    state: &AppState,
    event_id: Uuid,
    user_id: Uuid,
) -> ApiResult<fishers_domain::Event> {
    let event = events_repo::get_event(&state.pool, event_id)
        .await?
        .ok_or_else(|| ApiError::not_found("event not found"))?;
    if can_edit_fixture(state, &event, user_id).await? {
        Ok(event)
    } else {
        Err(ApiError::forbidden(
            "Only whoever set this fixture up, a captain or the club secretary can change it",
        ))
    }
}

/// Secretary-only actions (manage members / assign captain).
pub async fn require_secretary(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
) -> ApiResult<UserRole> {
    require_club_permission(state, club_id, user_id, Permission::ManageMembers).await
}

/// Captain or secretary — invite to play / selection.
pub async fn require_captain_or_secretary(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
    team_id: Option<Uuid>,
) -> ApiResult<UserRole> {
    require_permission(
        state,
        club_id,
        user_id,
        team_id,
        Permission::InviteToEvent,
    )
    .await
}

/// The Club plan's features: on while the club has the plan, and for everyone
/// on a ring that doesn't sell it yet, so nothing is taken away before there
/// is a way to pay for it. Without the plan the assistant still runs a few
/// times a month, so a club can see what it would be paying for.
pub async fn require_plan(state: &AppState, club_id: Uuid, feature: PlanFeature) -> ApiResult<()> {
    if !state.billing.snapshot().on_sale() {
        return Ok(());
    }
    let row = plans_repo::club_plan(&state.pool, club_id)
        .await?
        .ok_or_else(|| ApiError::not_found("club not found"))?;
    if club_plan(chrono::Utc::now(), row.plan_free_until, row.plan_paid_until, row.status.as_deref()).is_some() {
        return Ok(());
    }
    // ponytail: two runs started in the same second can both take the last
    // free one; a sixth run a month is cheaper than a lock.
    if feature == PlanFeature::Assistant
        && plans_repo::assistant_runs_this_month(&state.pool, club_id).await?
            < fishers_domain::FREE_ASSISTANT_RUNS_A_MONTH
    {
        return Ok(());
    }
    Err(ApiError::payment_required(feature.refusal()))
}

/// Whether somebody may look at the whole system rather than their own clubs:
/// on `PLATFORM_ADMIN_EMAILS` and confirmed. The same rule makes them the
/// secretary of every club (see `clubs_repo::club_role`).
pub async fn is_platform_admin(state: &AppState, user_id: Uuid) -> Result<bool, sqlx::Error> {
    clubs_repo::is_platform_admin(&state.pool, user_id).await
}

/// The gate on every admin endpoint.
///
/// 404 rather than 403 when refused: a 403 confirms the panel is there and
/// that this account is not on the list, which is a fact worth nothing to the
/// person asking and something to an attacker enumerating.
pub async fn require_platform_admin(state: &AppState, user_id: Uuid) -> ApiResult<()> {
    if is_platform_admin(state, user_id).await? {
        return Ok(());
    }
    Err(ApiError::not_found("no such endpoint"))
}

#[cfg(test)]
mod fixture_editor_tests {
    use super::may_edit_fixture;
    use fishers_domain::UserRole;

    #[test]
    fn the_secretary_and_captains_can_edit_any_fixture() {
        for role in [UserRole::SuperAdmin, UserRole::ClubAdmin, UserRole::TeamCaptain] {
            assert!(may_edit_fixture(Some(role), false), "{role:?}");
        }
    }

    #[test]
    fn whoever_set_it_up_can_edit_it_whatever_their_role_now() {
        for role in [UserRole::TeamViceCaptain, UserRole::Member, UserRole::Guest] {
            assert!(may_edit_fixture(Some(role), true), "{role:?}");
        }
    }

    #[test]
    fn other_players_cannot() {
        for role in [UserRole::TeamViceCaptain, UserRole::Member, UserRole::Guest] {
            assert!(!may_edit_fixture(Some(role), false), "{role:?}");
        }
    }

    /// Left the club, or was removed: setting the fixture up once is not a
    /// key to the diary for ever.
    #[test]
    fn nobody_outside_the_club_can_even_if_they_set_it_up() {
        assert!(!may_edit_fixture(None, true));
        assert!(!may_edit_fixture(None, false));
    }
}

/// Who is opening a club's books, and as what.
#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct AccountsAccess {
    pub is_owner: bool,
    pub is_treasurer: bool,
}

/// Changing the books: the same people, and the Club plan. Without the plan
/// the books stay open to read, print and take to the AGM — a club's records
/// are never held back — but nothing new goes in.
pub async fn require_accounts_write(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
) -> ApiResult<AccountsAccess> {
    let access = require_accounts_access(state, club_id, user_id).await?;
    require_plan(state, club_id, PlanFeature::Books).await?;
    Ok(access)
}

/// The club's owner or one of its treasurers — nobody else, whatever their
/// role. A secretary is not a treasurer, and a super admin gets no way in
/// through here. The 403 says so, rather than "not allowed".
pub async fn require_accounts_access(
    state: &AppState,
    club_id: Uuid,
    user_id: Uuid,
) -> ApiResult<AccountsAccess> {
    let (is_owner, is_treasurer) =
        fishers_db::repos::accounts::accounts_access(&state.pool, club_id, user_id)
            .await?
            .ok_or_else(|| ApiError::not_found("club not found"))?;
    if fishers_domain::can_open_accounts(is_owner, is_treasurer) {
        Ok(AccountsAccess { is_owner, is_treasurer })
    } else {
        Err(ApiError::forbidden(
            "Only the club owner or a treasurer can open the accounts",
        )
        .with_code("accounts_forbidden"))
    }
}
