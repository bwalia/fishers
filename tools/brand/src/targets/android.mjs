import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { artworkDir } from "../brand.mjs";

/**
 * What the Android build needs.
 *
 * Android has product flavours for exactly this, so the generated part is only
 * the per-brand resources: the app name and the palette. The flavour itself is
 * declared in build.gradle.kts, which is code somebody reads, not output.
 */
export function androidFiles(brand, repoRoot, outDir) {
  // Gradle passes where it wants them, because generated resources go through
  // the variant API — a directory written into a source set is one AGP cannot
  // see a task dependency for.
  const dir = outDir
    ? join(outDir, "values")
    : join(repoRoot, "android", "app", "src", brand.id, "res", "values");
  const res = outDir ?? join(repoRoot, "android", "app", "src", brand.id, "res");
  return [
    { path: join(dir, "strings.xml"), contents: strings(brand) },
    { path: join(dir, "brand_colors.xml"), contents: colours(brand) },
    ...launcher(brand, repoRoot, res),
    ...look(brand, repoRoot, res),
  ];
}

/**
 * The launcher icon, one PNG per density bucket.
 *
 * These used to live in `src/main`, which every flavour shares — so a brand
 * installed with Fishers' icon on the home screen. They belong to the flavour,
 * like its name and its colours.
 */
const DENSITIES = [
  ["icon-48.png", "mipmap-mdpi"],
  ["icon-72.png", "mipmap-hdpi"],
  ["icon-96.png", "mipmap-xhdpi"],
  ["icon-144.png", "mipmap-xxhdpi"],
  ["icon-192.png", "mipmap-xxxhdpi"],
];

function launcher(brand, repoRoot, res) {
  const from = join(repoRoot, artworkDir(brand));
  const missing = DENSITIES.map(([n]) => n).filter((n) => !existsSync(join(from, n)));
  if (missing.length) {
    throw new Error(
      `${brand.name} has no ${missing.join(", ")}. Run \`npm --prefix tools/brand run icons\` ` +
        `to render them from ${artworkDir(brand)}/icon.svg — a build cannot fall ` +
        `back to another brand's mark.`,
    );
  }
  return DENSITIES.map(([source, bucket]) => ({
    path: join(res, bucket, "ic_launcher.png"),
    contents: readFileSync(join(from, source)),
  }));
}

const RESOURCES = '<?xml version="1.0" encoding="utf-8"?>\n';

/**
 * What only a brand with a look of its own gets: its fonts, an icon the phone
 * can cut and theme, and its own page colour before the first frame.
 */
function look(brand, repoRoot, res) {
  if (!brand.look) return [];
  const fonts = Object.entries(brand.type?.app ?? {}).map(([role, { file }]) => ({
    path: join(res, "font", `brand_${role.toLowerCase()}.ttf`),
    contents: readFileSync(join(repoRoot, file)),
  }));
  const mark = join(repoRoot, artworkDir(brand), "launcher-432.png");
  const icon = !existsSync(mark)
    ? []
    : [
        { path: join(res, "drawable-xxxhdpi", "ic_launcher_mark.png"), contents: readFileSync(mark) },
        {
          path: join(res, "mipmap-anydpi-v26", "ic_launcher.xml"),
          contents: `${RESOURCES}<adaptive-icon xmlns:android="http://schemas.android.com/apk/res/android">
    <background android:drawable="@color/brand_primary_600" />
    <foreground android:drawable="@drawable/ic_launcher_mark" />
    <monochrome android:drawable="@drawable/ic_launcher_mark" />
</adaptive-icon>
`,
        },
      ];
  const page = (folder, colour) => ({
    path: join(res, folder, "brand_window.xml"),
    contents: `${RESOURCES}<resources>\n    <color name="window_background">${colour}</color>\n</resources>\n`,
  });
  return [
    ...fonts,
    ...icon,
    page("values", brand.source.surface),
    page("values-night", brand.dark.bg),
    // The fonts are found by name, because a brand without them has no
    // R.font to compile against. The shrinker sees no reference and would
    // take them out of a release build, and only out of a release build.
    {
      path: join(res, "raw", "brand_keep.xml"),
      contents: `${RESOURCES}<resources xmlns:tools="http://schemas.android.com/tools" tools:keep="@font/brand_*" />\n`,
    },
  ];
}

function strings(brand) {
  return `<?xml version="1.0" encoding="utf-8"?>
<!-- Generated from brands/${brand.id}.yaml. Do not edit. -->
<resources>
    <string name="app_name">${xml(brand.mobile.displayName)}</string>
    <string name="brand_name">${xml(brand.name)}</string>
    <string name="brand_tagline">${xml(brand.tagline)}</string>
    <string name="brand_support_email">${xml(brand.support.email)}</string>
    <!-- Where this brand's production API and web answer — the same value the
         iPhone gets as FISHERS_API_HOST. Without it a release build fell back
         to a host written into the source, which was Fishers' for everybody. -->
    <string name="brand_api_host">${xml(brand.rings.prod)}</string>
</resources>
`;
}

function colours(brand) {
  const { ramp, source, dark, light, shape } = brand;
  return `<?xml version="1.0" encoding="utf-8"?>
<!-- Generated from brands/${brand.id}.yaml. Do not edit.

     Compose reads these through BrandColours rather than hardcoding a palette,
     so a brand is a flavour rather than a fork.
-->
<resources>
    <color name="brand_source_primary">${source.primary}</color>
    <color name="brand_source_primary_pale">${source.primaryPale}</color>
    <color name="brand_source_surface">${source.surface}</color>
    <color name="brand_source_accent">${source.accent}</color>

    <color name="brand_primary_400">${ramp.primary400}</color>
    <color name="brand_primary_500">${ramp.primary500}</color>
    <color name="brand_primary_600">${ramp.primary600}</color>
    <color name="brand_primary_700">${ramp.primary700}</color>
    <color name="brand_primary_800">${ramp.primary800}</color>
    <color name="brand_primary_900">${ramp.primary900}</color>

    <color name="brand_accent_400">${ramp.accent400}</color>
    <color name="brand_accent_500">${ramp.accent500}</color>
    <color name="brand_accent_600">${ramp.accent600}</color>
    <color name="brand_accent_700">${ramp.accent700}</color>

    <color name="brand_ink_900">${ramp.ink900}</color>
    <color name="brand_ink_700">${ramp.ink700}</color>
    <color name="brand_ink_500">${ramp.ink500}</color>

    <!-- Dark is not a grey inversion: these are mixed from the brand's own
         hue, the same twelve the web reads as its brand-dark custom
         properties. Android used to get none of them, so a dark build fell
         through to Material's baseline purple for every surface it had not
         been handed. -->
    <color name="brand_dark_bg">${dark.bg}</color>
    <color name="brand_dark_surface">${dark.surface}</color>
    <color name="brand_dark_surface_2">${dark.surface2}</color>
    <color name="brand_dark_surface_3">${dark.surface3}</color>
    <color name="brand_dark_fg">${dark.fg}</color>
    <color name="brand_dark_fg_muted">${dark.fgMuted}</color>
    <color name="brand_dark_fg_subtle">${dark.fgSubtle}</color>
    <color name="brand_dark_border">${dark.border}</color>
    <color name="brand_dark_border_strong">${dark.borderStrong}</color>
    <color name="brand_dark_on_primary">${dark.onPrimary}</color>
    <color name="brand_dark_raised">${dark.raised}</color>
    <color name="brand_dark_accent_pale">${dark.accentPale}</color>

    <!-- The light neutrals and the reds, the same for every brand that does
         not set its own. -->
    <color name="brand_light_surface_2">${light?.surface2 ?? "#f1efe6"}</color>
    <color name="brand_light_surface_3">${light?.surface3 ?? "#e6e6da"}</color>
    <color name="brand_light_border">${light?.border ?? "#e0ded1"}</color>
    <color name="brand_light_border_strong">${light?.borderStrong ?? "#c9c8b8"}</color>
    <color name="brand_alert">${light?.alert ?? "#b3261e"}</color>
    <color name="brand_alert_pale">${light?.alertPale ?? "#f9dedc"}</color>
    <color name="brand_dark_alert">${light ? dark.alert : "#f2b8b5"}</color>

    <!-- The look this build was made with, empty for the brand's usual one.
         Screens laid out differently for it ask here. -->
    <string name="brand_look" translatable="false">${brand.look ?? ""}</string>
    <integer name="brand_corner_card">${shape?.card ?? -1}</integer>
    <integer name="brand_corner_button">${shape?.button ?? -1}</integer>
</resources>
`;
}

const xml = (s) =>
  String(s)
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&apos;");
