"use client";

import { useCallback, useEffect, useState } from "react";
import { api, money, readErr } from "@/lib/api";
import { Icon } from "@/components/Icon";
import { PayRow } from "@/components/PayDetails";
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
  /// Card intervals on sale.
  intervals: ("month" | "year")[];
  /// Pence, when the admin page set them; absent from older servers.
  prices?: { currency: string; month: number | null; year: number | null };
  /// The club's year was paid by bank transfer. The server reports it as a
  /// yearly subscription that ends, for the apps; this says what it really is.
  by_transfer?: boolean;
  /// The secretary's: how to pay a year by bank transfer, when offered.
  transfer?: {
    amount: number;
    currency: string;
    account_name: string;
    sort_code: string;
    account_number: string;
    reference: string;
    waiting_since: string | null;
  } | null;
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
  const byTransfer = !!plan.by_transfer;
  const live = plan.source === "subscription" && sub && !byTransfer;
  const interval = sub?.interval === "year" ? t("plan.year") : sub?.interval === "month" ? t("plan.month") : "";
  const free = plan.source === "free_period";

  let status: string;
  if (byTransfer) status = sub ? t("plan.paid_until", { date: day(sub.current_period_end) }) : t("plan.admin_by_transfer");
  else if (live && sub.status === "past_due") status = t("plan.past_due");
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
      {manage && !live && <PriceLine prices={plan.prices} intervals={plan.intervals} transfer={!!plan.transfer} />}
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
        {live && (
          <button className="btn ghost" type="button" disabled={busy} onClick={() => void go("billing")}>
            <Icon name="link" size={14} /> {t("plan.billing")}
          </button>
        )}
      </div>}
      {manage && !live && plan.transfer && (
        <Transfer clubId={clubId} offer={plan.transfer} again={byTransfer} reload={reload} />
      )}
      {note && <p className="muted">{note}</p>}
    </div>
  );
}

/// "£6 a month · £60 a year (2 months free)". Yearly is the better deal for
/// the club and for us: one card fee a year instead of twelve.
function PriceLine({
  prices,
  intervals,
  transfer,
}: {
  prices: Plan["prices"];
  intervals: Plan["intervals"];
  transfer: boolean;
}) {
  const t = useT();
  if (!prices) return null;
  const cur = prices.currency.toUpperCase();
  const month = intervals.includes("month") ? prices.month : null;
  const year = intervals.includes("year") || transfer ? prices.year : null;
  if (month === null && year === null) return null;
  const free = month && year ? Math.floor(12 - year / month) : 0;
  const parts = [
    month !== null && t("plan.price_month", { amount: money(month, cur) }),
    year !== null &&
      t("plan.price_year", { amount: money(year, cur) }) +
        (free >= 1 ? ` (${t("plan.months_free", { n: free, count: free })})` : ""),
  ].filter(Boolean);
  return <p>{parts.join(" · ")}</p>;
}

/// A year by bank transfer: the account, the club's reference, and a button
/// to say it's gone. The platform admin confirms it arrived.
function Transfer({
  clubId,
  offer,
  again,
  reload,
}: {
  clubId: string;
  offer: NonNullable<Plan["transfer"]>;
  again: boolean;
  reload: () => Promise<void>;
}) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const amount = money(offer.amount, offer.currency.toUpperCase());
  const sent = async () => {
    setBusy(true);
    setError(null);
    try {
      await api("POST", `/clubs/${clubId}/plan/transfer`);
      await reload();
    } catch (err) {
      setError(readErr(err, t("plan.could_not_open")));
    } finally {
      setBusy(false);
    }
  };
  const body = (
    <>
      <p className="muted">{t("plan.transfer_intro", { amount })}</p>
      <dl className="pay-details pay-rows">
        <PayRow term={t("pw2.row_name")} value={offer.account_name} what={t("pw2.what_name")} />
        <PayRow
          term={t("pay.sort_code")}
          value={offer.sort_code}
          copy={offer.sort_code.replace(/\D/g, "")}
          what={t("pw2.what_sort_code")}
        />
        <PayRow term={t("pay.account_number")} value={offer.account_number} what={t("pw2.what_account_number")} />
        <PayRow term={t("pw2.row_reference")} value={offer.reference} what={t("pw2.what_reference")} />
        <PayRow
          term={t("plan.row_amount")}
          value={amount}
          copy={(offer.amount / 100).toFixed(2)}
          what={t("plan.what_amount")}
        />
      </dl>
      {offer.waiting_since ? (
        <p role="status">
          <strong>{t("plan.transfer_waiting", { date: day(offer.waiting_since) })}</strong>
        </p>
      ) : (
        <button className="btn" type="button" disabled={busy} onClick={() => void sent()}>
          {t("plan.transfer_sent")}
        </button>
      )}
      {error && <p className="error" role="alert">{error}</p>}
    </>
  );
  // Already paid up: the details for next year stay folded away until wanted,
  // unless a payment is waiting to be confirmed.
  if (again && !offer.waiting_since)
    return (
      <details className="plan-transfer">
        <summary>{t("plan.transfer_again_title")}</summary>
        {body}
      </details>
    );
  return (
    <section className="plan-transfer" aria-labelledby={`plan-transfer-${clubId}`}>
      <h3 id={`plan-transfer-${clubId}`}>{t(again ? "plan.transfer_again_title" : "plan.transfer_title")}</h3>
      {body}
    </section>
  );
}
