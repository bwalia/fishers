import { readFileSync, readdirSync, existsSync } from "node:fs";
import { join } from "node:path";
import { parse } from "yaml";
import { BrandError, THEME_KEYS, validate } from "./schema.mjs";
import { AA_NORMAL, contrast } from "./contrast.mjs";

/** Where the brand files live, relative to the repo root. */
export const BRANDS_DIR = "brands";

export function brandsRoot(repoRoot) {
  return join(repoRoot, BRANDS_DIR);
}

/** Every brand the repo knows about, by id. */
export function listBrands(repoRoot) {
  return readdirSync(brandsRoot(repoRoot))
    .filter((f) => f.endsWith(".yaml"))
    .map((f) => f.replace(/\.yaml$/, ""))
    .sort();
}

/**
 * Read and check one brand.
 *
 * Throws `BrandError` with something a person can act on — a missing brand
 * lists the ones that do exist, because the commonest cause is a typo.
 *
 * `theme` is the feature flag for a new look: see `applyTheme`. Left out, the
 * brand is exactly what its own file says.
 */
export function loadBrand(repoRoot, id, theme = "") {
  const file = join(brandsRoot(repoRoot), `${id}.yaml`);
  if (!existsSync(file)) {
    const known = listBrands(repoRoot);
    throw new BrandError(
      `No brand called "${id}". This repo has: ${known.join(", ")}`,
    );
  }

  let parsed;
  try {
    parsed = parse(readFileSync(file, "utf8"));
  } catch (cause) {
    throw new BrandError(`${BRANDS_DIR}/${id}.yaml is not valid YAML: ${cause.message}`);
  }

  if (theme) parsed = applyTheme(repoRoot, id, parsed, theme);

  validate(parsed, `${BRANDS_DIR}/${id}.yaml${theme ? ` with theme "${theme}"` : ""}`);

  if (parsed.id !== id) {
    throw new BrandError(
      `${BRANDS_DIR}/${id}.yaml says its id is "${parsed.id}". The file name is the id.`,
    );
  }
  return parsed;
}

const themeFile = (repoRoot, id, theme) => join(brandsRoot(repoRoot), id, `theme-${theme}.yaml`);

/** The themes a brand can be built with, by name. Most have none. */
export function listThemes(repoRoot, id) {
  const dir = join(brandsRoot(repoRoot), id);
  if (!existsSync(dir)) return [];
  return readdirSync(dir)
    .map((f) => /^theme-([a-z0-9-]+)\.yaml$/.exec(f)?.[1])
    .filter(Boolean)
    .sort();
}

/**
 * Lay a theme's look over a brand.
 *
 * A new look is built for weeks before anybody should see it, so it lives in
 * `brands/<id>/theme-<name>.yaml` and only a build that sets BRAND_THEME gets
 * it. One workflow builds every brand with the same environment, so a brand
 * without that theme is built as it always was. A name no brand has is a typo
 * and is refused, because building the old look quietly is how a flag appears
 * to do nothing.
 *
 * It may only change the look. A theme that could move the domain or the
 * bundle id would be a second brand file with no name of its own.
 */
function applyTheme(repoRoot, id, brand, theme) {
  const file = themeFile(repoRoot, id, theme);
  if (!existsSync(file)) {
    const known = [...new Set(listBrands(repoRoot).flatMap((b) => listThemes(repoRoot, b)))];
    if (known.includes(theme)) return brand;
    throw new BrandError(`No theme called "${theme}". This repo has: ${known.join(", ") || "none"}`);
  }
  const where = `${BRANDS_DIR}/${id}/theme-${theme}.yaml`;
  let look;
  try {
    look = parse(readFileSync(file, "utf8"));
  } catch (cause) {
    throw new BrandError(`${where} is not valid YAML: ${cause.message}`);
  }
  const stray = Object.keys(look ?? {}).filter((k) => !THEME_KEYS.includes(k));
  if (stray.length) {
    throw new BrandError(
      `${where} sets ${stray.join(", ")}. A theme changes only the look: ${THEME_KEYS.join(", ")}`,
    );
  }
  const themed = { ...brand, look: theme };
  for (const [key, value] of Object.entries(look ?? {})) {
    themed[key] =
      value && typeof value === "object" && !Array.isArray(value) ? { ...brand[key], ...value } : value;
  }
  return themed;
}

/** Where a brand's drawings and rendered icons are, from the repo root. */
export function artworkDir(brand) {
  return brand.artwork ?? `${BRANDS_DIR}/${brand.id}`;
}

/**
 * The colour pairs a screen actually puts together.
 *
 * Not every combination — only the ones the stylesheet uses, because a ratio
 * nobody can see is not worth failing a build over, and a list padded with
 * those is a list people learn to ignore.
 */
export function contrastPairs(brand) {
  const { ramp, source, dark, light } = brand;
  return [
    { what: "white on a primary button", fg: "#ffffff", bg: ramp.primary600 },
    { what: "white on a primary button, hovered", fg: "#ffffff", bg: ramp.primary700 },
    { what: "white on an accent badge", fg: "#ffffff", bg: ramp.accent700 },
    { what: "body text on the page", fg: ramp.ink900, bg: source.surface },
    { what: "muted text on the page", fg: ramp.ink500, bg: source.surface },
    { what: "body text on a card", fg: ramp.ink900, bg: "#ffffff" },
    { what: "muted text on a card", fg: ramp.ink500, bg: "#ffffff" },
    { what: "body text on a raised card", fg: ramp.ink900, bg: source.primaryPale },
    { what: "a heading on the page", fg: ramp.primary900, bg: source.surface },

    // Dark. Light text on a dark ground optically thins out, so these are
    // lifted for presence rather than to the threshold — but the threshold is
    // what can be checked, and a brand that only tested its light theme ships
    // half a readable app.
    { what: "body text, dark", fg: dark.fg, bg: dark.bg },
    { what: "body text on a dark panel", fg: dark.fg, bg: dark.surface },
    { what: "muted text on a dark panel", fg: dark.fgMuted, bg: dark.surface },
    { what: "subtle text on a dark panel", fg: dark.fgSubtle, bg: dark.surface },
    { what: "a dark raised card", fg: dark.fg, bg: dark.raised },
    { what: "text on a primary button, dark", fg: dark.onPrimary, bg: ramp.primary400 },

    // Only a brand that sets its own light neutrals and alert colours.
    ...(light
      ? [
          { what: "subtle text on the page", fg: light.fgSubtle, bg: source.surface },
          { what: "subtle text on a raised surface", fg: light.fgSubtle, bg: light.surface2 },
          { what: "white on an alert", fg: "#ffffff", bg: light.alert },
          { what: "alert text on the page", fg: light.alert, bg: source.surface },
          { what: "alert text on its tint", fg: light.alert, bg: light.alertPale },
          { what: "accent text on its tint", fg: ramp.accent700, bg: light.accentPale },
          { what: "primary text on its tint", fg: ramp.primary700, bg: light.primaryTint },
          { what: "alert text on a dark panel", fg: dark.alert, bg: dark.surface },
          { what: "text on an alert, dark", fg: dark.onAlert, bg: dark.alert },
        ]
      : []),
  ];
}

/**
 * Whether every pair a screen uses is readable.
 *
 * The palette is four source colours and a ramp darkened from them until the
 * ramp carries text. That is not a style choice: the original sage is 2.7:1 on
 * white, which fails WCAG AA, so it was darkened until it passed. A brand that
 * picks colours without redoing that work ships a screen nobody can read, and
 * nothing else in the build would notice.
 */
export function checkContrast(brand) {
  const results = contrastPairs(brand).map((pair) => ({
    ...pair,
    ratio: contrast(pair.fg, pair.bg),
  }));
  return {
    results,
    failed: results.filter((r) => r.ratio < AA_NORMAL),
    threshold: AA_NORMAL,
  };
}

export { BrandError };
