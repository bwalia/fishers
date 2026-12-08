//! The Club plan: what a club pays for, and whether it has it right now.
//!
//! Running the club's cricket is free: fixtures, availability, selection,
//! scoring, stats, teams, join links and collecting fees by bank transfer.
//! The plan adds the tools that do a treasurer's work for them, and the AI
//! assistant, which costs us every time it runs.

use chrono::{DateTime, Utc};
use serde::Serialize;

/// The features that come with the Club plan. Everything else is free.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanFeature {
    /// Reading a thread and proposing what to do; picking the side for you.
    Assistant,
    /// A bank statement read and matched against what people owe.
    StatementImport,
    /// The club's books: periods, reports, debts, stock.
    Books,
}

impl PlanFeature {
    pub const ALL: [PlanFeature; 3] = [Self::Assistant, Self::StatementImport, Self::Books];

    /// What a person reads when their club doesn't have the plan.
    pub fn refusal(self) -> &'static str {
        match self {
            Self::Assistant => "This month's free assistant runs are used up. The Club plan has no limit.",
            Self::StatementImport => "Statement import is part of the Club plan.",
            // Only writing is held back: a club never loses sight of its own records.
            Self::Books => "The books are read-only without the Club plan. Everything already recorded is still here.",
        }
    }
}

/// Assistant runs a club without the plan gets each calendar month, so every
/// club can see what it does before anyone is asked to pay for it.
pub const FREE_ASSISTANT_RUNS_A_MONTH: i64 = 5;

/// Days before the free period ends that the people who run the club are
/// told, and 0 for "it has ended".
const REMINDER_DAYS: [i32; 4] = [30, 14, 3, 0];

/// Whole days left in the free period: 1 for anything up to a day, 0 once it
/// has ended, negative after that.
pub fn days_left(now: DateTime<Utc>, free_until: DateTime<Utc>) -> i64 {
    let secs = (free_until - now).num_seconds();
    if secs > 0 { (secs + 86_399) / 86_400 } else { secs / 86_400 }
}

/// Which warning is due, if any: the nearest one the club has reached and not
/// yet been sent. Skipped ones are not sent late — a club first seen with 10
/// days left hears "14", not "30" and then "14".
///
/// A new club's 30-day trial gets no "30 days left" on its first day, and
/// nobody hears "it has ended" more than a week after the fact.
pub fn reminder_due(days_left: i64, free_days: i64, sent: Option<i32>) -> Option<i32> {
    if days_left < -7 {
        return None;
    }
    let due = REMINDER_DAYS
        .into_iter()
        .filter(|&d| days_left <= d as i64 && !(d == 30 && free_days <= 31))
        .min()?;
    match sent {
        Some(s) if s <= due => None,
        _ => Some(due),
    }
}

/// Why a club has the plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanSource {
    Subscription,
    /// A year paid by bank transfer, confirmed by the admin.
    Paid,
    /// The founding period, or a new club's first 30 days.
    FreePeriod,
}

/// Stripe statuses that keep the plan on. `past_due` included: Stripe is still
/// retrying the card, and a club should not lose its books over a card that
/// expired last week. It ends when Stripe gives up and says `canceled`/`unpaid`.
fn subscription_is_live(status: &str) -> bool {
    matches!(status, "active" | "trialing" | "past_due")
}

/// Whether the club has the plan, and why. A subscription wins over a paid
/// year, and both over the free period, so a club that paid early sees that it has.
pub fn club_plan(
    now: DateTime<Utc>,
    free_until: DateTime<Utc>,
    paid_until: Option<DateTime<Utc>>,
    subscription_status: Option<&str>,
) -> Option<PlanSource> {
    if subscription_status.is_some_and(subscription_is_live) {
        Some(PlanSource::Subscription)
    } else if paid_until.is_some_and(|p| now < p) {
        Some(PlanSource::Paid)
    } else if now < free_until {
        Some(PlanSource::FreePeriod)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    fn now() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2027, 5, 1, 12, 0, 0).unwrap()
    }

    #[test]
    fn inside_the_free_period_the_club_has_the_plan() {
        assert_eq!(club_plan(now(), now() + Duration::days(3), None, None), Some(PlanSource::FreePeriod));
    }

    #[test]
    fn after_the_free_period_without_a_subscription_it_does_not() {
        assert_eq!(club_plan(now(), now() - Duration::seconds(1), None, None), None);
        assert_eq!(club_plan(now(), now(), None, None), None);
    }

    #[test]
    fn a_live_subscription_gives_the_plan_whatever_the_date() {
        let ended = now() - Duration::days(90);
        for status in ["active", "trialing", "past_due"] {
            assert_eq!(club_plan(now(), ended, None, Some(status)), Some(PlanSource::Subscription), "{status}");
        }
    }

    #[test]
    fn a_dead_subscription_falls_back_to_the_free_period() {
        let ended = now() - Duration::days(1);
        for status in ["canceled", "unpaid", "incomplete", "incomplete_expired", "paused"] {
            assert_eq!(club_plan(now(), ended, None, Some(status)), None, "{status}");
            assert_eq!(
                club_plan(now(), now() + Duration::days(1), None, Some(status)),
                Some(PlanSource::FreePeriod),
                "{status}"
            );
        }
    }

    #[test]
    fn days_left_rounds_up_until_the_end_and_is_zero_after() {
        assert_eq!(days_left(now(), now() + Duration::hours(1)), 1);
        assert_eq!(days_left(now(), now() + Duration::days(30)), 30);
        assert_eq!(days_left(now(), now() + Duration::days(30) + Duration::hours(1)), 31);
        assert_eq!(days_left(now(), now()), 0);
        assert_eq!(days_left(now(), now() - Duration::hours(5)), 0);
        assert_eq!(days_left(now(), now() - Duration::days(2)), -2);
    }

    #[test]
    fn warnings_go_at_30_14_3_and_the_end_once_each() {
        let founding = 120;
        assert_eq!(reminder_due(31, founding, None), None);
        assert_eq!(reminder_due(30, founding, None), Some(30));
        assert_eq!(reminder_due(20, founding, Some(30)), None);
        assert_eq!(reminder_due(14, founding, Some(30)), Some(14));
        assert_eq!(reminder_due(3, founding, Some(14)), Some(3));
        assert_eq!(reminder_due(1, founding, Some(3)), None);
        assert_eq!(reminder_due(0, founding, Some(3)), Some(0));
        assert_eq!(reminder_due(-2, founding, Some(0)), None);
    }

    #[test]
    fn a_late_start_gets_the_nearest_warning_not_all_of_them() {
        assert_eq!(reminder_due(10, 120, None), Some(14));
        assert_eq!(reminder_due(-3, 120, None), Some(0));
        assert_eq!(reminder_due(-8, 120, None), None);
    }

    #[test]
    fn a_new_clubs_trial_is_not_warned_on_its_first_day() {
        assert_eq!(reminder_due(30, 30, None), None);
        assert_eq!(reminder_due(14, 30, None), Some(14));
    }

    #[test]
    fn subscribing_inside_the_free_period_shows_as_subscribed() {
        assert_eq!(
            club_plan(now(), now() + Duration::days(20), None, Some("trialing")),
            Some(PlanSource::Subscription)
        );
    }

    #[test]
    fn a_paid_year_counts_until_it_ends_and_a_live_subscription_still_wins() {
        let ended = now() - Duration::days(1);
        let paid = Some(now() + Duration::days(200));
        assert_eq!(club_plan(now(), ended, paid, None), Some(PlanSource::Paid));
        assert_eq!(club_plan(now(), ended, Some(ended), Some("canceled")), None);
        // Paid early, inside the free period: the payment is what they see.
        assert_eq!(club_plan(now(), now() + Duration::days(9), paid, None), Some(PlanSource::Paid));
        // Subscribed by card to start after the paid year.
        assert_eq!(club_plan(now(), ended, paid, Some("trialing")), Some(PlanSource::Subscription));
    }
}
