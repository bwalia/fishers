"use client";

import { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { readErr } from "@/lib/api";
import { useRequireAuth } from "@/lib/require-auth";
import { adminClubs, deleteClub, type AdminClubRow } from "@/lib/admin";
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
  const [doomed, setDoomed] = useState<AdminClubRow | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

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
      {notice && <p className="notice" role="status">{notice}</p>}
      {doomed && (
        <DeleteClub
          club={doomed}
          onCancel={() => setDoomed(null)}
          onDeleted={async () => {
            setNotice(t("aa.club_deleted", { name: doomed.name }));
            setDoomed(null);
            await load();
          }}
        />
      )}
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
                  <th scope="col"><span className="sr-only">{t("aa.delete")}</span></th>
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
                    <td>
                      <button
                        type="button"
                        className="btn ghost sm"
                        onClick={() => {
                          setNotice(null);
                          setDoomed(c);
                        }}
                      >
                        {t("aa.delete")}
                      </button>
                    </td>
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

/// Typing the name is the check: a club is the biggest thing anybody can
/// delete here, and a row's button is one slip from the row below it.
function DeleteClub({
  club,
  onCancel,
  onDeleted,
}: {
  club: AdminClubRow;
  onCancel: () => void;
  onDeleted: () => void;
}) {
  const t = useT();
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const matches = typed.trim() === club.name.trim();

  return (
    <section className="panel danger-panel" aria-labelledby="delete-club-title">
      <h2 id="delete-club-title">{t("aa.delete_club_title", { name: club.name })}</h2>
      <p className="muted">{t("aa.delete_club_body")}</p>
      <label>
        {t("aa.club_name_to_confirm")}
        <input value={typed} onChange={(e) => setTyped(e.target.value)} placeholder={club.name} autoFocus />
      </label>
      {error && <p className="error" role="alert">{error}</p>}
      <div className="field-row">
        <button
          type="button"
          className="btn danger"
          disabled={!matches || busy}
          onClick={async () => {
            setBusy(true);
            setError(null);
            try {
              await deleteClub(club.id, typed);
              onDeleted();
            } catch (err) {
              setError(readErr(err, t("aa.could_not_delete")));
              setBusy(false);
            }
          }}
        >
          {busy ? t("fe.deleting") : t("aa.delete_forever")}
        </button>
        <button type="button" className="btn" onClick={onCancel}>
          {t("fe.cancel")}
        </button>
      </div>
    </section>
  );
}
