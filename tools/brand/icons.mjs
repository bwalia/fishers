/**
 * Rasterise a brand's two drawings into the sizes each platform wants.
 *
 * Run by hand when the artwork changes, not by the build:
 *
 *   npm --prefix tools/brand run icons            # every brand
 *   npm --prefix tools/brand run icons gullycricket
 *
 * The PNGs are committed. They are outputs, but they are outputs of a step
 * that needs a rasteriser, and putting `sharp` in the path of every web, iOS
 * and Android build to redraw eight icons that change twice a year is a worse
 * trade than a handful of files in git. `sharp` is a devDependency for the
 * same reason: CI installs with --omit=dev and never sees it.
 */
import { existsSync, mkdirSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { artworkDir, listBrands, loadBrand } from "./src/brand.mjs";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

/**
 * Where a brand's drawing lives.
 *
 * SVG first, because it is the only form that is still sharp at 1024 and the
 * only one worth editing. PNG is accepted because a brand's logo does not
 * always arrive as one: GullyCricket's came as 2000px artwork, and demanding a
 * redraw before it could ship would have meant redrawing somebody else's logo,
 * which is the one thing this file already refuses to do.
 *
 * Whichever is there is used. If both are, the drawing wins.
 */
function sourceFile(dir, source) {
  for (const ext of ["svg", "png"]) {
    const path = join(dir, `${source}.${ext}`);
    if (existsSync(path)) return path;
  }
  return null;
}

/**
 * What comes out of which drawing.
 *
 * `icon` is the full-bleed tile — it has its own background, because a home
 * screen gives it none. `mark` is the same thing drawn for a light page, where
 * a tile would be a box around nothing.
 */
const SIZES = [
  // iOS: the App Store icon, and the two imagesets the brand header uses.
  // The App Store icon is the one that has to be opaque — App Store Connect
  // rejects an upload whose large icon has an alpha channel (ITMS-90717).
  ["icon", 1024, "icon-1024.png", { opaque: true }],
  ["icon", 512, "icon-512.png"],
  ["mark", 512, "mark-512.png"],
  // The header mark, for a brand whose artwork is raster. It is drawn at 32
  // to 48 CSS pixels, so 192 covers a 3x screen — and the source it comes
  // from is 646KB, which is not a logo, it is a page's whole budget.
  ["mark", 192, "mark-192.png"],
  // Web: the PWA icon, and the notification badge Chrome masks to a silhouette.
  ["icon", 192, "icon-192.png"],
  ["mark", 96, "badge.png"],
  // Android launcher, one per density bucket. xxxhdpi is 192, which the web
  // icon already covers.
  ["icon", 144, "icon-144.png"],
  ["icon", 96, "icon-96.png"],
  ["icon", 72, "icon-72.png"],
  ["icon", 48, "icon-48.png"],
  // Only for a brand that has drawn them: an iPhone's dark and tinted home
  // screens, and the mark alone for Android to cut and theme as it likes.
  ["icon-dark", 1024, "icon-dark-1024.png", { opaque: true, optional: true }],
  ["icon-tinted", 1024, "icon-tinted-1024.png", { opaque: true, optional: true }],
  ["launcher", 432, "launcher-432.png", { optional: true }],
];

async function main() {
  let sharp;
  try {
    ({ default: sharp } = await import("sharp"));
  } catch {
    console.error(
      "This needs sharp, which is a devDependency so CI does not carry it:\n" +
        "  npm --prefix tools/brand install",
    );
    return 1;
  }

  const wanted = process.argv.slice(2);
  const brands = wanted.length ? wanted : listBrands(repoRoot);

  for (const id of brands) {
    const brand = loadBrand(repoRoot, id, process.env.BRAND_THEME);
    const dir = join(repoRoot, artworkDir(brand));
    const sources = {};
    for (const source of ["mark", "icon"]) {
      sources[source] = sourceFile(dir, source);
      if (!sources[source]) {
        console.error(
          `${brand.name} has no ${source}.svg or ${source}.png. Both drawings are` +
            ` the brand's own — a fallback here ships somebody else's mark.`,
        );
        return 1;
      }
    }

    mkdirSync(dir, { recursive: true });
    for (const [source, size, name, { opaque = false, optional = false } = {}] of SIZES) {
      if (optional && !(sources[source] = sourceFile(dir, source))) continue;
      // density, not the default 72dpi: sharp rasterises the SVG at that
      // density and *then* resizes, so a 1024px icon off a 48pt viewBox comes
      // out of a 72dpi render upscaled and soft.
      let image = sharp(sources[source], { density: 600 }).resize(size, size);
      // Onto the brand's page colour, so a drawing with transparent corners
      // sits on the brand rather than on black.
      if (opaque) image = image.flatten({ background: brand.source.surface }).removeAlpha();
      await image
        .png({ compressionLevel: 9 })
        .toFile(join(dir, name));
      console.log(
        `  ${brand.name.padEnd(14)} ${name.padEnd(16)} ${size}px from ${basename(sources[source])}`,
      );
    }
  }
  return 0;
}

process.exit(await main());
