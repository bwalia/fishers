import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { FieldArt } from "@/components/look/Board";
import { brand, look } from "@/brand.generated";
import { isAudience } from "@/lib/audiences";
import { getT } from "@/lib/i18n/server";

type Props = { params: Promise<{ who: string }> };

export async function generateMetadata({ params }: Props): Promise<Metadata> {
  const { who } = await params;
  if (!look || !isAudience(who)) return {};
  const t = await getT();
  return {
    title: `${t(`eng.${who}_h`)} — ${brand.name}`,
    description: t(`eng.${who}_lead`),
    alternates: { canonical: `/for/${who}` },
  };
}

/// `/for/clubs`, `/for/captains`, `/for/scorers`, `/for/players`: what the app
/// does for one kind of person, in three lines. Under `/for/` because `/clubs`
/// and `/players` are already screens in the app.
export default async function AudiencePage({ params }: Props) {
  const { who } = await params;
  if (!look || !isAudience(who)) notFound();
  const t = await getT();
  const points = [
    [t(`eng.${who}_1`), t(`eng.${who}_1b`)],
    [t(`eng.${who}_2`), t(`eng.${who}_2b`)],
    [t(`eng.${who}_3`), t(`eng.${who}_3b`)],
  ];
  return (
    <main id="main" className="eng-page">
      <section className="eng-hero short on-pavilion">
        <FieldArt />
        <div className="eng-wrap">
          <div className="eng-copy">
            <p className="eng-eyebrow">{t(`eng.nav_${who}`)}</p>
            <h1>{t(`eng.${who}_h`)}</h1>
            <p className="eng-lead">{t(`eng.${who}_lead`)}</p>
            <div className="lp-actions">
              {who === "clubs" ? (
                <Link className="btn primary lp-btn" href="/register?as=secretary">{t("rest.start_your_club")}</Link>
              ) : (
                <Link className="btn primary lp-btn" href="/register?as=player">{t("nav.join")}</Link>
              )}
            </div>
          </div>
        </div>
      </section>
      <section className="eng-band">
        <div className="eng-wrap">
          <ol className="eng-points">
            {points.map(([head, body]) => (
              <li key={head}>
                <h2>{head}</h2>
                <p>{body}</p>
              </li>
            ))}
          </ol>
          <Link className="eng-link" href="/guide">{t("eng.more_help")}</Link>
        </div>
      </section>
    </main>
  );
}
