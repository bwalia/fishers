"use client";

/// Card payments for one club: connect the club's own Stripe account so that
/// tickets and entry fees paid by card go straight to the club.
///
/// Website only, like every payment here. The apps show this status read
/// only and send the secretary here to change it. The secretary connects on
/// Stripe's own page; we never see the club's bank details or Stripe login,
/// and keep only the account id. See docs/STRIPE_CARD_PAYMENTS_PLAN.md §4.

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { useParams } from "next/navigation";
import { api, isForbidden, readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { useT } from "@/lib/i18n/provider";
import OwnKeyPanel, { type OwnKey } from "./OwnKeyPanel";

type Status = {
  state: "connected" | "needs_details" | "not_connected";
  account_name: string | null;
  connected_at: string | null;
  cards_enabled: boolean;
  platform_cards: boolean;
  can_manage: boolean;
  dashboard_url: string | null;
  mode?: "own_key" | "connect" | "none";
  own_key?: OwnKey | null;
};

export default function CardPaymentsPage() {
  const t = useT();
  const authed = useRequireAuth();
  const { id: clubId } = useParams<{ id: string }>();
  const [status, setStatus] = useState<Status | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [forbidden, setForbidden] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);
  const [confirming, setConfirming] = useState(false);

  const load = useCallback(async () => {
    if (!authed || !clubId) return;
    try {
      // Ask Stripe how the account is now rather than wait for its webhook,
      // so the secretary sees the result straight away: when they come back
      // from Stripe's page, and whenever the account still waits on details.
      // Stripe may have finished checking since; a reload should show that.
      const url = new URL(window.location.href);
      const back = url.searchParams.get("stripe");
      if (back) {
        url.searchParams.delete("stripe");
        window.history.replaceState({}, "", url.toString());
      }
      const s = await api<Status>("GET", `/clubs/${clubId}/stripe`);
      const recheck = back ? s.state !== "not_connected" : s.state === "needs_details";
      if (s.can_manage && recheck) {
        setStatus(await api<Status>("POST", `/clubs/${clubId}/stripe/refresh`, {}));
      } else {
        setStatus(s);
      }
      setError(null);
    } catch (err) {
      if (isForbidden(err)) setForbidden(true);
      else setError(readErr(err, t("cardpay.could_not_load")));
    }
  }, [authed, clubId, t]);

  useEffect(() => {
    load();
  }, [load]);

  const connect = async () => {
    setBusy("connect");
    setError(null);
    try {
      const out = await api<{ url: string }>("POST", `/clubs/${clubId}/stripe/connect`, {
        return_to: window.location.origin,
      });
      window.location.assign(out.url);
    } catch (err) {
      setError(readErr(err, t("cardpay.could_not_connect")));
      setBusy(null);
    }
  };

  const disconnect = async () => {
    setBusy("disconnect");
    setError(null);
    try {
      setStatus(await api<Status>("POST", `/clubs/${clubId}/stripe/disconnect`, {}));
      setConfirming(false);
    } catch (err) {
      setError(readErr(err, t("cardpay.could_not_disconnect")));
    } finally {
      setBusy(null);
    }
  };

  if (forbidden) {
    return (
      <main id="main" className="page">
        <h1>{t("stripe.title")}</h1>
        <p className="muted">{t("cardpay.members_only")}</p>
      </main>
    );
  }

  const line =
    status?.state === "connected"
      ? status.account_name
        ? t("stripe.connected", { name: status.account_name })
        : t("stripe.connected_unnamed")
      : status?.state === "needs_details"
        ? t("stripe.needs_details")
        : t("stripe.not_connected");
  const tone = status?.state === "connected" ? "tag" : status?.state === "needs_details" ? "tag gold" : "tag grey";

  return (
    <main id="main" className="page">
      <p className="muted">
        <Link href={`/clubs/${clubId}`}>{t("cardpay.back_to_club")}</Link>
      </p>
      <h1>{t("stripe.title")}</h1>
      <p className="muted">{t("cardpay.intro")}</p>
      {error && <p className="error" role="alert">{error}</p>}
      {!status && !error && <div className="skeleton" style={{ height: 120 }} />}

      {status?.own_key && (
        <OwnKeyPanel
          clubId={clubId}
          ownKey={status.own_key}
          canManage={status.can_manage}
          onChanged={load}
        />
      )}

      {status && status.mode !== "own_key" && (
        <section className="panel" data-testid="card-payments-status">
          {status.own_key?.available && <h2>{t("ownkey.or_connect")}</h2>}
          <p>
            <span className={tone} data-state={status.state}>{line}</span>
          </p>
          {!status.platform_cards && <p className="subtle">{t("cardpay.platform_off")}</p>}
          {status.state === "needs_details" && <p className="subtle">{t("cardpay.needs_details_help")}</p>}
          {!status.can_manage && <p className="subtle">{t("cardpay.secretary_only")}</p>}

          {status.can_manage && status.platform_cards && (
            <div className="field-row" style={{ marginTop: "var(--s4)" }}>
              {status.state !== "connected" && (
                <button className="btn primary" type="button" disabled={busy !== null} onClick={connect}>
                  {busy === "connect"
                    ? t("le.taking_you_to_stripe")
                    : status.state === "needs_details"
                      ? t("cardpay.finish_setup")
                      : t("cardpay.connect")}
                </button>
              )}
              {status.dashboard_url && (
                <a className="btn" href={status.dashboard_url} target="_blank" rel="noopener noreferrer">
                  {t("cardpay.open_dashboard")}
                </a>
              )}
            </div>
          )}

          {status.can_manage && status.state !== "not_connected" && (
            <div style={{ marginTop: "var(--s4)" }}>
              {confirming ? (
                <div className="field-row">
                  <span>{t("cardpay.disconnect_confirm")}</span>
                  <button className="btn danger" type="button" disabled={busy !== null} onClick={disconnect}>
                    {busy === "disconnect" ? t("cardpay.disconnecting") : t("cardpay.disconnect")}
                  </button>
                  <button className="btn" type="button" onClick={() => setConfirming(false)}>
                    {t("cardpay.keep")}
                  </button>
                </div>
              ) : (
                <button className="btn ghost sm" type="button" onClick={() => setConfirming(true)}>
                  {t("cardpay.disconnect")}
                </button>
              )}
            </div>
          )}
        </section>
      )}

      <section className="panel">
        <h2>{t("cardpay.how_title")}</h2>
        <ul>
          <li>{t("cardpay.how_direct")}</li>
          <li>{t("cardpay.how_private")}</li>
          <li>{t("cardpay.how_refunds")}</li>
          <li>{t("cardpay.how_bank_transfer")}</li>
        </ul>
      </section>
    </main>
  );
}
