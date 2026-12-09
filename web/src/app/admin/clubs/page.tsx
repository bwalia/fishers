"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { adminClubs, type AdminClubRow } from "@/lib/admin";
import { useT } from "@/lib/i18n/provider";

/// Every club. A platform admin is the secretary of each one, so the name
/// opens the ordinary club page with every control on it.
export default function AdminClubsPage() {
  const t = useT();
  const authed = useRequireAuth();
  const [q, setQ] = useState("");
  const [applied, setApplied] = useState("");
  const [rows, setRows] = useState<AdminClubRow[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const load = useCallback(async () => {
    try {
      setRows(await adminClubs(applied || undefined));
      setError(null);
    } catch (err) {
      setError(readErr(err, t("aa.could_not_load")));
    }
  }, [applied, t]);

  useEffect(() => {
    if (authed) load();
  }, [authed, load]);

  if (!authed) return <main id="main" />;

  return (
    <main id="main" className="adm">
      <header className="adm-head">
        <div>
          <h1>{t("aa.clubs_title")}</h1>
          <p className="muted">
            <Link href="/admin">← System</Link>
          </p>
          <p className="muted">{t("aa.clubs_intro")}</p>
        </div>
      </header>

      <form
        className="adm-search"
        onSubmit={(e) => {
          e.preventDefault();
          setApplied(q.trim());
        }}
      >
        <label className="sr-only" htmlFor="adm-clubs-q">{t("aa.search_clubs")}</label>
        <input
          id="adm-clubs-q"
          value={q}
          placeholder={t("aa.search_clubs")}
          onChange={(e) => setQ(e.target.value)}
        />
        <button className="btn primary">{t("rest.search")}</button>
        {applied && (
          <button
            type="button"
            className="btn"
            onClick={() => {
              setQ("");
              setApplied("");
            }}
          >
            {t("rest.clear")}
          </button>
        )}
      </form>

      {error && <p className="error">{error}</p>}
      {!rows && !error && <div className="skeleton" style={{ height: 320 }} />}

      {rows && (
        <>
          <div className="adm-table-wrap">
            <table className="adm-table">
              <thead>
                <tr>
                  <th scope="col">{t("rest.name")}</th>
                  <th scope="col">{t("aa.owner")}</th>
                  <th scope="col" className="num">{t("aa.members")}</th>
                  <th scope="col" className="num">{t("rest.teams")}</th>
                  <th scope="col" className="num">{t("aa.coming_up")}</th>
                  <th scope="col">{t("aa.created")}</th>
                </tr>
              </thead>
              <tbody>
                {rows.map((c) => (
                  <tr key={c.id}>
                    <th scope="row">
                      <Link href={`/clubs/${c.id}`}>{c.name}</Link>
                      {c.sport_types.length > 0 && <span className="muted"> · {c.sport_types.join(", ")}</span>}
                    </th>
                    <td>{c.owner_name ?? <span className="muted">—</span>}</td>
                    <td className="num">{c.members}</td>
                    <td className="num">{c.teams}</td>
                    <td className="num">{c.upcoming_fixtures}</td>
                    <td>{new Date(c.created_at).toLocaleDateString()}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {rows.length === 0 && <p className="muted">{t("aa.no_clubs")}</p>}
        </>
      )}
    </main>
  );
}
