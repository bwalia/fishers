import { Avatar } from "@/components/Avatar";
import { FieldArt } from "@/components/look/Board";
import { brand } from "@/brand.generated";
import { useT } from "@/lib/i18n/provider";

type Leader = { player_name?: string; runs?: number; wickets?: number };
type Page = {
  club: {
    name: string;
    tagline: string | null;
    about: string | null;
    ground: string | null;
    founded_year: number | null;
    contact_email: string | null;
    website: string | null;
  };
  record: { season: number; played: number; won: number; lost: number; drawn: number } | null;
  top_batters: Leader[];
  top_bowlers: Leader[];
  fixtures: { title: string; start_at: string }[];
  icon_player: { name: string; avatar_url: string | null; position: string | null } | null;
};

/// A club's own page as an honours board: the name in painted letters, what
/// the club has done this season, when it plays next and how to join.
///
/// Everything on the board comes from matches scored here. A new club has no
/// board yet, and the page leads with its fixtures instead of with zeroes.
export function EnglandClub({ page }: { page: Page }) {
  const t = useT();
  const { club, record } = page;
  const played = record && record.played > 0 ? record : null;
  const batters = page.top_batters.filter((p) => p.player_name && p.runs).slice(0, 3);
  const bowlers = page.top_bowlers.filter((p) => p.player_name && p.wickets).slice(0, 3);
  // en-GB in every language, as on the other pages: browsers carry no Punjabi
  // month names and print "M01" instead.
  const when = (iso: string) =>
    new Date(iso).toLocaleDateString("en-GB", { weekday: "short", day: "numeric", month: "short" });

  return (
    <main id="main" className="eng-page">
      <section className="eng-hero short on-pavilion">
        <FieldArt />
        <div className="eng-wrap eng-split">
          <div className="eng-copy">
            {club.founded_year && <p className="eng-eyebrow">{t("eng.est", { year: club.founded_year })}</p>}
            <h1>{club.name}</h1>
            {club.tagline && <p className="eng-lead">{club.tagline}</p>}
            {club.ground && <p className="club-place">{club.ground}</p>}
            {(club.contact_email || club.website) && (
              <div className="lp-actions">
                {club.contact_email && (
                  <a className="btn primary lp-btn" href={`mailto:${club.contact_email}`}>{t("rest.email_the_club")}</a>
                )}
                {club.website && (
                  <a className="btn lp-btn" href={club.website} rel="noreferrer noopener" target="_blank">{t("rest.their_website")}</a>
                )}
              </div>
            )}
          </div>
          {(played || batters.length > 0 || bowlers.length > 0) && (
            <section className="honours" aria-label={played ? t("cl.season_record", { season: played.season }) : t("rest.leading_the_way")}>
              {played && <h2>{t("eng.season_n", { season: played.season })}</h2>}
              <dl>
                {played && (
                  <div><dt>{t("eng.won")}</dt><dd>{t("eng.won_of_n", { won: played.won, played: played.played })}</dd></div>
                )}
                {batters.map((p, i) => (
                  <div key={`r${i}`}><dt>{i === 0 && t("eng.most_runs")}<b>{p.player_name}</b></dt><dd>{p.runs}</dd></div>
                ))}
                {bowlers.map((p, i) => (
                  <div key={`w${i}`}><dt>{i === 0 && t("eng.most_wickets")}<b>{p.player_name}</b></dt><dd>{p.wickets}</dd></div>
                ))}
              </dl>
            </section>
          )}
        </div>
      </section>

      <div className="eng-band">
        <div className="eng-wrap club-cols">
          {page.fixtures.length > 0 && (
            <section>
              <h2>{t("rest.next_up")}</h2>
              <ul className="ruled">
                {page.fixtures.map((f, i) => (
                  <li key={i}><time dateTime={f.start_at}>{when(f.start_at)}</time><b>{f.title}</b></li>
                ))}
              </ul>
            </section>
          )}
          {club.about && (
            <section>
              <h2>{t("rest.about_the_club")}</h2>
              {club.about.split("\n").filter(Boolean).map((line, i) => <p className="eng-sub" key={i}>{line}</p>)}
            </section>
          )}
          {page.icon_player && (
            <section className="club-face">
              <Avatar name={page.icon_player.name} url={page.icon_player.avatar_url} size={96} />
              <div>
                <p>{t("rest.icon_player")}</p>
                <h2>{page.icon_player.name}</h2>
                {page.icon_player.position && <p>{page.icon_player.position}</p>}
              </div>
            </section>
          )}
        </div>
      </div>

      <section className="eng-band plain">
        <div className="eng-wrap eng-copy">
          <h2>{t("rest.fancy_a_game")}</h2>
          <p className="eng-sub">{t("rest.new_players_are_welcome_get_in_touch_a")}</p>
          {club.contact_email && <a className="btn primary lp-btn" href={`mailto:${club.contact_email}`}>{t("rest.email_the_club")}</a>}
          <p className="live-fine">{t("eng.kept_on", { brand: brand.name })}</p>
        </div>
      </section>
    </main>
  );
}
