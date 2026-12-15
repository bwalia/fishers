"use client";

import { useEffect, useRef, useState, type MouseEvent } from "react";
import type { TocEntry } from "@/lib/blog-archive";

/// A post's contents: its h2s and h3s, linked to the ids the server put on
/// them, so every link works before (and without) this script.
///
/// What the script adds is the reading position — the section on screen is
/// marked `aria-current` and coloured — and a smooth scroll that also writes
/// the hash, so a link copied mid-read lands where the reader was.
///
/// `inline` is the phone's copy: a `<details>` above the article, folded,
/// because there the sidebar is below the post and a contents list at the
/// bottom of what it lists is no use to anybody.
export function TableOfContents({
  entries,
  label,
  inline = false,
}: {
  entries: readonly TocEntry[];
  label: string;
  inline?: boolean;
}) {
  const [active, setActive] = useState<string | null>(null);

  // While a click's scroll is under way the clicked entry stays current,
  // rather than flickering through every heading it passes on the way.
  const lockedUntil = useRef(0);

  useEffect(() => {
    const headings = entries
      .map((e) => document.getElementById(e.id))
      .filter((el): el is HTMLElement => el !== null);
    if (!headings.length || typeof IntersectionObserver === "undefined") return;
    const visible = new Set<string>();
    const pick = () => {
      if (Date.now() < lockedUntil.current) return;
      // At the foot of the page the last sections can never reach the top
      // of the window; the last heading on screen is the one being read.
      const root = document.documentElement;
      if (window.innerHeight + window.scrollY >= root.scrollHeight - 2) {
        const onScreen = headings.filter((h) => h.getBoundingClientRect().top < window.innerHeight);
        if (onScreen.length) return setActive(onScreen[onScreen.length - 1].id);
      }
      const first = headings.find((h) => visible.has(h.id));
      if (first) return setActive(first.id);
      // Nothing in the band: the reader is inside a long section, which is
      // the last heading above the band.
      const above = headings.filter((h) => h.getBoundingClientRect().top < 120);
      setActive(above.length ? above[above.length - 1].id : null);
    };
    // The band under the sticky bar and above the lower part of the window:
    // a heading inside it is the section being read.
    const io = new IntersectionObserver(
      (records) => {
        for (const r of records) {
          if (r.isIntersecting) visible.add(r.target.id);
          else visible.delete(r.target.id);
        }
        pick();
      },
      { rootMargin: "-80px 0px -55% 0px" },
    );
    headings.forEach((h) => io.observe(h));
    // The observer says nothing when the page simply stops at its foot, and a
    // click's lock ends when its scroll does; both are a scroll ending.
    const ended = () => {
      // The end of a click's own scroll keeps the clicked entry; the next
      // scroll the reader makes takes over again.
      if (lockedUntil.current) {
        lockedUntil.current = 0;
        return;
      }
      pick();
    };
    window.addEventListener("scrollend", ended, { passive: true });
    return () => {
      io.disconnect();
      window.removeEventListener("scrollend", ended);
    };
  }, [entries]);

  const go = (event: MouseEvent<HTMLAnchorElement>, id: string) => {
    const target = document.getElementById(id);
    if (!target || event.metaKey || event.ctrlKey || event.shiftKey || event.button !== 0) return;
    event.preventDefault();
    const still = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    lockedUntil.current = Date.now() + 1500;
    target.scrollIntoView({ behavior: still ? "auto" : "smooth", block: "start" });
    history.replaceState(null, "", `#${id}`);
    setActive(id);
  };

  const list = (
    <ol>
      {entries.map((e) => (
        <li key={e.id} className={e.level === 3 ? "toc-sub" : undefined}>
          <a
            href={`#${e.id}`}
            aria-current={active === e.id ? "true" : undefined}
            onClick={(event) => go(event, e.id)}
          >
            {e.text}
          </a>
        </li>
      ))}
    </ol>
  );

  if (inline) {
    return (
      <details className="post-toc-inline">
        <summary>{label}</summary>
        <nav aria-label={label}>{list}</nav>
      </details>
    );
  }
  return (
    <nav className="post-toc blog-side-section" aria-labelledby="post-toc-h">
      <h2 id="post-toc-h">{label}</h2>
      {list}
    </nav>
  );
}
