import { Ball, FieldArt, LiveDot, Plates } from "@/components/look/Board";
import { overs, type MatchConditions, type MatchState } from "@/lib/cricket";
import { useT } from "@/lib/i18n/provider";

type Board = {
  club_name?: string | null;
  home_name: string;
  away_name: string;
  status: string;
  overs_limit: number;
  conditions?: MatchConditions;
  refreshed_at: string;
  state: MatchState;
};

/// The top of a shared live link: the score on plates, this over, who is in
/// and who is bowling. Everything a parent at work wants, on one phone screen.
export function LiveBoard({
  board,
  nameOf,
  stale,
}: {
  board: Board;
  nameOf: (id?: string | null) => string;
  /// The last refresh failed, so the score may be behind.
  stale: boolean;
}) {
  const t = useT();
  const st = board.state;
  const team = (side?: string) => (side === "home" ? board.home_name : board.away_name);
  const inn = st.innings.at(-1);
  const others = st.innings.slice(0, -1);
  const done = board.status === "complete" || st.status === "complete";

  const over = inn ? Math.floor(inn.legal_balls / 6) : 0;
  const balls = (inn?.deliveries ?? []).filter((d) => d.over === over);
  const left = Math.max(0, 6 - balls.filter((b) => b.is_legal).length);
  const runs = st.target != null && inn ? Math.max(0, st.target - inn.runs) : null;
  const ballsLeft = inn ? Math.max(0, (inn.overs_available ?? st.overs_limit) * 6 - inn.legal_balls) : 0;
  const bowler = inn?.bowlers.find((b) => b.player_id === inn.bowler_id);

  return (
    <section className="eng-hero live-top on-pavilion">
      <FieldArt />
      <div className="eng-wrap">
        <header>
          <p className="live-status">
            {done || !inn ? <span>{t(done ? "eng.finished" : "eng.not_started")}</span> : <LiveDot>{t("lp.live")}</LiveDot>}
            {board.club_name && <span>{board.club_name}</span>}
          </p>
          <h1>
            {board.home_name} <small>{t("eng.v")}</small> {board.away_name}
          </h1>
        </header>

        <div className="eng-board live-main">
          {inn ? (
            <>
              <div className="eng-board-main">
                <b>{team(inn.batting)}</b>
                <span className="live-score">
                  <Plates score={`${inn.runs}/${inn.wickets}`} />
                  <span>{t("eng.overs_n", { n: overs(inn.legal_balls) })}</span>
                </span>
              </div>
              {others.map((o) => (
                <p className="eng-board-other" key={o.index}>
                  <span>{team(o.batting)}</span>
                  <span className="num" dir="ltr">{o.runs}/{o.wickets}</span>
                </p>
              ))}
              {st.margin ? (
                <p className="eng-board-need">{st.margin}</p>
              ) : (
                runs != null && !done && (
                  <p className="eng-board-need">{t("eng.need_n", { team: team(inn.batting), runs, balls: ballsLeft })}</p>
                )
              )}
              {!done && (
                <>
                  <p className="eng-board-over">
                    <span>{t("rest.this_over")}</span>
                    <span className="balls" dir="ltr">
                      {balls.map((b, i) => <Ball key={i}>{b.is_wicket ? "W" : b.label}</Ball>)}
                      {Array.from({ length: left }, (_, i) => <Ball key={`n${i}`} />)}
                    </span>
                  </p>
                  <dl className="live-crease">
                    {[inn.striker_id, inn.non_striker_id].map((id, i) => {
                      const b = inn.batters.find((x) => x.player_id === id);
                      return id ? (
                        <div key={id}>
                          <dt>{nameOf(id)} {i === 0 && <small>{t("eng.on_strike")}</small>}</dt>
                          <dd className="num" dir="ltr">{b?.runs ?? 0} <small>({b?.balls ?? 0})</small></dd>
                        </div>
                      ) : null;
                    })}
                    {inn.bowler_id && (
                      <div>
                        <dt>{nameOf(inn.bowler_id)} <small>{t("eng.bowling")}</small></dt>
                        <dd className="num" dir="ltr">
                          {bowler?.wickets ?? 0}-{bowler?.runs ?? 0} <small>({overs(bowler?.balls ?? 0)})</small>
                        </dd>
                      </div>
                    )}
                  </dl>
                </>
              )}
            </>
          ) : (
            <p className="eng-board-need">{t("sr.waiting_for_first_ball")}</p>
          )}
        </div>
        {/* The plates are a picture to a screen reader. This is the score. */}
        {inn && (
          <p className="sr-only" aria-live="polite">
            {team(inn.batting)} {inn.runs}/{inn.wickets}, {t("eng.overs_n", { n: overs(inn.legal_balls) })}
          </p>
        )}
        <p className="live-fine">
          {t("eng.updated", { time: new Date(board.refreshed_at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }) })}
          {board.conditions && <> · {t("tn.n_overs", { n: board.conditions.overs_limit })}</>}
          {stale && <> · {t("le.could_not_load_scoreboard")}</>}
        </p>
      </div>
    </section>
  );
}
