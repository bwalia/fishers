import Link from "next/link";
import type { ReactNode } from "react";
import type { Locale, T } from "@/lib/i18n";
import { dayLabel, monthLabel, monthName, RELATED_PAGES, type Post } from "@/lib/blog";
import {
  archiveHref,
  buildArchiveTree,
  recentWeeks,
  relatedPages,
  relatedPosts,
  type TocEntry,
} from "@/lib/blog-archive";
import { BlogArchiveTree, type ArchiveYearView } from "@/components/BlogArchiveTree";
import { CountBadge } from "@/components/CountBadge";
import { TableOfContents } from "@/components/TableOfContents";

/// The column beside a post: where you are in it, what else there is and
/// when it was written, and what is related to it.
///
/// Rendered on the server from the same post list `/blog` reads, so every
/// count and link is the live one — a post added to `blog.tsx` moves the
/// counts the next time a page is rendered, and nothing here is typed in.
/// `children` is whatever else the post's own page wants at the foot of the
/// column (the app download block).
export function BlogSidebar({
  post,
  posts,
  toc,
  t,
  locale,
  children,
}: {
  post: Post;
  posts: readonly Post[];
  toc: readonly TocEntry[];
  t: T;
  locale: Locale;
  children?: ReactNode;
}) {
  const postsLabel = (count: number) => t("blog.posts", { count });
  const tree = buildArchiveTree(posts);
  const years: ArchiveYearView[] = tree.years.map((y) => ({
    year: y.year,
    href: archiveHref({ year: y.year }),
    count: y.count,
    countLabel: postsLabel(y.count),
    months: y.months.map((m) => ({
      key: `${y.year}-${m.month}`,
      label: monthName(m.month, locale),
      href: archiveHref({ year: y.year, month: m.month }),
      count: m.count,
      countLabel: postsLabel(m.count),
    })),
  }));
  const weeks = recentWeeks(posts, 4);
  const related = relatedPosts(post, posts, 5);
  const pages = relatedPages(post, RELATED_PAGES, 3).filter((p) => p.href !== `/blog/${post.slug}`);
  const weekLabel = (start: string) => t("blog.week_of", { date: dayLabel(start, locale) });

  return (
    <aside className="post-aside blog-sidebar" aria-label={t("blog.sidebar")}>
      {toc.length > 1 && <TableOfContents entries={toc} label={t("blog.contents")} />}

      <nav className="blog-side-section" aria-labelledby="blog-archive-h">
        <h2 id="blog-archive-h">{t("blog.archive")}</h2>
        <dl className="archive-now">
          <div className="archive-row">
            <dt>{t("blog.this_week")}</dt>
            <dd>
              {/* An empty week or month is said, not linked: its archive page
                  would be a 404, and a sidebar should not send anyone there. */}
              {tree.thisWeek.count ? (
                <Link href={archiveHref({ week: tree.thisWeek.start })} className="archive-link">
                  {weekLabel(tree.thisWeek.start)}
                </Link>
              ) : (
                <span className="archive-empty">{weekLabel(tree.thisWeek.start)}</span>
              )}
              <CountBadge count={tree.thisWeek.count} label={postsLabel(tree.thisWeek.count)} />
            </dd>
          </div>
          <div className="archive-row">
            <dt>{t("blog.this_month")}</dt>
            <dd>
              {tree.thisMonth.count ? (
                <Link href={archiveHref(tree.thisMonth)} className="archive-link">
                  {monthLabel(tree.thisMonth.year, tree.thisMonth.month, locale)}
                </Link>
              ) : (
                <span className="archive-empty">{monthLabel(tree.thisMonth.year, tree.thisMonth.month, locale)}</span>
              )}
              <CountBadge count={tree.thisMonth.count} label={postsLabel(tree.thisMonth.count)} />
            </dd>
          </div>
        </dl>
        <BlogArchiveTree
          years={years}
          openYear={Number(post.date.slice(0, 4)) || null}
          showLabel={t("blog.show_months", { year: "{year}" })}
          hideLabel={t("blog.hide_months", { year: "{year}" })}
        />
      </nav>

      {weeks.length > 0 && (
        <nav className="blog-side-section" aria-labelledby="blog-weeks-h">
          <h2 id="blog-weeks-h">{t("blog.recent_weeks")}</h2>
          <ul className="archive-list">
            {weeks.map((w) => (
              <li key={w.start} className="archive-row">
                <Link href={archiveHref({ week: w.start })} className="archive-link">
                  {weekLabel(w.start)}
                </Link>
                <CountBadge count={w.count} label={postsLabel(w.count)} />
              </li>
            ))}
          </ul>
        </nav>
      )}

      <div className="blog-side-section">
        <Link href={archiveHref()} className="archive-all">
          {t("blog.full_archive")} <span aria-hidden="true">→</span>
        </Link>
      </div>

      {(related.length > 0 || pages.length > 0) && (
        <nav className="blog-side-section" aria-labelledby="blog-related-h">
          <h2 id="blog-related-h">{t("blog.related")}</h2>
          <ul className="archive-list related-list">
            {related.map((p) => (
              <li key={p.slug}>
                <Link href={`/blog/${p.slug}`} className="archive-link">
                  {p.title}
                </Link>
              </li>
            ))}
            {pages.map((p) => (
              <li key={p.href}>
                <Link href={p.href} className="archive-link">
                  {t(p.label)}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
      )}

      {children}
    </aside>
  );
}
