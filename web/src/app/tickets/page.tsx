"use client";

/// My tickets: everything the signed-in person has to pay, and what they
/// already have.
///
/// The iPhone and Android apps never take payment. On an unpaid ticket or
/// entry fee they say "pay on the website, from My tickets", and this is that
/// page. It lists; paying happens on each item's own page, which already
/// knows how to send someone to Stripe and wait for them to come back.

import { useEffect, useState } from "react";
import Link from "next/link";
import { api, money, readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { useT } from "@/lib/i18n/provider";

type Due = {
  kind: "ticket" | "entry";
  id: string;
  title: string;
  club_name: string | null;
  starts_at: string | null;
  amount_cents: number;
  currency: string;
  paid: boolean;
  path: string;
};

export default function MyTicketsPage() {
  const t = useT();
  const authed = useRequireAuth();
  const [items, setItems] = useState<Due[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!authed) return;
    api<{ items: Due[] }>("GET", "/me/payments-due")
      .then((r) => setItems(r.items))
      .catch((err) => setError(readErr(err, t("tix.could_not_load"))));
  }, [authed, t]);

  const unpaid = items?.filter((i) => !i.paid) ?? [];
  const paid = items?.filter((i) => i.paid) ?? [];

  return (
    <main id="main" className="page">
      <h1>{t("tix.title")}</h1>
      <p className="muted">{t("tix.intro")}</p>
      {error && <p className="error">{error}</p>}
      {!items && !error && <p className="muted">{t("tix.loading")}</p>}
      {items && items.length === 0 && <p className="muted">{t("tix.nothing")}</p>}

      {unpaid.length > 0 && (
        <section className="panel" data-testid="tickets-unpaid">
          <h2>{t("tix.to_pay")}</h2>
          <ul className="plain-list">
            {unpaid.map((i) => (
              <Row key={`${i.kind}:${i.id}`} item={i} />
            ))}
          </ul>
        </section>
      )}

      {paid.length > 0 && (
        <section className="panel" data-testid="tickets-paid">
          <h2>{t("tix.paid")}</h2>
          <ul className="plain-list">
            {paid.map((i) => (
              <Row key={`${i.kind}:${i.id}`} item={i} />
            ))}
          </ul>
        </section>
      )}
    </main>
  );
}

function Row({ item }: { item: Due }) {
  const t = useT();
  const when = item.starts_at
    ? new Date(item.starts_at).toLocaleDateString(undefined, { day: "numeric", month: "short", year: "numeric" })
    : null;
  return (
    <li className="field-row" style={{ justifyContent: "space-between", padding: "var(--s2) 0" }}>
      <div>
        <strong>{item.title}</strong>
        <div className="subtle">
          {[item.kind === "entry" ? t("tix.entry_fee") : t("tix.ticket"), item.club_name, when]
            .filter(Boolean)
            .join(" · ")}
        </div>
      </div>
      <div className="field-row">
        <span className="num">{money(item.amount_cents, item.currency)}</span>
        {item.paid ? (
          <span className="tag">{t("tix.paid_tick")}</span>
        ) : (
          <Link className="btn primary sm" href={item.path}>
            {t("tix.pay")}
          </Link>
        )}
      </div>
    </li>
  );
}
