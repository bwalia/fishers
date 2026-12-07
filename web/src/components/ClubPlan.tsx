"use client";

import { useCallback, useEffect, useState } from "react";
import { api, readErr } from "@/lib/api";
import { Icon } from "@/components/Icon";
import { useT } from "@/lib/i18n/provider";

/// What `GET /clubs/{id}/plan` answers.
export type Plan = {
  for_sale: boolean;
  has_plan: boolean;
  source: "subscription" | "free_period" | null;
  free_until: string;
  features: ("assistant" | "statement_import" | "books")[];
  can_manage: boolean;
  is_officer: boolean;
  assistant_free_left: number | null;
  free_assistant_runs: number;
  intervals: ("month" | "year")[];
  subscription: {
    status: string;
    interval: "month" | "year" | null;
    current_period_end: string | null;
    cancel_at_period_end: boolean;
  } | null;
};

const FEATURE = {
  assistant: "plan.feature_assistant",
  statement_import: "plan.feature_statement_import",
  books: "plan.feature_books",
} as const;

// UK time, wherever the reader is: the free period ends at the end of 31 March
// in the UK, and someone in India reading at 4am on 1 April should still be
// told "31 March", the date the club was promised.
const day = (iso: string | null) =>
  iso
    ? new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "long", year: "numeric", timeZone: "Europe/London" })
    : "";

const DAY = 86_400_000;

/// The club's plan, loaded once for the page's banner and panel. Null on a
/// ring without plans, before it loads, and for an API from before plans.
export function useClubPlan(clubId: string) {
  const [plan, setPlan] = useState<Plan | null>(null);
  const load = useCallback(async () => {
    try {
      setPlan(await api<Plan>("GET", `/clubs/${clubId}/plan`));
    } catch {
      setPlan(null);
    }
  }, [clubId]);
  useEffect(() => {
    void load();
  }, [load]);
  return { plan, reload: load };
}

/// One line at the top of the club page for the people who run it, from 30
/// days before the free period ends: nobody should find out from a button
/// that stopped working.
export function ClubPlanBanner({ plan }: { plan: Plan | null }) {
  const t = useT();
  if (!plan?.for_sale || !plan.is_officer || plan.source === "subscription") return null;
  const ended = !plan.has_plan;
  if (!ended && new Date(plan.free_until).getTime() - Date.now() > 30 * DAY) return null;
  return (
    <p className="notice" role="status">
      {ended ? t("plan.banner_ended") : t("plan.banner_ending", { date: day(plan.free_until) })}{" "}
      <a href="#plan">{t("plan.see")}</a>
    </p>
  );
}

/// The Club plan: what the club has, until when, and — for the secretary —
/// the way to pay. Captains, treasurers and the owner see the same, read-only.
/// Paying is on Stripe's pages; the club becomes paid when Stripe tells the
/// server, so after checkout this looks again shortly. Shows nothing on a ring
/// that doesn't sell the plan, or to ordinary members.
export function ClubPlan({ clubId, plan, reload }: { clubId: string; plan: Plan | null; reload: () => Promise<void> }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);

  useEffect(() => {
    // Back from Stripe: the webhook usually lands within seconds.
    if (new URLSearchParams(window.location.search).get("plan") === "thanks") {
      setNote(t("plan.thanks"));
      const again = setTimeout(() => void reload(), 4000);
      return () => clearTimeout(again);
    }
  }, [reload, t]);

  const go = async (path: string, body?: object) => {
    setBusy(true);
    setNote(null);
    try {
      const { url } = await api<{ url: string }>("POST", `/clubs/${clubId}/plan/${path}`, body);
      window.location.assign(url);
    } catch (err) {
      setNote(readErr(err, t("plan.could_not_open")));
      setBusy(false);
    }
  };

  if (!plan?.for_sale || !plan.is_officer) return null;
  const manage = plan.can_manage;

  const sub = plan.subscription;
  const live = plan.source === "subscription" && sub;
  const interval = sub?.interval === "year" ? t("plan.year") : sub?.interval === "month" ? t("plan.month") : "";
  const free = plan.source === "free_period";

  let status: string;
  if (live && sub.status === "past_due") status = t("plan.past_due");
  else if (live && sub.cancel_at_period_end) status = t("plan.ends", { interval, date: day(sub.current_period_end) });
  else if (live && sub.status === "trialing")
    status = t("plan.first_payment", { interval, date: day(sub.current_period_end) });
  else if (live) status = t("plan.renews", { interval, date: day(sub.current_period_end) });
  // Officers aren't shown the billing details, only that it's paid for.
  else if (plan.source === "subscription") status = t("plan.admin_subscribed");
  else if (free) status = t("plan.free_until", { date: day(plan.free_until) });
  else status = t(manage ? "plan.none" : "plan.app_none");

  return (
    <div className="panel" id="plan">
      <div className="panel-head">
        <h2>{t("plan.title")}</h2>
      </div>
      <p className="muted">{t("plan.intro")}</p>
      <ul>
        {plan.features.map((f) => (
          <li key={f}>{t(FEATURE[f])}</li>
        ))}
      </ul>
      <p className="subtle">{t("plan.never_locked")}</p>
      <p>
        <strong>{status}</strong>
      </p>
      {plan.assistant_free_left !== null && (
        <p>{t("plan.assistant_left", { left: plan.assistant_free_left, total: plan.free_assistant_runs })}</p>
      )}
      {manage && !live && free && <p className="subtle">{t("plan.subscribe_early", { date: day(plan.free_until) })}</p>}
      {!manage && <p className="subtle">{t("plan.officer_note")}</p>}
      {manage && <div style={{ display: "flex", gap: "var(--s2)", flexWrap: "wrap" }}>
        {!live &&
          plan.intervals.map((i) => (
            <button
              key={i}
              className={i === "year" ? "btn primary" : "btn"}
              type="button"
              disabled={busy}
              onClick={() => void go("checkout", { interval: i })}
            >
              {t(i === "year" ? "plan.yearly" : "plan.monthly")}
            </button>
          ))}
        {sub && (
          <button className="btn ghost" type="button" disabled={busy} onClick={() => void go("billing")}>
            <Icon name="link" size={14} /> {t("plan.billing")}
          </button>
        )}
      </div>}
      {note && <p className="muted">{note}</p>}
    </div>
  );
}
