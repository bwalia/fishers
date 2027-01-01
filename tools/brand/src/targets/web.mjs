import { existsSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { artworkDir } from "../brand.mjs";

/**
 * What the Next.js build needs.
 *
 * Two files: the custom properties the stylesheet already reads, and the
 * constants every place the product names itself now reads instead of a
 * literal. Neither is committed — generated code in the repo drifts from the
 * source it came from.
 */
/**
 * The files a brand has to supply itself.
 *
 * Missing ones are an error rather than a fallback. A fallback here means
 * shipping another brand's mark, which is worse than a build that stops and
 * says which file to add.
 *
 * The mark is the drawing; the PNGs are rendered from it and its full-bleed
 * twin by `npm --prefix tools/brand run icons`. The header takes the source
 * file itself, because it is drawn at three sizes on the same page — vector
 * where the brand has one, and the artwork where it does not.
 */
const ASSETS = ["icon-192.png", "icon-512.png", "badge.png"];

/**
 * The file the header mark is served from.
 *
 * A brand that was drawn has mark.svg; one whose logo arrived as artwork has
 * mark.png. Which one it is has to reach the component, because a browser
 * will not serve a PNG named .svg — so it is generated into brand.generated.ts
 * rather than assumed here.
 */
function markAsset(repoRoot, brand) {
  // mark-192.png rather than mark.png: the source artwork is the thing the
  // other sizes are rendered FROM, and shipping it to a browser that draws it
  // at 32px costs most of a megabyte.
  for (const name of ["mark.svg", "mark-192.png"]) {
    if (existsSync(join(repoRoot, artworkDir(brand), name))) return name;
  }
  return null;
}

export function webAssets(brand, repoRoot, outDir) {
  const from = join(repoRoot, artworkDir(brand));
  const to = outDir ? join(outDir, "public") : join(repoRoot, "web", "public");
  const mark = markAsset(repoRoot, brand);
  const wanted = [...ASSETS, ...(mark ? [mark] : [])];
  const missing = [...ASSETS.filter((name) => !existsSync(join(from, name))), ...(mark ? [] : ["mark.svg or mark.png"])];
  if (missing.length) {
    throw new Error(
      `${brand.name} has no ${missing.join(", ")}. Put them in ${artworkDir(brand)}/ — ` +
        `a build cannot fall back to another brand's mark.`,
    );
  }
  return [
    ...wanted.map((name) => ({
      path: join(to, name),
      contents: readFileSync(join(from, name)),
    })),
    ...(brand.type?.faces ?? []).map(({ file }) => ({
      path: join(to, "fonts", basename(file)),
      contents: readFileSync(join(repoRoot, file)),
    })),
  ];
}

export function webFiles(brand, repoRoot, outDir) {
  // `outDir` is the dashboard's own root. The container build passes it,
  // because there the tool lives outside the app and would otherwise resolve
  // a repo root that does not contain it.
  const web = outDir ?? join(repoRoot, "web");
  const from = join(repoRoot, artworkDir(brand));
  return [
    {
      path: join(web, "src", "app", "brand.generated.css"),
      contents: css(brand),
    },
    {
      path: join(web, "src", "brand.generated.ts"),
      contents: typescript(brand, markAsset(repoRoot, brand)),
    },
    // The browser tab and the iOS home screen, as Next's app-directory
    // conventions want them. Generated per brand rather than committed: a
    // single icon.svg checked in here is one brand's mark worn by every brand,
    // which is what GullyCricket was serving in its tab — Fishers' ball.
    //
    // PNG, not SVG, because a brand's artwork is not always a drawing, and a
    // favicon is read at 16px where that difference does not survive anyway.
    // Skipped rather than thrown when the rendered PNGs are not there:
    // webAssets above already refuses a brand that is missing them, and it
    // does it by name, so failing twice for one reason only buys a worse
    // message.
    ...[
      ["icon.png", "icon-192.png"],
      ["apple-icon.png", "icon-512.png"],
    ]
      .filter(([, src]) => existsSync(join(from, src)))
      .map(([out, src]) => ({
        path: join(web, "src", "app", out),
        contents: readFileSync(join(from, src)),
      })),
  ];
}

function css(brand) {
  const { ramp, source, dark, id } = brand;
  return `/* Generated from brands/${id}.yaml. Do not edit.
 *
 * The source colours are what the brand looks like; the ramp is what carries
 * text, darkened until it does. Every pair a screen puts together is checked
 * by \`npm run brand:check\`, which fails under 4.5:1 — the original sage was
 * 2.7:1 on white, and that is the mistake this stops repeating.
 *
 * The names below are the ones globals.css has always used. Keeping them means
 * a brand change is this file and nothing else.
 */
:root {
  --sage: ${source.primary};
  --sage-pale: ${source.primaryPale};
  --cream: ${source.surface};
  --gold: ${source.accent};

  --sage-400: ${ramp.primary400};
  --sage-500: ${ramp.primary500};
  --sage-600: ${ramp.primary600};
  --sage-700: ${ramp.primary700};
  --sage-800: ${ramp.primary800};
  --sage-900: ${ramp.primary900};

  --gold-400: ${ramp.accent400};
  --gold-500: ${ramp.accent500};
  --gold-600: ${ramp.accent600};
  --gold-700: ${ramp.accent700};

  --ink-900: ${ramp.ink900};
  --ink-700: ${ramp.ink700};
  --ink-500: ${ramp.ink500};

  /* Dark, mixed from the same hue — the two themes are the same room at
     different times of day, not a grey inversion. globals.css points its dark
     block at these. */
  --brand-dark-bg: ${dark.bg};
  --brand-dark-surface: ${dark.surface};
  --brand-dark-surface-2: ${dark.surface2};
  --brand-dark-surface-3: ${dark.surface3};
  --brand-dark-fg: ${dark.fg};
  --brand-dark-fg-muted: ${dark.fgMuted};
  --brand-dark-fg-subtle: ${dark.fgSubtle};
  --brand-dark-border: ${dark.border};
  --brand-dark-border-strong: ${dark.borderStrong};
  --brand-dark-on-primary: ${dark.onPrimary};
  --brand-dark-raised: ${dark.raised};
  --brand-dark-accent-pale: ${dark.accentPale};
}
${themeCss(brand)}`;
}

/**
 * The parts of the look only some brands set.
 *
 * globals.css reads each of these with a fallback, and the fallback is what
 * every brand had before they existed. So a brand that sets none writes
 * nothing here and looks the same to the pixel.
 */
function themeCss({ light, dark, ramp, shape, type }) {
  const vars = [
    ...(light
      ? [
          ["surface-2", light.surface2],
          ["surface-3", light.surface3],
          ["fg-subtle", light.fgSubtle],
          ["border", light.border],
          ["border-strong", light.borderStrong],
          ["primary-tint", light.primaryTint],
          ["accent-pale", light.accentPale],
          ["alert", light.alert],
          ["alert-pale", light.alertPale],
          ["banner", ramp.primary600],
          ["dark-alert", dark.alert],
          ["dark-on-alert", dark.onAlert],
        ]
      : []),
    ...(shape
      ? [
          ["radius", `${shape.card}px`],
          ["radius-sm", `${shape.control}px`],
          ["radius-pill", `${shape.button}px`],
        ]
      : []),
    ...(type
      ? [
          ["font-heading", `"${type.heading}", Georgia, serif`],
          ["font-heading-large", `"${type.headingLarge}", Georgia, serif`],
          ["heading-weight", "700"],
          ["heading-large-weight", "400"],
          // The large face has one weight; do not let a browser fake a bold.
          ["heading-synthesis", "none"],
        ]
      : []),
  ];
  if (!vars.length) return "";
  const faces = (type?.faces ?? []).map(
    (f) => `
@font-face {
  font-family: "${f.family}";
  font-weight: ${f.weight};
  font-display: swap;
  src: url("/fonts/${basename(f.file)}") format("woff2");
  unicode-range: ${f.range};
}
`,
  );
  return `
:root {
${vars.map(([k, v]) => `  --brand-${k}: ${v};`).join("\n")}
}
${faces.join("")}`;
}

function typescript(brand, mark) {
  const value = {
    id: brand.id,
    name: brand.name,
    legalName: brand.legalName,
    tagline: brand.tagline,
    description: brand.description,
    domain: brand.domain,
    supportEmail: brand.support.email,
    // The data controller named by the privacy policy and the terms, and the
    // courts those terms answer in. Both were literals in the two pages, in
    // brackets, and both shipped that way — a privacy notice naming no
    // controller names nobody accountable. Here instead so filling them in is
    // a line of YAML per brand rather than an edit in two components.
    legalEntity: brand.legalEntity ?? `[the legal entity that runs ${brand.name}]`,
    jurisdiction: brand.jurisdiction ?? "[the jurisdiction those terms answer in]",
    // Which law the notice answers to, who enforces it, and the age below
    // which a parent holds the account. Hardcoded as UK GDPR / the ICO / 13
    // before this, which pointed GullyCricket's users at a regulator with no
    // jurisdiction over them and understated the age India requires.
    privacyLaw: brand.privacy?.law ?? "UK GDPR",
    privacyRegulator: brand.privacy?.regulator ?? "the ICO",
    // "" rather than null when a regulator has no address worth printing.
    // This file is generated per brand, so a literal null here types the
    // field as `null` for that brand and the page that links it stops
    // compiling — for the other brand, where it is a string.
    privacyRegulatorUrl: brand.privacy?.regulatorUrl ?? "",
    childAge: brand.privacy?.childAge ?? 13,
    // The browser chrome is painted from metadata rather than from CSS, so
    // these two have to be here as well as in the stylesheet.
    themeLight: brand.source.surface,
    themeDark: brand.dark.bg,
    // Where the header mark is served from. A brand that was drawn has a
    // vector here; one whose logo arrived as artwork has a PNG, and the
    // component must not have to know which.
    markSrc: `/${mark ?? "mark.svg"}`,
    // And the dark one. The mark is drawn for a light page — GullyCricket's is
    // navy on nothing, which on a dark surface is nothing on nothing, and that
    // is exactly how it shipped. The icon is the same artwork full-bleed, with
    // a background of its own, which is what it was drawn for: "a home screen
    // gives it none". So dark surfaces get the tile.
    markSrcDark: "/icon-192.png",
    // The App Store listing, or "" for a brand without a live one. "" rather
    // than null for the same reason as privacyRegulatorUrl: a literal null
    // types the field as null for that brand, and the badge stops compiling
    // for the other. Every badge on the site renders nothing when it is "".
    appStoreUrl: brand.stores?.appStore ?? "",
    // The Google Play listing, or "", on the same terms.
    googlePlayUrl: brand.stores?.googlePlay ?? "",
    // What /.well-known/assetlinks.json vouches for: the Android app, and the
    // keys Play signs it with. Empty for a brand whose key is not known yet,
    // and the route then serves nothing rather than a statement that is wrong.
    androidPackage: brand.mobile.bundleId,
    androidCertSha256: brand.mobile.androidCertSha256 ?? [],
  };
  return `/* Generated from brands/${brand.id}.yaml. Do not edit. */

/**
 * Who this build is.
 *
 * Every place the product names itself reads from here, so one file is the
 * difference between Fishers and GullyCricket. Import \`brand\` rather than
 * writing the name: a literal is a place the next brand is wrong.
 */
export const brand = ${JSON.stringify(value, null, 2)} as const;

export type Brand = typeof brand;

/** The theme this build was made with, or "" for the brand as it is. */
export const look: string = ${JSON.stringify(brand.look ?? "")};
`;
}
