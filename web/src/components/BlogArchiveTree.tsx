"use client";

import Link from "next/link";
import { useState } from "react";
import { CountBadge } from "@/components/CountBadge";

export type ArchiveYearView = {
  year: number;
  href: string;
  count: number;
  countLabel: string;
  months: { key: string; label: string; href: string; count: number; countLabel: string }[];
};

/// The years of the blog, each folding open onto its months.
///
/// Everything is rendered on the server, folded months included (`hidden`,
/// not absent), so a crawler and a reader without the script both see every
/// link. The year and the month are the links; the chevron beside a year is
/// the only thing that folds, so clicking a year goes to that year rather
/// than doing two things at once.
export function BlogArchiveTree({
  years,
  openYear,
  showLabel,
  hideLabel,
}: {
  years: readonly ArchiveYearView[];
  openYear: number | null;
  /// "Show the months of {year}", with `{year}` still in it.
  showLabel: string;
  hideLabel: string;
}) {
  const [open, setOpen] = useState<ReadonlySet<number>>(() => new Set(openYear ? [openYear] : []));
  const toggle = (year: number) =>
    setOpen((was) => {
      const next = new Set(was);
      if (next.has(year)) next.delete(year);
      else next.add(year);
      return next;
    });

  return (
    <ul className="archive-years">
      {years.map((y) => {
        const expanded = open.has(y.year);
        const id = `archive-months-${y.year}`;
        return (
          <li key={y.year}>
            <div className="archive-row">
              <button
                type="button"
                className="archive-toggle"
                aria-expanded={expanded}
                aria-controls={id}
                aria-label={(expanded ? hideLabel : showLabel).replace("{year}", String(y.year))}
                onClick={() => toggle(y.year)}
              >
                <svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
                  <path d="M9.5 6l6 6-6 6" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" />
                </svg>
              </button>
              <Link href={y.href} className="archive-link">
                {y.year}
              </Link>
              <CountBadge count={y.count} label={y.countLabel} />
            </div>
            <ul id={id} className="archive-months" hidden={!expanded}>
              {y.months.map((m) => (
                <li key={m.key} className="archive-row">
                  <Link href={m.href} className="archive-link">
                    {m.label}
                  </Link>
                  <CountBadge count={m.count} label={m.countLabel} />
                </li>
              ))}
            </ul>
          </li>
        );
      })}
    </ul>
  );
}
