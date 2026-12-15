/// The blog sidebar's and archive's arithmetic: weeks, months, years, the
/// recent weeks, related posts and heading anchors.
///
/// Pure on purpose — no React, no `@/` imports — so `npm test` can import it
/// with plain `node --test` (see blog-archive.test.mjs), and so the sidebar,
/// the archive pages and the sitemap all count the same way.
///
/// A post's date is a day ("2026-11-01"), not an instant, so there is no
/// timezone in the grouping at all. Weeks start on Monday. "Today" is the day
/// in the UK, where the clubs are, so "this week" turns over at a British
/// midnight rather than a server's.

export const ARCHIVE_BASE = "/blog/archive";
export const TZ = "Europe/London";

/// What the archive needs of a post. `Post` in blog.tsx is a superset.
export type ArchivePost = {
  slug: string;
  title: string;
  /// ISO day, "YYYY-MM-DD".
  date: string;
  tags?: readonly string[];
  categories?: readonly string[];
};

export type Period = { year?: number; month?: number; week?: string };

const pad = (n: number) => String(n).padStart(2, "0");

/// "YYYY-MM-DD" → a Date at noon UTC, so no timezone moves it a day.
const noon = (day: string) => new Date(`${day}T12:00:00Z`);
const iso = (d: Date) => `${d.getUTCFullYear()}-${pad(d.getUTCMonth() + 1)}-${pad(d.getUTCDate())}`;

export function isDay(s: string | undefined | null): s is string {
  return /^\d{4}-\d{2}-\d{2}$/.test(s ?? "") && !Number.isNaN(noon(s as string).getTime()) && iso(noon(s as string)) === s;
}

/// Today in the UK, as "YYYY-MM-DD".
export function today(now: Date = new Date()): string {
  const p = Object.fromEntries(
    new Intl.DateTimeFormat("en-GB", { timeZone: TZ, year: "numeric", month: "2-digit", day: "2-digit" })
      .formatToParts(now)
      .map((x) => [x.type, x.value]),
  );
  return `${p.year}-${p.month}-${p.day}`;
}

export function addDays(day: string, n: number): string {
  const d = noon(day);
  d.setUTCDate(d.getUTCDate() + n);
  return iso(d);
}

/// The Monday that starts the week holding `day`.
export function weekStart(day: string): string {
  const d = noon(day);
  return addDays(day, -((d.getUTCDay() + 6) % 7));
}

const yearOf = (day: string) => Number(day.slice(0, 4));
const monthOf = (day: string) => Number(day.slice(5, 7));

export function archiveHref({ year, month, week }: Period = {}): string {
  if (week) return `${ARCHIVE_BASE}/week/${week}`;
  if (year && month) return `${ARCHIVE_BASE}/${year}/${pad(month)}`;
  if (year) return `${ARCHIVE_BASE}/${year}`;
  return ARCHIVE_BASE;
}

export const newestFirst = <P extends ArchivePost>(posts: readonly P[]): P[] =>
  posts.filter((p) => isDay(p.date)).sort((a, b) => b.date.localeCompare(a.date));

export type ArchiveTree = {
  years: { year: number; count: number; months: { month: number; count: number }[] }[];
  thisWeek: { start: string; count: number };
  thisMonth: { year: number; month: number; count: number };
};

/// Years with posts (newest first), each with its months (newest first) and
/// their counts — only periods that have posts — plus this week and this
/// month, which are shown even when they are empty.
export function buildArchiveTree(posts: readonly ArchivePost[], now: string = today()): ArchiveTree {
  const years = new Map<number, Map<number, number>>();
  const week = weekStart(now);
  const thisWeek = { start: week, count: 0 };
  const thisMonth = { year: yearOf(now), month: monthOf(now), count: 0 };
  for (const p of posts) {
    if (!isDay(p.date)) continue;
    const y = yearOf(p.date);
    const m = monthOf(p.date);
    const months = years.get(y) ?? new Map<number, number>();
    months.set(m, (months.get(m) ?? 0) + 1);
    years.set(y, months);
    if (weekStart(p.date) === week) thisWeek.count++;
    if (y === thisMonth.year && m === thisMonth.month) thisMonth.count++;
  }
  return {
    years: [...years.entries()]
      .sort((a, b) => b[0] - a[0])
      .map(([year, months]) => ({
        year,
        count: [...months.values()].reduce((a, b) => a + b, 0),
        months: [...months.entries()].sort((a, b) => b[0] - a[0]).map(([month, count]) => ({ month, count })),
      })),
    thisWeek,
    thisMonth,
  };
}

/// The latest `n` weeks that have posts, newest first.
export function recentWeeks(posts: readonly ArchivePost[], n = 4): { start: string; count: number }[] {
  const weeks = new Map<string, number>();
  for (const p of posts) if (isDay(p.date)) weeks.set(weekStart(p.date), (weeks.get(weekStart(p.date)) ?? 0) + 1);
  return [...weeks.entries()]
    .sort((a, b) => b[0].localeCompare(a[0]))
    .slice(0, n)
    .map(([start, count]) => ({ start, count }));
}

/// The posts in a period, newest first.
export function filterPosts<P extends ArchivePost>(posts: readonly P[], { year, month, week }: Period = {}): P[] {
  return newestFirst(posts).filter((p) => {
    if (week) return weekStart(p.date) === week;
    return (!year || yearOf(p.date) === year) && (!month || monthOf(p.date) === month);
  });
}

const STOP = new Set(
  ("a an and are as at be by can do for from has have how in into is it its of on or our that the their them they this " +
    "to was what when where which who why will with you your not but all more than then out now")
    .split(" "),
);

export function words(s: string): Set<string> {
  return new Set(
    s
      .toLowerCase()
      .split(/[^\p{L}\p{N}]+/u)
      .filter((w) => w.length > 2 && !STOP.has(w) && !/^\d+$/.test(w)),
  );
}

const overlap = (a: Set<string>, b: Set<string>) => [...a].filter((x) => b.has(x)).length;
const termsOf = (p: ArchivePost) => ({ cats: new Set(p.categories ?? []), tags: new Set(p.tags ?? []) });

/// Other posts sharing categories or tags (3 points each) or title words (1
/// each), best first and newest breaking ties. A post that shares nothing is
/// left out: the list is never padded with whatever is newest.
export function relatedPosts<P extends ArchivePost>(current: ArchivePost, posts: readonly P[], n = 5): P[] {
  const mine = termsOf(current);
  const title = words(current.title);
  return posts
    .filter((p) => p.slug !== current.slug)
    .map((p) => {
      const t = termsOf(p);
      const score = 3 * (overlap(mine.cats, t.cats) + overlap(mine.tags, t.tags)) + overlap(title, words(p.title));
      return { p, score };
    })
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score || b.p.date.localeCompare(a.p.date))
    .slice(0, n)
    .map((r) => r.p);
}

/// Site pages from a keyword map (configuration) whose keyword is one of the
/// post's tags or categories, or a word or phrase of its title.
export function relatedPages<L extends { keywords: readonly string[] }>(current: ArchivePost, pages: readonly L[], n = 3): L[] {
  const terms = new Set([...(current.tags ?? []), ...(current.categories ?? [])].map((x) => x.toLowerCase()));
  const title = ` ${current.title.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ")} `;
  return pages
    .filter((pg) =>
      pg.keywords.some((k) => {
        const kw = k.toLowerCase();
        return terms.has(kw) || title.includes(` ${kw.replace(/[^\p{L}\p{N}]+/gu, " ").trim()} `);
      }),
    )
    .slice(0, n);
}

/// A heading's anchor: its words, lower-cased and hyphenated.
export function slugify(text: string): string {
  return (
    text
      .toLowerCase()
      .normalize("NFKD")
      .replace(/[̀-ͯ]/g, "")
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/(^-|-$)/g, "")
      .slice(0, 60)
      .replace(/-$/, "") || "section"
  );
}

/// `base`, or `base-2`, `base-3`… — whichever is not yet in `used` (and
/// records it), so two headings with the same words get different anchors.
export function uniqueId(base: string, used: Set<string>): string {
  let id = base;
  for (let n = 2; used.has(id); n++) id = `${base}-${n}`;
  used.add(id);
  return id;
}

export type TocEntry = { id: string; text: string; level: 2 | 3 };

/// The contents of a list of headings: ids kept where a heading has one,
/// otherwise made from its words and de-duplicated.
export function extractToc(headings: readonly { text: string; level: 2 | 3; id?: string }[]): TocEntry[] {
  const used = new Set(headings.map((h) => h.id).filter((x): x is string => Boolean(x)));
  return headings.map((h) => ({ id: h.id || uniqueId(slugify(h.text), used), text: h.text, level: h.level }));
}

/// A period from the archive's URL segments, or null when they do not name
/// one: a year is four digits, a month two (01–12), a week the Monday it
/// starts on. Anything else is a 404 rather than a guess.
export function parsePeriod(seg: { year?: string; month?: string; week?: string }): Period | null {
  if (seg.week !== undefined) return isDay(seg.week) && weekStart(seg.week) === seg.week ? { week: seg.week } : null;
  if (seg.year === undefined) return {};
  if (!/^\d{4}$/.test(seg.year)) return null;
  const year = Number(seg.year);
  if (seg.month === undefined) return { year };
  if (!/^(0[1-9]|1[0-2])$/.test(seg.month)) return null;
  return { year, month: Number(seg.month) };
}

/// `?page=` as a page number: absent is page 1, anything that is not a whole
/// number from 1 up is null (a 404).
export function parsePage(raw: string | string[] | undefined): number | null {
  if (raw === undefined) return 1;
  if (typeof raw !== "string" || !/^[1-9]\d*$/.test(raw)) return null;
  return Number(raw);
}

export const ARCHIVE_PAGE_SIZE = 20;

/// One page of a list, and how many pages there are. Null past the end.
export function paginate<P>(items: readonly P[], page: number, size = ARCHIVE_PAGE_SIZE): { items: P[]; pages: number } | null {
  const pages = Math.max(1, Math.ceil(items.length / size));
  if (page > pages) return null;
  return { items: items.slice((page - 1) * size, page * size), pages };
}
