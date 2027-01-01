"use client";

import Link from "next/link";
import { useEffect, useState } from "react";
import { LiveDot, Plates } from "@/components/look/Board";
import { api, readErr, type EventRow } from "@/lib/api";
import { overs, type MatchResponse } from "@/lib/cricket";
import { useT } from "@/lib/i18n/provider";

const ANSWERS = [
  ["going", "ev.playing"],
  ["maybe", "ev.maybe"],
  ["not_going", "ld.can_t"],
] as const;

/// The first thing on a member's home page: a match being played now, or the
/// next thing in the diary and whether they are in. One question, one tap.
export function MatchFirst({ live, next, userId }: { live?: MatchResponse; next?: EventRow; userId: string }) {
  const t = useT();
  if (live) {
    const inn = live.state.innings.at(-1);
    return (
      <section className="match-first on-pavilion">
        <div className="mf-text">
          <LiveDot>{t("lp.live")}</LiveDot>
          <h2>{live.state.home_name} <small>{t("eng.v")}</small> {live.state.away_name}</h2>
          <Link className="btn primary lp-btn" href={`/score/${live.id}`}>
            {live.can_score ? t("le.resume_scoring") : t("le.watch")}
          </Link>
        </div>
        {inn && (
          <p className="live-score">
            <Plates score={`${inn.runs}/${inn.wickets}`} size="md" />
            <span>{t("eng.overs_n", { n: overs(inn.legal_balls) })}</span>
          </p>
        )}
      </section>
    );
  }
  if (next) return <Next key={next.id} event={next} userId={userId} />;
  return (
    <section className="match-first on-pavilion">
      <div className="mf-text">
        <h2>{t("eng.no_matches")}</h2>
        <p>{t("eng.roller")}</p>
        <Link className="btn primary lp-btn" href="/events">{t("rest.all_fixtures_arrow")}</Link>
      </div>
    </section>
  );
}

function Next({ event, userId }: { event: EventRow; userId: string }) {
  const t = useT();
  const [answer, setAnswer] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let here = true;
    // Not knowing the answer is not an error: the question is still asked.
    api<{ user_id: string; status: string }[]>("GET", `/events/${event.id}/attendees`)
      .then((all) => here && setAnswer((now) => now ?? all.find((a) => a.user_id === userId)?.status ?? null))
      .catch(() => {});
    return () => { here = false; };
  }, [event.id, userId]);

  const say = async (status: string) => {
    const before = answer;
    setAnswer(status);
    setSaving(true);
    setError(null);
    try {
      await api("POST", `/events/${event.id}/rsvp`, { status });
    } catch (e) {
      // Never leave a player thinking the captain has an answer they have not.
      setAnswer(before);
      setError(readErr(e, t("eng.answer_not_saved")));
    } finally {
      setSaving(false);
    }
  };

  return (
    <section className="match-first on-pavilion">
      <div className="mf-text">
        <p className="eng-eyebrow">{t("rest.next_up")}</p>
        <h2><Link href={`/events/${event.id}`}>{event.title}</Link></h2>
        <p>
          <time dateTime={event.start_at}>
            {new Date(event.start_at).toLocaleString("en-GB", { weekday: "long", day: "numeric", month: "long", hour: "2-digit", minute: "2-digit" })}
          </time>
        </p>
      </div>
      <fieldset className="mf-answer" disabled={saving}>
        <legend>{t("ev.are_you_playing")}</legend>
        {ANSWERS.map(([status, label]) => (
          <button
            key={status}
            type="button"
            className={answer === status ? "btn primary" : "btn"}
            aria-pressed={answer === status}
            onClick={() => say(status)}
          >
            {t(label)}
          </button>
        ))}
        {error && <p role="alert">{error}</p>}
      </fieldset>
    </section>
  );
}
