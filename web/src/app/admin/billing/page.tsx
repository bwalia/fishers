"use client";

import { useCallback, useEffect, useId, useState } from "react";
import Link from "next/link";
import { api, money, readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { useT } from "@/lib/i18n/provider";

/// `GET /admin/billing`.
type Billing = {
  currency: string;
  month_amount: number | null;
  year_amount: number | null;
  stripe: {
    key_hint: string;
    account_name: string | null;
    livemode: boolean | null;
    charges_enabled: boolean | null;
    key_usable: boolean;
    prices: boolean;
    billing_page: boolean;
    webhook: boolean;
  } | null;
  vault: boolean;
  problem: string | null;
  bank: { account_name: string; sort_code: string | null; account_number: string | null } | null;
  cards: boolean;
  transfer: boolean;
  for_sale: boolean;
  transfers: {
    id: string;
    club_id: string;
    club_name: string;
    amount: number;
    currency: string;
    reference: string;
    claimed_by_name: string | null;
    claimed_at: string;
  }[];
};

type Code = {
  id: string;
  code: string;
  percent_off: number | null;
  duration: "once" | "repeating" | "forever";
  months: number | null;
  times_redeemed: number;
};

const pounds = (pence: number | null) => (pence === null ? "" : (pence / 100).toFixed(2));

/// "6" or "6.00" to 600; blank to null; anything else to NaN.
const pence = (text: string): number | null => {
  const s = text.trim().replace(/^£/, "");
  if (!s) return null;
  return /^\d+(\.\d{1,2})?$/.test(s) ? Math.round(parseFloat(s) * 100) : NaN;
};

const day = (iso: string) =>
  new Date(iso).toLocaleDateString("en-GB", { day: "numeric", month: "long", timeZone: "Europe/London" });

/// The Club plan's prices and how clubs pay: Stripe set up from one pasted key,
/// a bank account for clubs paying a year by transfer, the transfers waiting to
/// be checked, and promotion codes. For whoever runs the platform.
export default function BillingPage() {
  const t = useT();
  const authed = useRequireAuth();
  const [b, setB] = useState<Billing | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setB(await api<Billing>("GET", "/admin/billing"));
      setError(null);
    } catch (err) {
      setError(readErr(err, t("le.could_not_load_the_system_view")));
    }
  }, [t]);

  useEffect(() => {
    if (authed) void load();
  }, [authed, load]);

  if (!authed) return <main id="main" />;
  if (error)
    return (
      <main id="main" className="adm">
        <div className="panel">
          <h1>{t("billing.title")}</h1>
          <p className="error">{error}</p>
        </div>
      </main>
    );
  if (!b)
    return (
      <main id="main" className="adm">
        <div className="skeleton" style={{ height: 280, borderRadius: "var(--radius)" }} />
      </main>
    );

  const sale = !b.for_sale
    ? t("billing.not_on_sale")
    : b.cards && b.transfer
      ? t("billing.on_sale_both")
      : b.cards
        ? t("billing.on_sale_cards")
        : t("billing.on_sale_transfer");

  return (
    <main id="main" className="adm">
      <header className="adm-head">
        <div>
          <p className="muted">
            <Link href="/admin">{t("rest.system")}</Link>
          </p>
          <h1>{t("billing.title")}</h1>
          <p className="muted">{t("billing.intro")}</p>
        </div>
        <span className={b.for_sale ? "tag" : "tag warn"}>{sale}</span>
      </header>
      <Settings b={b} onSaved={setB} />
      <Transfers transfers={b.transfers} reload={load} />
      <Codes connected={!!b.stripe?.key_usable} />
    </main>
  );
}

function Settings({ b, onSaved }: { b: Billing; onSaved: (b: Billing) => void }) {
  const t = useT();
  const id = useId();
  const [month, setMonth] = useState(pounds(b.month_amount));
  const [year, setYear] = useState(pounds(b.year_amount));
  const needKey = !b.stripe || !b.stripe.key_usable;
  const [changingKey, setChangingKey] = useState(false);
  const [key, setKey] = useState("");
  const [offerBank, setOfferBank] = useState(!!b.bank);
  const [name, setName] = useState(b.bank?.account_name ?? "");
  const [sort, setSort] = useState(b.bank?.sort_code ?? "");
  const [number, setNumber] = useState(b.bank?.account_number ?? "");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState<string | null>(null);
  const [formError, setFormError] = useState<string | null>(null);

  const save = async () => {
    setNote(null);
    setFormError(null);
    const m = pence(month);
    const y = pence(year);
    if (Number.isNaN(m) || Number.isNaN(y)) return setFormError(t("billing.price_hint"));
    if (offerBank && y === null) return setFormError(t("billing.transfer_needs_year"));
    setBusy(true);
    try {
      const next = await api<Billing>("PUT", "/admin/billing", {
        secret_key: (needKey || changingKey) && key.trim() ? key.trim() : undefined,
        month_amount: m,
        year_amount: y,
        bank: offerBank ? { account_name: name, sort_code: sort, account_number: number } : null,
      });
      setKey("");
      setChangingKey(false);
      onSaved(next);
      setNote(next.problem ? t("billing.problem", { problem: next.problem }) : t("billing.saved"));
    } catch (err) {
      setFormError(readErr(err, t("plan.could_not_open")));
    } finally {
      setBusy(false);
    }
  };

  const s = b.stripe;
  const step = (done: boolean, label: string) => (
    <li className={done ? "ok" : "bad"}>
      <span aria-hidden="true">{done ? "✓" : "✗"}</span>
      <span>
        {label}: {done ? t("billing.step_done") : t("billing.step_missing")}
      </span>
    </li>
  );

  return (
    <form
      className="adm"
      noValidate
      onSubmit={(e) => {
        e.preventDefault();
        void save();
      }}
    >
      <section className="panel" aria-labelledby={`${id}-prices`}>
        <h2 id={`${id}-prices`}>{t("billing.prices")}</h2>
        <div className="setup-fields">
          <label htmlFor={`${id}-month`}>
            <span>{t("billing.month")}</span>
            <input id={`${id}-month`} inputMode="decimal" value={month} placeholder="6.00" onChange={(e) => setMonth(e.target.value)} />
          </label>
          <label htmlFor={`${id}-year`}>
            <span>{t("billing.year")}</span>
            <input id={`${id}-year`} inputMode="decimal" value={year} placeholder="60.00" onChange={(e) => setYear(e.target.value)} />
          </label>
        </div>
        <p className="subtle">{t("billing.price_hint")}</p>
        <p className="subtle">{t("billing.yearly_tip")}</p>
        <p className="subtle">{t("billing.price_change_note")}</p>
      </section>

      <section className="panel" aria-labelledby={`${id}-stripe`}>
        <h2 id={`${id}-stripe`}>{t("billing.stripe")}</h2>
        {s && (
          <>
            <p>
              <strong>{s.account_name ? t("billing.connected", { name: s.account_name }) : t("billing.connected_unnamed")}</strong>{" "}
              <span className={s.livemode ? "tag" : "tag warn"}>{s.livemode ? t("billing.live") : t("billing.test")}</span>
            </p>
            <p className="muted">{t("billing.key_hint", { hint: s.key_hint })}</p>
            {!s.key_usable && <p className="pay-warn" role="note">{t("billing.key_lost")}</p>}
            {s.livemode && s.charges_enabled === false && <p className="pay-warn" role="note">{t("billing.not_verified")}</p>}
            <ul className="bill-steps">
              {step(s.prices, t("billing.step_prices"))}
              {step(s.billing_page, t("billing.step_billing_page"))}
              {step(s.webhook, t("billing.step_webhook"))}
            </ul>
          </>
        )}
        {b.vault && <p className="muted">{t("billing.vault")}</p>}
        {(needKey || changingKey) ? (
          <>
            <p className="subtle">{t("billing.stripe_how")}</p>
            <div className="setup-fields">
              <label htmlFor={`${id}-key`}>
                <span>{t("billing.secret_key")}</span>
                <input
                  id={`${id}-key`}
                  type="password"
                  autoComplete="off"
                  spellCheck={false}
                  value={key}
                  placeholder="sk_live_…"
                  onChange={(e) => setKey(e.target.value)}
                />
              </label>
            </div>
            {changingKey && (
              <button className="btn ghost" type="button" onClick={() => (setChangingKey(false), setKey(""))}>
                {t("billing.keep_key")}
              </button>
            )}
          </>
        ) : (
          <button className="btn ghost" type="button" onClick={() => setChangingKey(true)}>
            {t("billing.change_key")}
          </button>
        )}
      </section>

      <section className="panel" aria-labelledby={`${id}-bank`}>
        <h2 id={`${id}-bank`}>{t("billing.bank")}</h2>
        <p className="subtle">{t("billing.bank_how")}</p>
        <label className="check-row">
          <input type="checkbox" checked={offerBank} onChange={(e) => setOfferBank(e.target.checked)} />
          <span>
            <strong>{t("billing.offer_transfer")}</strong>
          </span>
        </label>
        {offerBank && (
          <div className="setup-fields">
            <label htmlFor={`${id}-name`}>
              <span>{t("billing.account_name")}</span>
              <input id={`${id}-name`} maxLength={70} autoComplete="off" value={name} onChange={(e) => setName(e.target.value)} />
            </label>
            <label htmlFor={`${id}-sort`}>
              <span>{t("pay.sort_code")}</span>
              <input id={`${id}-sort`} inputMode="numeric" maxLength={8} autoComplete="off" placeholder="12-34-56" value={sort} onChange={(e) => setSort(e.target.value)} />
            </label>
            <label htmlFor={`${id}-number`}>
              <span>{t("pay.account_number")}</span>
              <input id={`${id}-number`} inputMode="numeric" maxLength={10} autoComplete="off" value={number} onChange={(e) => setNumber(e.target.value)} />
            </label>
          </div>
        )}
      </section>

      <div className="field-row">
        <button className="btn primary" type="submit" disabled={busy}>
          {busy ? t("billing.saving") : t("billing.save")}
        </button>
      </div>
      {formError && <p className="error" role="alert">{formError}</p>}
      {note && <p role="status">{note}</p>}
      {!note && b.problem && <p className="error">{t("billing.problem", { problem: b.problem })}</p>}
    </form>
  );
}

function Transfers({ transfers, reload }: { transfers: Billing["transfers"]; reload: () => Promise<void> }) {
  const t = useT();
  const [busy, setBusy] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const decide = async (id: string, received: boolean) => {
    setBusy(id);
    setError(null);
    try {
      await api("POST", `/admin/plan-transfers/${id}/${received ? "received" : "not-received"}`);
      await reload();
    } catch (err) {
      setError(readErr(err, t("plan.could_not_open")));
    } finally {
      setBusy(null);
    }
  };
  return (
    <section className="panel">
      <h2>{t("billing.transfers")}</h2>
      {transfers.length === 0 ? (
        <p className="muted">{t("billing.no_transfers")}</p>
      ) : (
        <>
          <p className="subtle">{t("billing.transfers_how")}</p>
          <ul className="bill-list">
            {transfers.map((x) => (
              <li key={x.id}>
                <span>
                  <strong>
                    <Link href={`/clubs/${x.club_id}`}>{x.club_name}</Link>
                  </strong>
                  <br />
                  {t("billing.transfer_line", {
                    amount: money(x.amount, x.currency.toUpperCase()),
                    reference: x.reference,
                    date: day(x.claimed_at),
                  })}
                  {x.claimed_by_name && <span className="muted"> · {t("billing.transfer_by", { name: x.claimed_by_name })}</span>}
                </span>
                <button className="btn primary" type="button" disabled={busy !== null} onClick={() => void decide(x.id, true)}>
                  {t("billing.received")}
                </button>
                <button className="btn" type="button" disabled={busy !== null} onClick={() => void decide(x.id, false)}>
                  {t("billing.not_received")}
                </button>
              </li>
            ))}
          </ul>
        </>
      )}
      {error && <p className="error" role="alert">{error}</p>}
    </section>
  );
}

function Codes({ connected }: { connected: boolean }) {
  const t = useT();
  const id = useId();
  const [codes, setCodes] = useState<Code[] | null>(null);
  const [code, setCode] = useState("");
  const [percent, setPercent] = useState("50");
  const [lasts, setLasts] = useState<"once" | "months" | "forever">("once");
  const [months, setMonths] = useState("3");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setCodes(await api<Code[]>("GET", "/admin/billing/codes"));
    } catch (err) {
      setError(readErr(err, t("plan.could_not_open")));
    }
  }, [t]);

  useEffect(() => {
    if (connected) void load();
  }, [connected, load]);

  const run = async (f: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    try {
      await f();
      await load();
    } catch (err) {
      setError(readErr(err, t("plan.could_not_open")));
    } finally {
      setBusy(false);
    }
  };

  const length = (c: Code) =>
    c.duration === "forever"
      ? t("billing.code_forever")
      : c.duration === "repeating" && c.months
        ? t("billing.code_months", { n: c.months, count: c.months })
        : t("billing.code_once");

  return (
    <section className="panel" aria-labelledby={`${id}-codes`}>
      <h2 id={`${id}-codes`}>{t("billing.codes")}</h2>
      {!connected ? (
        <p className="muted">{t("billing.codes_need_stripe")}</p>
      ) : (
        <>
          <p className="subtle">{t("billing.codes_how")}</p>
          {codes && codes.length === 0 && <p className="muted">{t("billing.no_codes")}</p>}
          {codes && codes.length > 0 && (
            <ul className="bill-list">
              {codes.map((c) => (
                <li key={c.id}>
                  <span>
                    <strong>{c.code}</strong> · {t("billing.code_off", { percent: c.percent_off ?? 0 })}, {length(c)} ·{" "}
                    <span className="muted">{t("billing.code_used", { n: c.times_redeemed, count: c.times_redeemed })}</span>
                  </span>
                  <button
                    className="btn"
                    type="button"
                    disabled={busy}
                    onClick={() => void run(() => api("DELETE", `/admin/billing/codes/${c.id}`))}
                  >
                    {t("billing.end_code")}
                  </button>
                </li>
              ))}
            </ul>
          )}
          <form
            noValidate
            onSubmit={(e) => {
              e.preventDefault();
              void run(async () => {
                await api("POST", "/admin/billing/codes", {
                  code,
                  percent_off: Number(percent),
                  duration: lasts,
                  months: lasts === "months" ? Number(months) : null,
                });
                setCode("");
              });
            }}
          >
            <div className="setup-fields">
              <label htmlFor={`${id}-code`}>
                <span>{t("billing.code")}</span>
                <input
                  id={`${id}-code`}
                  maxLength={20}
                  autoComplete="off"
                  placeholder="FOUNDING50"
                  value={code}
                  onChange={(e) => setCode(e.target.value.toUpperCase())}
                />
              </label>
              <label htmlFor={`${id}-percent`}>
                <span>{t("billing.percent_off")}</span>
                <input id={`${id}-percent`} inputMode="numeric" maxLength={3} value={percent} onChange={(e) => setPercent(e.target.value)} />
              </label>
              <label htmlFor={`${id}-lasts`}>
                <span>{t("billing.lasts")}</span>
                <select id={`${id}-lasts`} value={lasts} onChange={(e) => setLasts(e.target.value as typeof lasts)}>
                  <option value="once">{t("billing.lasts_once")}</option>
                  <option value="months">{t("billing.lasts_months")}</option>
                  <option value="forever">{t("billing.lasts_forever")}</option>
                </select>
              </label>
              {lasts === "months" && (
                <label htmlFor={`${id}-months`}>
                  <span>{t("billing.months")}</span>
                  <input id={`${id}-months`} inputMode="numeric" maxLength={2} value={months} onChange={(e) => setMonths(e.target.value)} />
                </label>
              )}
            </div>
            <div className="field-row">
              <button className="btn" type="submit" disabled={busy || !code.trim()}>
                {t("billing.add_code")}
              </button>
            </div>
          </form>
        </>
      )}
      {error && <p className="error" role="alert">{error}</p>}
    </section>
  );
}
