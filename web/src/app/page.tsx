"use client";

import Link from "next/link";
import { useRouter } from "next/navigation";
import { useCallback, useEffect, useState } from "react";
import {
  api,
  getAccessToken,
  getStoredUser,
  needsQuickStart,
  saveUser,
  type Club,
  type EventRow,
  type Page,
  type PublicUser, readErr,} from "@/lib/api";
import { Icon } from "@/components/Icon";
import { GettingStarted } from "@/components/GettingStarted";
import { Landing } from "@/components/Landing";
import { PendingInvites } from "@/components/PendingInvites";
import { YouOwe } from "@/components/YouOwe";
import { RoleChooser } from "@/components/RoleChooser";
import { PushPrompt } from "@/components/PushPrompt";
import { ProfileStrength } from "@/components/ProfileStrength";
import { WorldScoresPanel } from "@/components/WorldScores";
import { overs, type MatchResponse } from "@/lib/cricket";
import { PRACTICE_LABEL, isPractice, seriesWeek, sessionNote } from "@/lib/sessions";
import { brand, look } from "@/brand.generated";
import { MatchFirst } from "@/components/look/MatchFirst";
import { useT } from "@/lib/i18n/provider";
import type { Key } from "@/lib/i18n/en";

export default function HomePage() {
  const t = useT();
  const router = useRouter();
  const [user, setUser] = useState<PublicUser | null>(null);
  const [clubs, setClubs] = useState<Club[]>([]);
  const [events, setEvents] = useState<EventRow[]>([]);
  const [live, setLive] = useState<MatchResponse[]>([]);
  const [error, setError] = useState<string | null>(null);
  /// Until the first load lands, "no clubs" and "not asked yet" look the
  /// same — and showing a new-here screen to somebody with four clubs, for
  /// half a second, is worse than showing nothing.
  const [loaded, setLoaded] = useState(false);
  const [invitesCount, setInvitesCount] = useState(0);
  /// Whether storage has been read. Before that a member and a visitor look
  /// alike, and a member should not see the sales page flash past.
  const [checked, setChecked] = useState(false);

  const load = useCallback(async () => {
    {
      try {
        const [c, e, me] = await Promise.all([
          api<Club[]>("GET", "/clubs"),
          api<Page<EventRow>>("GET", "/events?per_page=50").then((p) => p.items),
          // The stored copy predates anything changed on another device —
          // a role chosen on the phone, an email confirmed from the inbox.
          api<PublicUser>("GET", "/me").catch(() => null),
        ]);
        if (me) {
          saveUser(me);
          setUser(me);
          // Once, and skippable: a sport and a number before the dashboard.
          // Only from the dashboard itself: this answer can land after they
          // have already clicked away, and must not pull them back.
          if (needsQuickStart(me) && window.location.pathname === "/") router.replace("/welcome");
        }
        setClubs(c);
        setEvents(e);
        // Any cricket fixture may have a match on it; a 404 just means none.
        // Nets and training never do, and a weekly series is a lot of 404s.
        const matches = await Promise.all(
          e.filter((x) => x.sport === "cricket" && !isPractice(x.event_subtype)).map(async (x) => {
            try {
              return await api<MatchResponse>("GET", `/events/${x.id}/cricket-match`);
            } catch {
              return null;
            }
          })
        );
        setLive(matches.filter((m): m is MatchResponse => !!m && m.state.status !== "complete"));
      } catch (err) {
        setError(readErr(err, t("le.failed_to_load")));
      } finally {
        setLoaded(true);
      }
    }
  }, [router, t]);

  useEffect(() => {
    setUser(getStoredUser());
    setChecked(true);
    if (!getAccessToken()) return;
    load();
  }, [load]);

  const upcoming = events
    .filter((e) => new Date(e.start_at).getTime() > Date.now())
    .sort((a, b) => a.start_at.localeCompare(b.start_at));
  const on = upcoming.filter((e) => e.status === "scheduled");
  const nextMatch = on.find((e) => !isPractice(e.event_subtype)) ?? on[0];

  // The only homepage a crawler ever sees. `checked` turns true in an effect,
  // and a first-pass crawl runs no effects, so this branch used to return an
  // empty <main> — which is precisely what got indexed: no heading, no copy,
  // nothing to rank for. Rendering the landing here puts the real words in the
  // server HTML for everybody, signed in or not.
  //
  // A member still does not watch the sales page flash past on the way to the
  // dashboard: SESSION_BOOT marks the document before the first paint and the
  // stylesheet hides `.lp`, the same trick THEME_BOOT plays for the theme. A
  // crawler carries no token, sets no attribute, and reads it as a visitor does.
  if (!checked || !user) return <Landing />;

  return (
    <main id="main">
      <section className="hero dash-hero">
        <h1>
          {t("page.greeting", {
            greeting: t(greeting()),
            name: user.name.split(" ")[0],
          })}
        </h1>
        <p>
          {clubs.length > 0
            ? t("le.your_club_at_a_glance_what_s_next_what")
            : t("page.welcome_new", { brand: brand.name })}
        </p>
      </section>

      {error && <p className="error">{error}</p>}

      {/* Its space is held while the fixtures are looked through for a live
          match, so nothing below jumps under a thumb. */}
      {look && clubs.length > 0 && (loaded
        ? <MatchFirst live={live[0]} next={nextMatch} userId={user.id} />
        : <div className="skeleton match-first-wait" />)}

      <PendingInvites onJoined={load} onCount={setInvitesCount} />
      {loaded && <YouOwe />}
      {loaded && <PushPrompt />}

      {loaded && !user.role_intent && clubs.length === 0 && (
        <section className="panel welcome" aria-labelledby="welcome-title">
          <h2 id="welcome-title">{t("fin.how_will_you_use", { brand: brand.name })}</h2>
          <p className="muted">
            {t("rest.well_show_you_what_next")}
          </p>
          <RoleChooser onPicked={(u) => u && setUser(u)} />
        </section>
      )}

      {loaded && user.role_intent && (
        <GettingStarted
          user={user}
          clubs={clubs}
          eventsCount={events.length}
          invitesCount={invitesCount}
          onUserChange={(u) => {
            setUser(u);
            load();
          }}
        />
      )}

      {loaded && <ProfileStrength user={user} />}

      {clubs.length > 0 && (
        <>
          {!look && <div className="grid" style={{ marginBottom: "var(--s4)" }}>
            <div className="stat primary">
              <div className="stat-label">Clubs</div>
              <div className="stat-value">{clubs.length}</div>
              <div className="stat-sub">{t("rest.memberships_2")}</div>
            </div>
            <div className="stat">
              <div className="stat-label">{t("rest.upcoming")}</div>
              <div className="stat-value">{upcoming.length}</div>
              <div className="stat-sub">{t("rest.fixtures_ahead_2")}</div>
            </div>
            <div className="stat accent">
              <div className="stat-label">{t("rest.in_progress")}</div>
              <div className="stat-value">{live.length}</div>
              <div className="stat-sub">{t("rest.matches_to_score")}</div>
            </div>
          </div>}

          {/* The England look has already led with the first one. */}
          {live.length > (look ? 1 : 0) && (
            <div className="panel">
              <div className="panel-head">
                <h2>{t("rest.in_progress")}</h2>
                <span className="tag live">Live</span>
              </div>
              {live.map((m) => {
                const inn = m.state.innings[m.state.innings.length - 1];
                return (
                  <div className="row" key={m.id}>
                    <div>
                      <div style={{ fontWeight: 600 }}>
                        {m.state.home_name} v {m.state.away_name}
                      </div>
                      <div className="muted">
                        {inn
                          ? `${inn.runs}/${inn.wickets} (${overs(inn.legal_balls)} ov)`
                          : "Not started"}
                      </div>
                    </div>
                    <Link className="btn primary sm" href={`/score/${m.id}`}>
                      {m.can_score ? t("le.resume_scoring") : t("le.watch")}
                    </Link>
                  </div>
                );
              })}
            </div>
          )}

          {/* The club's own matches come first and are a different shape on
              purpose; this is the rest of the world's cricket. */}
          <WorldScoresPanel />

          <div className="panel">
            <div className="panel-head">
              <h2>{t("rest.next_fixtures")}</h2>
              <Link href="/events">{t("rest.all_fixtures_arrow")}</Link>
            </div>
            {upcoming.slice(0, 5).map((e) => {
              // Nets or training: labelled as one, with its note and week.
              const session = isPractice(e.event_subtype) ? e.event_subtype : null;
              const week = session ? seriesWeek(e.metadata) : null;
              const note = session ? sessionNote(e.metadata) : null;
              return (
                <div className="row" key={e.id}>
                  <div>
                    <div style={{ fontWeight: 600 }}>{e.title}</div>
                    <div className="muted">
                      {new Date(e.start_at).toLocaleString("en-GB", {
                        weekday: "short", day: "numeric", month: "short",
                        hour: "2-digit", minute: "2-digit",
                      })}
                      {week && ` · ${t("np.week_of", { i: week.i, n: week.n })}`}
                    </div>
                    {note && <div className="muted">{note}</div>}
                  </div>
                  <span className="tag">
                    {session ? t(PRACTICE_LABEL[session]) : e.event_subtype.replaceAll("_", " ")}
                  </span>
                </div>
              );
            })}
            {upcoming.length === 0 && (
              <div className="empty">
                <Icon name="calendar" size={28} />
                <p>{t("rest.nothing_scheduled")}</p>
              </div>
            )}
          </div>

          <div className="grid cards">
            <Quick href="/score" icon="bat" title="Score a match" body={t("le.start_a_fixture_or_pick_up_one_under_w")} />
            <Quick href="/stats" icon="chart" title="Season stats" body={t("le.batting_bowling_and_club_results")} />
            <Quick href="/shop" icon="shop" title="Club shop" body={t("le.kit_clubwear_and_hire")} />
          </div>
        </>
      )}
    </main>
  );
}

function Quick({
  href, icon, title, body,
}: {
  href: string;
  icon: "bat" | "chart" | "shop";
  title: string;
  body: string;
}) {
  return (
    <Link href={href} className="panel" style={{ display: "block", marginBottom: 0 }}>
      <div style={{ color: "var(--primary)", marginBottom: "var(--s2)" }}>
        <Icon name={icon} size={22} />
      </div>
      <h3>{title}</h3>
      <p className="muted" style={{ margin: "var(--s1) 0 0" }}>{body}</p>
    </Link>
  );
}

/// Morning, afternoon, evening — by the viewer's own clock.
///
/// Safe to read the clock here because the dashboard only renders once the
/// client has checked who is signed in; the server renders an empty main.
function greeting(): Key {
  const h = new Date().getHours();
  return h < 12 ? "le.good_morning" : h < 18 ? "le.good_afternoon" : "le.good_evening";
}
