"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { api, readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { adminFixtures, type AdminFixtureRow, type FixtureWhen } from "@/lib/admin";
import { useT } from "@/lib/i18n/provider";
import type { Key } from "@/lib/i18n";

const TABS: { value: FixtureWhen; label: Key }[] = [
  { value: "live", label: "aa.live" },
  { value: "upcoming", label: "aa.coming_up" },
  { value: "recent", label: "aa.recent" },
];

/// Fixtures in every club. Each opens the ordinary fixture page, where a
/// platform admin can edit, delete, call off, pick the side and invite, and
/// the scorecard, where they can score.
export default function AdminFixturesPage() {
  const t = useT();
  const authed = useRequireAuth();
  const [when, setWhen] = useState<FixtureWhen>("live");
  const [rows, setRows] = useState<AdminFixtureRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(async () => {
    setRows(null);
    try {
      setRows(await adminFixtures(when));
      setError(null);
    } catch (err) {
      setError(readErr(err, t("aa.could_not_load")));
    }
  }, [when, t]);

  useEffect(() => {
    if (authed) load();
  }, [authed, load]);

  // A platform admin may delete any fixture, played or billed: it goes with
  // its match, scorecard and bills. Payments and the books keep their entries.
  const remove = async (id: string) => {
    setBusy(true);
    try {
      await api("DELETE", `/events/${id}`);
      setConfirming(null);
      await load();
    } catch (err) {
      setError(readErr(err, t("aa.could_not_delete")));
    } finally {
      setBusy(false);
    }
  };

  if (!authed) return <main id="main" />;

  return (
    <main id="main" className="adm">
      <header className="adm-head">
        <div>
          <h1>{t("aa.fixtures_title")}</h1>
          <p className="muted">
            <Link href="/admin">← System</Link>
          </p>
          <p className="muted">{t("aa.fixtures_intro")}</p>
        </div>
      </header>

      <div className="tabs" role="tablist" aria-label={t("aa.fixtures_title")}>
        {TABS.map((tab) => (
          <button
            key={tab.value}
            role="tab"
            type="button"
            aria-selected={when === tab.value}
            className={`tab${when === tab.value ? " active" : ""}`}
            onClick={() => setWhen(tab.value)}
          >
            {t(tab.label)}
          </button>
        ))}
      </div>

      {error && <p className="error">{error}</p>}
      {!rows && !error && <div className="skeleton" style={{ height: 320 }} />}

      {rows && (
        <>
          <div className="adm-table-wrap">
            <table className="adm-table">
              <thead>
                <tr>
                  <th scope="col">{t("aa.fixture")}</th>
                  <th scope="col">{t("aa.club")}</th>
                  <th scope="col">{t("aa.when")}</th>
                  <th scope="col">{t("rest.status")}</th>
                  <th scope="col">{t("aa.scorecard")}</th>
                  <th scope="col"><span className="sr-only">{t("aa.delete")}</span></th>
                </tr>
              </thead>
              <tbody>
                {rows.map((f) => (
                  <tr key={f.id}>
                    <th scope="row">
                      <Link href={`/events/${f.id}`}>{f.title}</Link>
                      {f.team_name && <span className="muted"> · {f.team_name}</span>}
                    </th>
                    <td>
                      <Link href={`/clubs/${f.club_id}`}>{f.club_name}</Link>
                    </td>
                    <td>
                      {new Date(f.start_at).toLocaleString(undefined, {
                        weekday: "short",
                        day: "numeric",
                        month: "short",
                        hour: "2-digit",
                        minute: "2-digit",
                      })}
                    </td>
                    <td>{f.match_status ?? f.status}</td>
                    <td>
                      {f.match_id ? (
                        <Link href={`/score/${f.match_id}`}>{t("aa.scorecard")}</Link>
                      ) : (
                        <span className="muted">—</span>
                      )}
                    </td>
                    <td>
                      {confirming === f.id ? (
                        <span className="field-row">
                          <span className="muted">{t("aa.confirm_delete_fixture")}</span>
                          <button
                            type="button"
                            className="btn danger sm"
                            disabled={busy}
                            onClick={() => remove(f.id)}
                          >
                            {busy ? t("fe.deleting") : t("aa.yes_delete")}
                          </button>
                          <button type="button" className="btn sm" onClick={() => setConfirming(null)}>
                            {t("fe.cancel")}
                          </button>
                        </span>
                      ) : (
                        <button type="button" className="btn ghost sm" onClick={() => setConfirming(f.id)}>
                          {t("aa.delete")}
                        </button>
                      )}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {rows.length === 0 && <p className="muted">{t("aa.no_fixtures")}</p>}
        </>
      )}
    </main>
  );
}
