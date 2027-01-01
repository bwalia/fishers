import Link from "next/link";
import { Ball, FieldArt, LiveDot, Plates } from "@/components/look/Board";
import { StoreBadges } from "@/components/AppStoreBadge";
import { brand } from "@/brand.generated";
import { LOCALES } from "@/lib/i18n";
import { useT } from "@/lib/i18n/provider";
import type { Key } from "@/lib/i18n/en";

const QUESTIONS: [Key, Key][] = [
  ["eng.q_signal", "eng.a_signal"],
  ["eng.q_follow", "eng.a_follow"],
  ["eng.q_where", "eng.a_where"],
];

/// Signed-out `/` in the England look.
///
/// Only true things are on it. There is no match story until a club agrees to
/// share one, no film until one is made, and the languages are the ones the
/// product really speaks today, read from the same list the picker uses.
export function EnglandHome({ structuredData }: { structuredData: object }) {
  const t = useT();
  return (
    <main id="main" className="lp eng-home">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: JSON.stringify(structuredData) }} />

      <section className="eng-hero on-pavilion">
        <FieldArt />
        <div className="eng-wrap eng-split">
          <div className="eng-copy">
            <h1>{t("eng.h1")}</h1>
            <p className="eng-lead">{t("eng.lead")}</p>
            <div className="lp-actions">
              <Link className="btn primary lp-btn" href="/register?as=secretary">{t("rest.start_your_club")}</Link>
              <Link className="btn lp-btn" href="/register?as=player">{t("lp.i_play_for_a_club")}</Link>
            </div>
            <Link className="eng-link" href="/tour">{t("rest.watch_the_20_minute_tour")}</Link>
          </div>
          <div className="eng-board" role="img" aria-label={t("eng.board_label")}>
            <div aria-hidden="true">
              <p className="eng-board-head">
                <LiveDot>{t("lp.live")}</LiveDot>
                <span>{t("lp.t20_sunday_league")}</span>
              </p>
              <p className="eng-board-main">
                <b>{t("eng.riverside")}</b>
                <Plates score="142/4" />
              </p>
              <p className="eng-board-other">
                <span>{t("eng.millfield")}</span>
                <span className="num" dir="ltr">168/6</span>
              </p>
              <p className="eng-board-need">{t("eng.need")}</p>
              <p className="eng-board-over">
                <span>{t("rest.this_over")}</span>
                <span className="balls" dir="ltr"><Ball>1</Ball><Ball>4</Ball><Ball>W</Ball><Ball>6</Ball><Ball /><Ball /></span>
              </p>
            </div>
          </div>
        </div>
      </section>

      <section className="eng-band" id="features" aria-labelledby="eng-jobs">
        <div className="eng-wrap">
          <h2 className="sr-only" id="eng-jobs">{t("eng.jobs")}</h2>
          <ul className="eng-jobs">
            <li>
              <p className="eng-chips" aria-hidden="true">
                <span className="on">{t("eng.chip_in")}</span><span>{t("eng.chip_out")}</span><span>{t("eng.chip_unsure")}</span>
              </p>
              <h3>{t("eng.job1")}</h3>
              <p>{t("eng.job1_body")}</p>
            </li>
            <li>
              <p className="eng-chips" aria-hidden="true" dir="ltr">
                <span className="on">1</span><span className="on">2</span><span className="on">3</span><span className="dash">4</span><span className="dash">5</span>
              </p>
              <h3>{t("eng.job2")}</h3>
              <p>{t("eng.job2_body")}</p>
            </li>
            <li>
              <p className="eng-chips" aria-hidden="true" dir="ltr"><Ball>1</Ball><Ball>4</Ball><Ball>W</Ball><Ball>6</Ball></p>
              <h3>{t("eng.job3")}</h3>
              <p>{t("eng.job3_body")}</p>
            </li>
          </ul>
        </div>
      </section>

      <section className="eng-band plain" aria-labelledby="eng-lang">
        <div className="eng-wrap">
          <h2 id="eng-lang">{t("eng.lang")}</h2>
          <p className="eng-langs">
            {Object.entries(LOCALES).map(([code, l]) => <span key={code} lang={code} dir={l.dir}>{l.native}</span>)}
          </p>
          <p className="eng-sub">{t("eng.lang_body")}</p>
        </div>
      </section>

      <section className="eng-band on-pavilion" aria-labelledby="eng-club">
        <div className="eng-wrap eng-split">
          <div className="eng-copy">
            <h2 id="eng-club">{t("eng.club")}</h2>
            <p className="eng-sub">{t("eng.club_body")}</p>
          </div>
          <figure className="honours" aria-label={t("eng.club_example")}>
            <figcaption>{t("eng.club_name")}<small>{t("eng.season")}</small></figcaption>
            <dl>
              <div><dt>{t("eng.most_runs")}<b>{t("eng.p1")}</b></dt><dd className="num">412</dd></div>
              <div><dt>{t("eng.most_wickets")}<b>{t("eng.p2")}</b></dt><dd className="num">23</dd></div>
              <div><dt>{t("eng.won")}</dt><dd className="num">{t("eng.won_of")}</dd></div>
            </dl>
          </figure>
        </div>
      </section>

      <section className="eng-band" aria-labelledby="eng-q">
        <div className="eng-wrap">
          <h2 id="eng-q">{t("eng.q")}</h2>
          <div className="eng-questions">
            {QUESTIONS.map(([q, a]) => (
              <details key={q}>
                <summary>{t(q)}</summary>
                <p>{t(a)}</p>
              </details>
            ))}
          </div>
          <Link className="eng-link" href="/guide">{t("eng.more_help")}</Link>
        </div>
      </section>

      {(brand.appStoreUrl || brand.googlePlayUrl) && (
        <section className="eng-band eng-get on-pavilion" aria-labelledby="eng-get">
          <div className="eng-wrap">
            <h2 id="eng-get">{t("eng.get")}</h2>
            <StoreBadges t={t} height={52} />
          </div>
        </section>
      )}
    </main>
  );
}
