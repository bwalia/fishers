import type { Metadata } from "next";
import Link from "next/link";
import { notFound } from "next/navigation";
import { brand } from "@/brand.generated";
import { getLocale, getT } from "@/lib/i18n/server";
import type { Locale, T } from "@/lib/i18n";
import { dayLabel, formatDate, monthLabel, monthName, postsForBrand } from "@/lib/blog";
import {
  addDays,
  archiveHref,
  buildArchiveTree,
  filterPosts,
  paginate,
  parsePage,
  recentWeeks,
  type Period,
} from "@/lib/blog-archive";
import { CountBadge } from "@/components/CountBadge";

/// The blog's archive: every post, or a year's, a month's or a week's, a page
/// at a time. One component behind the four routes under /blog/archive, so
/// they cannot drift apart.
///
/// Every filter is a link to a path, not a control that rewrites the list in
/// place, so each view has its own URL a crawler can follow and a reader can
/// share. A period with no posts is a 404 — the sidebar never links to one.

type SearchParams = Promise<{ page?: string | string[] }>;

function periodLabel(period: Period, t: T, locale: Locale): string | null {
  if (period.week) return t("blog.week_of", { date: dayLabel(period.week, locale) });
  if (period.year && period.month) return monthLabel(period.year, period.month, locale);
  if (period.year) return String(period.year);
  return null;
}

/// The posts on this view, or a 404: an unknown brand blog, an empty period,
/// or a page past the end.
async function resolve(period: Period | null, searchParams: SearchParams) {
  if (!period) notFound();
  const all = postsForBrand();
  if (!all.length) notFound();
  const matching = filterPosts(all, period);
  if (!matching.length) notFound();
  const page = parsePage((await searchParams).page);
  const slice = page === null ? null : paginate(matching, page);
  if (page === null || !slice) notFound();
  return { all, matching, page, ...slice };
}

const withPage = (href: string, page: number) => (page > 1 ? `${href}?page=${page}` : href);

export async function archiveMetadata(period: Period | null, searchParams: SearchParams): Promise<Metadata> {
  if (!period || !postsForBrand().length) return {};
  const t = await getT();
  const locale = await getLocale();
  const label = periodLabel(period, t, locale);
  const page = parsePage((await searchParams).page) ?? 1;
  const pages = paginate(filterPosts(postsForBrand(), period), page)?.pages ?? 1;
  const title = [t("blog.archive_title"), label, page > 1 ? t("blog.page_of", { page, pages }) : null]
    .filter(Boolean)
    .join(" — ");
  return {
    title: `${title} — ${brand.name}`,
    description: label ? t("blog.archive_from", { period: label }) : t("blog.archive_intro", { brand: brand.name }),
    alternates: { canonical: withPage(archiveHref(period), page) },
  };
}

export async function BlogArchivePage({ period, searchParams }: { period: Period | null; searchParams: SearchParams }) {
  const { all, matching, page, pages, items } = await resolve(period, searchParams);
  const p = period as Period;
  const t = await getT();
  const locale = await getLocale();
  const label = periodLabel(p, t, locale);
  const tree = buildArchiveTree(all);
  const weeks = recentWeeks(all, 4);
  const yearInView = p.year ?? (p.week ? Number(p.week.slice(0, 4)) : undefined);
  const monthsOfYear = tree.years.find((y) => y.year === yearInView)?.months ?? [];
  const here = archiveHref(p);
  const postsLabel = (count: number) => t("blog.posts", { count });

  return (
    <main id="main" className="reading blog-archive">
      <section className="hero">
        <Link href="/blog" className="post-back">
          <span aria-hidden="true">←</span> {t("blog.back")}
        </Link>
        <h1>{label ? `${t("blog.archive_title")}: ${label}` : t("blog.archive_title")}</h1>
        <p>
          {p.week
            ? t("blog.week_range", { start: dayLabel(p.week, locale), end: dayLabel(addDays(p.week, 6), locale) })
            : label
              ? t("blog.archive_from", { period: label })
              : t("blog.archive_intro", { brand: brand.name })}{" "}
          <CountBadge count={matching.length} label={postsLabel(matching.length)} />
        </p>
      </section>

      <nav className="archive-filters" aria-label={t("blog.archive_filter")}>
        <div className="archive-filter-row">
          <span className="archive-filter-label">{t("blog.year")}</span>
          <ul>
            <li>
              <Link href={archiveHref()} className="chip archive-chip" aria-current={!p.year && !p.week ? "page" : undefined}>
                {t("blog.all_years")}
              </Link>
            </li>
            {tree.years.map((y) => (
              <li key={y.year}>
                <Link
                  href={archiveHref({ year: y.year })}
                  className="chip archive-chip"
                  aria-current={p.year === y.year && !p.month ? "page" : undefined}
                >
                  {y.year} <CountBadge count={y.count} label={postsLabel(y.count)} />
                </Link>
              </li>
            ))}
          </ul>
        </div>
        {yearInView && monthsOfYear.length > 0 && (
          <div className="archive-filter-row">
            <span className="archive-filter-label">{t("blog.month_in", { year: yearInView })}</span>
            <ul>
              {monthsOfYear.map((m) => (
                <li key={m.month}>
                  <Link
                    href={archiveHref({ year: yearInView, month: m.month })}
                    className="chip archive-chip"
                    aria-current={p.year === yearInView && p.month === m.month ? "page" : undefined}
                  >
                    {monthName(m.month, locale)} <CountBadge count={m.count} label={postsLabel(m.count)} />
                  </Link>
                </li>
              ))}
            </ul>
          </div>
        )}
        {weeks.length > 0 && (
          <div className="archive-filter-row">
            <span className="archive-filter-label">{t("blog.recent_weeks")}</span>
            <ul>
              {weeks.map((w) => (
                <li key={w.start}>
                  <Link
                    href={archiveHref({ week: w.start })}
                    className="chip archive-chip"
                    aria-current={p.week === w.start ? "page" : undefined}
                  >
                    {t("blog.week_of", { date: dayLabel(w.start, locale) })}{" "}
                    <CountBadge count={w.count} label={postsLabel(w.count)} />
                  </Link>
                </li>
              ))}
            </ul>
          </div>
        )}
      </nav>

      <ul className="blog-list">
        {items.map((post) => (
          <li key={post.slug} className="panel blog-card">
            <time dateTime={post.date} className="muted">
              {formatDate(post.date, locale)}
            </time>
            <h2>
              <Link href={`/blog/${post.slug}`}>{post.title}</Link>
            </h2>
            <p>{post.summary}</p>
            {post.tags && post.tags.length > 0 && (
              <ul className="archive-tags">
                {post.tags.map((tag) => (
                  <li key={tag}>{tag}</li>
                ))}
              </ul>
            )}
          </li>
        ))}
      </ul>

      {pages > 1 && (
        <nav className="pager" aria-label={t("blog.archive_pages")}>
          <span>{t("blog.page_of", { page, pages })}</span>
          <span className="pager-buttons">
            {page > 1 && (
              <Link href={withPage(here, page - 1)} className="btn sm" rel="prev">
                {t("blog.newer")}
              </Link>
            )}
            {page < pages && (
              <Link href={withPage(here, page + 1)} className="btn sm" rel="next">
                {t("blog.older")}
              </Link>
            )}
          </span>
        </nav>
      )}
    </main>
  );
}
