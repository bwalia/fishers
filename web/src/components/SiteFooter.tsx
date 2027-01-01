import Link from "next/link";
import { BrandMark } from "@/components/BrandMark";
import { brand, look } from "@/brand.generated";
import { AUDIENCES } from "@/lib/audiences";
import { getT } from "@/lib/i18n/server";
import { appVersion } from "@/lib/version";
import { StoreBadges } from "@/components/AppStoreBadge";
import { postsForBrand } from "@/lib/blog";

/// The bottom of every page: what the thing is, where the legal pages are,
/// and which build you are looking at.
///
/// A server component, so none of this costs the browser any JavaScript — and
/// so the links are in the HTML a crawler reads, which is half the point of
/// having them. The other half is that App Store review, the ICO and anybody
/// deciding whether to trust a club's data to us all look for exactly these
/// links in exactly this place.
export async function SiteFooter() {
  const t = await getT();
  const version = await appVersion();
  const year = new Date().getFullYear();
  const hasBlog = postsForBrand().length > 0;

  return (
    <footer className="site-foot">
      <div className="site-foot-in">
        <div className="site-foot-brand">
          <p className="site-foot-name">
            <BrandMark size={36} />
            {brand.name}
          </p>
          <p className="muted">{t(look ? "eng.line" : "foot.blurb")}</p>
          {brand.appStoreUrl && (
            <div className="site-foot-app">
              <p className="site-foot-app-head">
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img src="/icon-192.png" width={44} height={44} alt="" />
                <span>
                  <strong>{t("foot.get_the_app")}</strong>
                  <span className="muted">{t(brand.googlePlayUrl ? "foot.app_line_both" : "foot.app_line")}</span>
                </span>
              </p>
              <StoreBadges t={t} height={44} />
            </div>
          )}
        </div>

        <nav className="site-foot-cols" aria-label={t("foot.label")}>
          <div className="site-foot-col">
            <h2>{t("foot.the_app")}</h2>
            <Link href="/tour">{t("foot.tour")}</Link>
            {look ? (
              <>
                <Link href="/guide">{t("eng.help_guide")}</Link>
                {AUDIENCES.map((who) => <Link key={who} href={`/for/${who}`}>{t(`eng.nav_${who}`)}</Link>)}
              </>
            ) : (
              <Link href="/docs">{t("foot.guide")}</Link>
            )}
            <Link href="/hire">{t("nav.hire")}</Link>
            {hasBlog && <Link href="/blog">{t("foot.blog")}</Link>}
          </div>

          <div className="site-foot-col">
            <h2>{t("foot.your_account")}</h2>
            <Link href="/profile">{t("nav.profile")}</Link>
            <Link href="/forgot">{t("foot.forgot_password")}</Link>
            <Link href="/delete-account">{t("foot.delete_account")}</Link>
          </div>

          <div className="site-foot-col">
            <h2>{t("foot.legal")}</h2>
            <Link href="/privacy">{t("rest.privacy")}</Link>
            <Link href="/terms">{t("foot.terms")}</Link>
            <Link href="/sitemap.xml">{t("foot.sitemap")}</Link>
          </div>

          <div className="site-foot-col">
            <h2>{t("foot.get_in_touch")}</h2>
            <Link href="/support">{t("sup.support")}</Link>
            {look && <Link href="/docs">{t("eng.developers")}</Link>}
            <a href={`mailto:${brand.supportEmail}`}>{brand.supportEmail}</a>
          </div>
        </nav>
      </div>

      <div className="site-foot-bar">
        <p className="muted">
          © {year} {brand.legalName}. {t("foot.rights")}
          {look && <> {t("eng.part_of")}.</>}
        </p>
        {version && look && <p className="muted">{t("eng.version", { v: version.tag.replace(/^v/, "") })}</p>}
        {version && !look && (
          <a
            className="site-foot-build"
            href={version.url}
            rel="noreferrer noopener"
            target="_blank"
            title={t("foot.build_on_github")}
          >
            {version.tag}
          </a>
        )}
      </div>
    </footer>
  );
}
