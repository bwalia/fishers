"use client";

import { useState, type ReactNode } from "react";

/// The pieces of a painted scoreboard, shared by the home page, the live page
/// and the club page. All numbers run left to right in every language: 142/4
/// is read that way in Urdu too.

/// A score on plates, one plate a figure. Read out as one score, not as five
/// separate digits.
export function Plates({ score, size = "lg" }: { score: string; size?: "lg" | "md" }) {
  // Keyed by the figure as well as the place, so a plate that changes is a new
  // plate and flips, and one that did not stays still. What was up when the
  // page opened never flips: nothing had changed.
  const keys = [...score].map((c, i) => `${score.length - i}:${c}`);
  const [opening] = useState(() => new Set(keys));
  return (
    <span className={`plates ${size}`} dir="ltr" role="img" aria-label={score}>
      {[...score].map((c, i) => (
        <span
          key={keys[i]}
          className={/\d/.test(c) ? `plate${opening.has(keys[i]) ? "" : " turned"}` : "plate-gap"}
          aria-hidden="true"
        >
          {c}
        </span>
      ))}
    </span>
  );
}

/// One ball. The letter or number is always there, so a wicket is a "W" as
/// well as a colour. Empty is a ball not bowled yet.
export function Ball({ children }: { children?: string }) {
  const kind = !children ? "next" : /W/.test(children) ? "w" : /^[46]$/.test(children) ? "b" : "";
  return <i className={`ball-box ${kind}`}>{children}</i>;
}

export function LiveDot({ children }: { children: ReactNode }) {
  return (
    <span className="live-dot">
      <i aria-hidden="true" />
      {children}
    </span>
  );
}

/// A ground from above, in thin lines: boundary, circle, pitch and creases,
/// with the fielders as dots and one in brass at gully.
export function FieldArt({ className = "" }: { className?: string }) {
  return (
    <svg className={`field-art ${className}`} viewBox="0 0 600 600" aria-hidden="true" focusable="false">
      <g fill="none" stroke="currentColor" strokeWidth="2">
        <ellipse cx="300" cy="300" rx="292" ry="276" />
        <path strokeDasharray="9 9" d="M170 236V364A130 130 0 0 0 430 364V236A130 130 0 0 0 170 236Z" />
        <path d="M284 232H316V368H284ZM266 244H334M266 356H334" />
      </g>
      <g fill="currentColor">
        {[[300, 196], [272, 192], [186, 246], [120, 392], [250, 470], [372, 462], [470, 350], [440, 214], [130, 104], [300, 404]].map(
          ([x, y]) => <circle key={`${x}-${y}`} cx={x} cy={y} r="5" />,
        )}
      </g>
      <circle className="field-gully" cx="226" cy="206" r="9" />
    </svg>
  );
}
