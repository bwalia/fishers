// `npm test` from web/ — the blog sidebar's and archive's arithmetic
// (blog-archive.ts): Monday weeks, counts, recent weeks, related posts and
// heading anchors.

import assert from "node:assert/strict";
import { test } from "node:test";

import {
  archiveHref,
  buildArchiveTree,
  extractToc,
  filterPosts,
  isDay,
  paginate,
  parsePage,
  parsePeriod,
  recentWeeks,
  relatedPages,
  relatedPosts,
  today,
  weekStart,
} from "./blog-archive.ts";

const post = (slug, date, tags = [], title = slug) => ({ slug, date, tags, title });
const posts = [
  post("a", "2026-12-14", ["release", "ios"], "Scoring on the iPhone"),
  post("b", "2026-12-13", ["release"], "Release notes for December"),
  post("c", "2026-11-01", [], "Live scoring for every match"),
  post("d", "2025-03-30", [], "Unrelated"),
];

test("weeks start on Monday", () => {
  assert.equal(weekStart("2026-12-14"), "2026-12-14"); // a Monday
  assert.equal(weekStart("2026-12-13"), "2026-12-07"); // a Sunday
  assert.equal(weekStart("2026-12-20"), "2026-12-14");
  assert.equal(weekStart("2026-01-01"), "2025-12-29"); // across a year
  assert.equal(weekStart("2025-03-30"), "2025-03-24"); // the clock-change Sunday
});

test("today is the UK day", () => {
  // 23:30 UTC on 30 June is 00:30 BST on 1 July.
  assert.equal(today(new Date("2025-06-30T23:30:00Z")), "2025-07-01");
  assert.equal(today(new Date("2026-12-15T10:00:00Z")), "2026-12-15");
});

test("days are validated", () => {
  assert.ok(isDay("2026-12-14"));
  assert.ok(!isDay("2026-02-30"));
  assert.ok(!isDay("2026-1-1"));
  assert.ok(!isDay(undefined));
});

test("the archive tree counts years, months, this week and this month", () => {
  const tree = buildArchiveTree(posts, "2026-12-15");
  assert.deepEqual(tree.years.map((y) => [y.year, y.count]), [[2026, 3], [2025, 1]]);
  assert.deepEqual(tree.years[0].months, [{ month: 12, count: 2 }, { month: 11, count: 1 }]);
  assert.deepEqual(tree.thisWeek, { start: "2026-12-14", count: 1 });
  assert.deepEqual(tree.thisMonth, { year: 2026, month: 12, count: 2 });
  // An empty month still reports itself, with nothing in it.
  assert.deepEqual(buildArchiveTree(posts, "2027-02-03").thisMonth, { year: 2027, month: 2, count: 0 });
});

test("recent weeks are the latest weeks that have posts", () => {
  assert.deepEqual(recentWeeks(posts, 3), [
    { start: "2026-12-14", count: 1 },
    { start: "2026-12-07", count: 1 },
    { start: "2026-10-26", count: 1 },
  ]);
});

test("filters and links", () => {
  assert.deepEqual(filterPosts(posts, { year: 2026, month: 12 }).map((p) => p.slug), ["a", "b"]);
  assert.deepEqual(filterPosts(posts, { week: "2026-12-07" }).map((p) => p.slug), ["b"]);
  assert.deepEqual(filterPosts(posts, { year: 2025 }).map((p) => p.slug), ["d"]);
  assert.equal(archiveHref({ year: 2026, month: 3 }), "/blog/archive/2026/03");
  assert.equal(archiveHref({ week: "2026-12-14" }), "/blog/archive/week/2026-12-14");
  assert.equal(archiveHref(), "/blog/archive");
});

test("related posts share something, and are never padded", () => {
  // b shares a tag (3); c shares the word "scoring" (1).
  assert.deepEqual(relatedPosts(posts[0], posts).map((p) => p.slug), ["b", "c"]);
  assert.deepEqual(relatedPosts(posts[3], posts), []);
  const pages = [
    { href: "/tour", keywords: ["scoring"] },
    { href: "/support", keywords: ["help"] },
  ];
  assert.deepEqual(relatedPages(posts[0], pages).map((p) => p.href), ["/tour"]);
  assert.deepEqual(relatedPages(posts[3], pages), []);
});

test("heading anchors are de-duplicated and existing ids kept", () => {
  const toc = extractToc([
    { text: "Why we built it", level: 2 },
    { text: "What's in 1.0", level: 2 },
    { text: "Why we built it", level: 3 },
    { text: "Kept", level: 2, id: "why-we-built-it-2" },
  ]);
  assert.deepEqual(toc.map((h) => h.id), ["why-we-built-it", "what-s-in-1-0", "why-we-built-it-3", "why-we-built-it-2"]);
});

test("archive URLs parse to periods, and nonsense does not", () => {
  assert.deepEqual(parsePeriod({}), {});
  assert.deepEqual(parsePeriod({ year: "2026" }), { year: 2026 });
  assert.deepEqual(parsePeriod({ year: "2026", month: "03" }), { year: 2026, month: 3 });
  assert.equal(parsePeriod({ year: "2026", month: "3" }), null);
  assert.equal(parsePeriod({ year: "2026", month: "13" }), null);
  assert.equal(parsePeriod({ year: "26" }), null);
  assert.deepEqual(parsePeriod({ week: "2026-12-14" }), { week: "2026-12-14" });
  assert.equal(parsePeriod({ week: "2026-12-15" }), null); // a Tuesday
  assert.equal(parsePeriod({ week: "2026-02-30" }), null);
});

test("pages", () => {
  assert.equal(parsePage(undefined), 1);
  assert.equal(parsePage("3"), 3);
  assert.equal(parsePage("0"), null);
  assert.equal(parsePage("x"), null);
  const items = Array.from({ length: 45 }, (_, i) => i);
  assert.deepEqual(paginate(items, 3, 20), { items: [40, 41, 42, 43, 44], pages: 3 });
  assert.equal(paginate(items, 4, 20), null);
  assert.deepEqual(paginate([], 1, 20), { items: [], pages: 1 });
});
