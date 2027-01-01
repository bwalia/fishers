"use client";

import { use, useEffect, useState } from "react";
import { apiV1 } from "@/lib/api";
import { Avatar } from "@/components/Avatar";
import { brand, look } from "@/brand.generated";
import { EnglandClub } from "@/components/look/EnglandClub";
import { useT } from "@/lib/i18n/provider";

type ClubPage = {
  club: {
    id: string;
    name: string;
    slug: string | null;
    sport_types: string[];
    tagline: string | null;
    about: string | null;
    ground: string | null;
    founded_year: number | null;
    contact_email: string | null;
    website: string | null;
  };
  record: {
    season: number;
    played: number;
    won: number;
    lost: number;
    drawn: number;
    no_result: number;
    win_percent: number | null;
  } | null;
  top_batters: { player_name?: string; runs?: number; wickets?: number }[];
  top_bowlers: { player_name?: string; runs?: number; wickets?: number }[];
  fixtures: { title: string; start_at: string }[];
  icon_player: { name: string; avatar_url: string | null; position: string | null } | null;
};

/// A club's own page, for anybody at all.
///
/// No login, no chrome from the app — a club that wants a public site should
/// not have to go and build one, so this is the site: who they are, the record
/// they have played to, who is scoring the runs, and when they are next out.
export default function PublicClubPage({ params }: { params: Promise<{ slug: string }> }) {
  const t = useT();
  const { slug } = use(params);
  const [page, setPage] = useState<ClubPage | null>(null);
  const [missing, setMissing] = useState(false);

  useEffect(() => {
    (async () => {
      // Deliberately not the authenticated helper: a visitor has no session,
      // and a 401 refresh dance would be the wrong behaviour here.
      const res = await fetch(`${apiV1()}/public/clubs/${encodeURIComponent(slug)}`);
      if (!res.ok) return setMissing(true);
      setPage(await res.json());
    })();
  }, [slug]);

  if (missing)
    return (
      <main id="main" className="club-site">
        <div className="club-empty">
          <h1>{t("rest.no_club_here")}</h1>
          <p>{t("rest.that_address_does_not_belong_to_a_club")}</p>
        </div>
      </main>
    );

  if (!page)
    return (
      <main id="main" className="club-site">
        <div className="skeleton" style={{ height: 320 }} />
      </main>
    );

  if (look === "england") return <EnglandClub page={page} />;

  const { club, record } = page;

  return (
    <main id="main" className="club-site">
      <header className="club-hero">
        <p className="club-eyebrow">
          {club.sport_types.join(" · ")}
          {club.founded_year && ` · est. ${club.founded_year}`}
        </p>
        <h1>{club.name}</h1>
        {club.tagline && <p className="club-tagline">{club.tagline}</p>}
        {club.ground && (
          <p className="club-ground">
            <PinIcon /> {club.ground}
          </p>
        )}
      </header>

      {record && record.played > 0 && (
        <section className="club-record" aria-label={t("cl.season_record", { season: record.season })}>
          {/* The number every club leads with, and the three that back it up. */}
          <div className="record-headline">
            <span className="record-pct num">{record.win_percent ?? "—"}%</span>
            <span className="record-label">
              {t("cl.won_in_season", { season: record.season })}
              <small>
                {record.no_result > 0 && t("cl.no_result_not_counted", { n: record.no_result })}
              </small>
            </span>
          </div>
          <dl className="record-grid">
            <div><dt>{t("cl.played")}</dt><dd className="num">{record.played}</dd></div>
            <div><dt>{t("cl.won")}</dt><dd className="num">{record.won}</dd></div>
            <div><dt>{t("cl.lost")}</dt><dd className="num">{record.lost}</dd></div>
            <div><dt>{t("rest.drawn")}</dt><dd className="num">{record.drawn}</dd></div>
          </dl>
        </section>
      )}

      {page.icon_player && (
        <section className="club-icon" aria-label={t("rest.icon_player")}>
          <Avatar
            name={page.icon_player.name}
            url={page.icon_player.avatar_url}
            size={132}
            className="club-icon-face"
          />
          <div>
            <p className="club-eyebrow">{t("rest.icon_player")}</p>
            <h2>{page.icon_player.name}</h2>
            {page.icon_player.position && (
              <p className="club-icon-role">{page.icon_player.position}</p>
            )}
          </div>
        </section>
      )}

      {club.about && (
        <section className="club-about prose">
          <h2>{t("rest.about_the_club")}</h2>
          {club.about.split("\n").filter(Boolean).map((line, i) => (
            <p key={i}>{line}</p>
          ))}
        </section>
      )}

      {(page.top_batters.length > 0 || page.top_bowlers.length > 0) && (
        <section className="club-players">
          <h2>{t("rest.leading_the_way")}</h2>
          <div className="player-cols">
            {page.top_batters.length > 0 && (
              <div>
                <h3>{t("cl.runs")}</h3>
                <ol className="club-leaders">
                  {page.top_batters.slice(0, 5).map((p, i) => (
                    <li key={i}>
                      <span>{p.player_name ?? "A player"}</span>
                      <span className="num">{p.runs ?? 0}</span>
                    </li>
                  ))}
                </ol>
              </div>
            )}
            {page.top_bowlers.length > 0 && (
              <div>
                <h3>{t("cl.wickets")}</h3>
                <ol className="club-leaders">
                  {page.top_bowlers.slice(0, 5).map((p, i) => (
                    <li key={i}>
                      <span>{p.player_name ?? "A player"}</span>
                      <span className="num">{p.wickets ?? 0}</span>
                    </li>
                  ))}
                </ol>
              </div>
            )}
          </div>
        </section>
      )}

      {page.fixtures.length > 0 && (
        <section className="club-fixtures">
          <h2>{t("rest.next_up")}</h2>
          <ul className="club-leaders">
            {page.fixtures.map((f, i) => (
              <li key={i}>
                <span>{f.title}</span>
                <span className="subtle">
                  {new Date(f.start_at).toLocaleDateString("en-GB", {
                    weekday: "short",
                    day: "numeric",
                    month: "short",
                  })}
                </span>
              </li>
            ))}
          </ul>
        </section>
      )}

      <section className="club-join">
        <h2>{t("rest.fancy_a_game")}</h2>
        <p>{t("rest.new_players_are_welcome_get_in_touch_a")}</p>
        <div className="club-join-actions">
          {club.contact_email && (
            <a className="btn primary lg" href={`mailto:${club.contact_email}`}>
              {t("rest.email_the_club")}
            </a>
          )}
          {club.website && (
            <a className="btn" href={club.website} rel="noreferrer noopener" target="_blank">
              {t("rest.their_website")}
            </a>
          )}
        </div>
      </section>

      <footer className="club-foot">
        Fixtures and figures kept on {brand.name}.
      </footer>
    </main>
  );
}

function PinIcon() {
  return (
    <svg width="14" height="14" viewBox="0 0 24 24" aria-hidden
         fill="none" stroke="currentColor" strokeWidth="1.8"
         strokeLinecap="round" strokeLinejoin="round">
      <path d="M20 10c0 6-8 12-8 12s-8-6-8-12a8 8 0 0 1 16 0Z" />
      <circle cx="12" cy="10" r="3" />
    </svg>
  );
}
