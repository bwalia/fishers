import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { brand, look } from "@/brand.generated";
import { getT } from "@/lib/i18n/server";
import type { Key } from "@/lib/i18n/en";

/// Each answer names the button as the app names it. When a button is renamed,
/// change it here too: a guide that points at a button nobody can find is worse
/// than none.
const TOPICS: { id: string; title: Key; steps: Key[] }[] = [
  { id: "join", title: "gd.join", steps: ["gd.join_1", "gd.join_2", "gd.join_3"] },
  { id: "start", title: "gd.start", steps: ["gd.start_1", "gd.start_2", "gd.start_3"] },
  { id: "available", title: "gd.avail", steps: ["gd.avail_1", "gd.avail_2"] },
  { id: "pick", title: "gd.pick", steps: ["gd.pick_1", "gd.pick_2"] },
  { id: "score", title: "gd.score", steps: ["gd.score_1", "gd.score_2", "gd.score_3", "gd.score_4"] },
  { id: "signal", title: "gd.signal", steps: ["gd.signal_1", "gd.signal_2", "gd.signal_3"] },
  { id: "share", title: "gd.share", steps: ["gd.share_1", "gd.share_2"] },
  { id: "language", title: "gd.lang", steps: ["gd.lang_1"] },
];

export async function generateMetadata(): Promise<Metadata> {
  if (!look) return {};
  const t = await getT();
  return {
    title: `${t("eng.help_guide")} — ${brand.name}`,
    description: t("gd.intro"),
    alternates: { canonical: "/guide" },
  };
}

/// The help guide for players, captains and scorers. The footer's "Guide" used
/// to open the API docs, which helps nobody at a ground. Static, like the
/// support page: somebody who is stuck may be stuck because nothing loads.
export default async function GuidePage() {
  if (!look) notFound();
  const t = await getT();
  return (
    <main id="main" className="guide">
      <header>
        <h1>{t("eng.help_guide")}</h1>
        <p className="eng-sub">{t("gd.intro")}</p>
      </header>
      <nav aria-label={t("gd.contents")}>
        <h2>{t("gd.contents")}</h2>
        <ul>
          {TOPICS.map((x) => <li key={x.id}><a href={`#${x.id}`}>{t(x.title)}</a></li>)}
        </ul>
      </nav>
      <div className="guide-topics">
        {TOPICS.map((x) => (
          <section key={x.id} id={x.id}>
            <h2>{t(x.title)}</h2>
            <ol>{x.steps.map((s) => <li key={s}>{t(s)}</li>)}</ol>
          </section>
        ))}
        <section id="help">
          <h2>{t("gd.stuck")}</h2>
          <p>{t("gd.stuck_body")} <a href={`mailto:${brand.supportEmail}`}>{brand.supportEmail}</a></p>
        </section>
      </div>
    </main>
  );
}
