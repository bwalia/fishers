import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { checkContrast, listBrands, listThemes, loadBrand, BrandError } from "../src/brand.mjs";
import { validate } from "../src/schema.mjs";
import { parse as parseYaml } from "yaml";
import { webAssets, webFiles } from "../src/targets/web.mjs";
import { androidFiles } from "../src/targets/android.mjs";
import { iosFiles, iosStale } from "../src/targets/ios.mjs";
import { wslproxyFiles } from "../src/targets/wslproxy.mjs";
import {
  dnsHostsFor,
  edgeHostsFor,
  helmValues,
  hostFor,
  namespaceFor,
  zoneFor,
} from "../src/helm.mjs";

const repoRoot = join(import.meta.dirname, "..", "..", "..");

const READABLE = `
id: test-brand
name: Test Brand
legalName: Test Brand Ltd
tagline: A tagline
description: A description
domain: example.test
rings:
  int: int.example.test
  test: test.example.test
  acc: acc.example.test
  prod: www.example.test
gateway: []
support:
  email: hello@example.test
  sslEmail: admin@example.test
source:
  primary: "#8fa28a"
  primaryPale: "#c7d3c0"
  surface: "#f7f4ed"
  accent: "#c8a96b"
ramp:
  primary400: "#8fa28a"
  primary500: "#798c76"
  primary600: "#667964"
  primary700: "#556754"
  primary800: "#445645"
  primary900: "#2c3a2d"
  accent400: "#c8a96b"
  accent500: "#ac9058"
  accent600: "#927947"
  accent700: "#7e673a"
  ink900: "#202a21"
  ink700: "#374337"
  ink500: "#4e5c4d"
dark:
  bg: "#111712"
  surface: "#171d17"
  surface2: "#1c231c"
  surface3: "#242c24"
  fg: "#f3f6f0"
  fgMuted: "#c8d2c6"
  fgSubtle: "#a7b4a5"
  border: "#303a30"
  borderStrong: "#475547"
  onPrimary: "#14210f"
  raised: "#1d251d"
  accentPale: "#2e2717"
mobile:
  bundleId: test.example.app
  displayName: Test Brand
  googleIosClientId: 1234567890-testtesttesttesttesttesttesttest.apps.googleusercontent.com
`;

/** A scratch repo with whatever brand files a test needs. */
function withBrands(files, run) {
  const dir = mkdtempSync(join(tmpdir(), "brand-"));
  try {
    mkdirSync(join(dir, "brands"), { recursive: true });
    for (const [name, body] of Object.entries(files)) {
      writeFileSync(join(dir, "brands", name), body);
    }
    return run(dir);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

// ---- the real brands ----

test("this repo's brands all load and are readable", () => {
  const ids = listBrands(repoRoot);
  assert.ok(ids.includes("fishers"), "fishers is still here");
  for (const id of ids) {
    const brand = loadBrand(repoRoot, id);
    const { failed } = checkContrast(brand);
    assert.deepEqual(
      failed.map((f) => f.what),
      [],
      `${id} has unreadable pairs`,
    );
  }
});

test("every brand has its own domain and bundle id", () => {
  const brands = listBrands(repoRoot).map((id) => loadBrand(repoRoot, id));
  const domains = brands.map((b) => b.domain);
  const bundles = brands.map((b) => b.mobile.bundleId);
  assert.equal(new Set(domains).size, domains.length, "two brands share a domain");
  assert.equal(
    new Set(bundles).size,
    bundles.length,
    "two brands share a bundle id, so they are one App Store listing",
  );
});

/**
 * Gully Cricket 1.0.0 shipped with Fishers' reversed client id as its only
 * Google URL scheme, because project.yml carried Fishers' pair as a default
 * and nothing per brand overrode it. GIDSignIn compares the scheme against the
 * client id /auth/google returns, so the button appeared and every tap raised
 * missingURLScheme — on a green build, through App Store review, for a week.
 */
test("every brand has its own Google OAuth client id, reversed into its own URL scheme", () => {
  const brands = listBrands(repoRoot).map((id) => loadBrand(repoRoot, id));
  const ids = brands.map((b) => b.mobile.googleIosClientId);
  assert.equal(
    new Set(ids).size,
    ids.length,
    "two brands share a Google iOS client id, so one of them ships the other's URL scheme",
  );
  for (const brand of brands) {
    const xcconfig = iosFiles(brand, repoRoot, mkdtempSync(join(tmpdir(), "brand-ios-")))
      .find((f) => f.path.endsWith("brand.xcconfig")).contents;
    const id = xcconfig.match(/^GOOGLE_IOS_CLIENT_ID = (.+)$/m)?.[1];
    const reversed = xcconfig.match(/^GOOGLE_REVERSED_CLIENT_ID = (.+)$/m)?.[1];
    assert.equal(id, brand.mobile.googleIosClientId, `${brand.id} xcconfig lost its client id`);
    assert.equal(
      reversed,
      `com.googleusercontent.apps.${id.replace(/\.apps\.googleusercontent\.com$/, "")}`,
      `${brand.id} URL scheme is not its own client id reversed`,
    );
  }
});

test("a brand with no Google client id is refused, not defaulted", () => {
  const { mobile, ...rest } = parseYaml(
    readFileSync(join(repoRoot, "brands", "fishers.yaml"), "utf8"),
  );
  const { googleIosClientId, ...mobileWithout } = mobile;
  assert.throws(
    () => validate({ ...rest, mobile: mobileWithout }, "fishers"),
    /mobile\.googleIosClientId is missing/,
    "a brand without its own client id has to fail the build, not inherit one",
  );
  assert.throws(
    () => validate({ ...rest, mobile: { ...mobile, googleIosClientId: "not-a-client-id" } }, "fishers"),
    /mobile\.googleIosClientId must be an iOS OAuth client id/,
  );
});

// ---- the check that matters ----

/**
 * The whole point. A brand that picks a pretty colour without darkening it
 * ships a screen nobody can read, and nothing else in the build would notice.
 */
test("a brand whose text nobody can read is refused", () => {
  const unreadable = READABLE
    .replace('primary600: "#667964"', 'primary600: "#8fa28a"') // the undarkened sage
    .replace("id: test-brand", "id: bad-brand")
    .replace("bundleId: test.example.app", "bundleId: bad.example.app");

  withBrands({ "bad-brand.yaml": unreadable }, (dir) => {
    const brand = loadBrand(dir, "bad-brand");
    const { failed } = checkContrast(brand);
    assert.ok(failed.length > 0, "an undarkened primary should fail");
    assert.match(failed[0].what, /primary button/);
  });
});

// ---- what happens when a brand file is wrong ----

test("a missing brand lists the ones that exist", () => {
  withBrands({ "test-brand.yaml": READABLE }, (dir) => {
    assert.throws(
      () => loadBrand(dir, "nope"),
      (e) => e instanceof BrandError && /test-brand/.test(e.message),
    );
  });
});

test("every missing field is reported at once, not one per run", () => {
  withBrands({ "sparse.yaml": "id: sparse\n" }, (dir) => {
    try {
      loadBrand(dir, "sparse");
      assert.fail("should have refused");
    } catch (e) {
      assert.ok(e instanceof BrandError);
      for (const expected of [
        "name", "domain", "rings.prod", "source.primary", "dark.bg", "mobile.bundleId",
        "mobile.googleIosClientId",
      ]) {
        assert.match(e.message, new RegExp(expected.replace(".", "\\.")));
      }
    }
  });
});

test("a colour that is not a colour says which one", () => {
  const broken = READABLE.replace('primary: "#8fa28a"', 'primary: "sage"');
  withBrands({ "test-brand.yaml": broken }, (dir) => {
    assert.throws(() => loadBrand(dir, "test-brand"), /source\.primary is "sage"/);
  });
});

test("an id that would not survive a namespace is refused", () => {
  const broken = READABLE.replace("id: test-brand", "id: Test_Brand");
  withBrands({ "Test_Brand.yaml": broken }, (dir) => {
    assert.throws(() => loadBrand(dir, "Test_Brand"), /lowercase letters/);
  });
});

test("a bundle id that is not reverse-DNS is refused", () => {
  const broken = READABLE.replace("bundleId: test.example.app", "bundleId: TestBrand");
  withBrands({ "test-brand.yaml": broken }, (dir) => {
    assert.throws(() => loadBrand(dir, "test-brand"), /reverse-DNS/);
  });
});

test("a signing fingerprint not in the form Play Console prints is refused", () => {
  const broken = READABLE + '  androidCertSha256:\n    - "f4:23:dc:22"\n';
  withBrands({ "test-brand.yaml": broken }, (dir) => {
    assert.throws(() => loadBrand(dir, "test-brand"), /SHA-256 fingerprint/);
  });
});

test("a file whose id disagrees with its name is refused", () => {
  withBrands({ "other.yaml": READABLE }, (dir) => {
    assert.throws(() => loadBrand(dir, "other"), /The file name is the id/);
  });
});

// ---- what gets generated ----

test("the web CSS carries the ramp, not the source colours, for text", () => {
  const brand = loadBrand(repoRoot, "fishers");
  const [css] = webFiles(brand, "/tmp/x");
  assert.match(css.contents, /--sage-600: #667964/);
  assert.match(css.contents, /--ink-900: #202a21/);
  assert.match(css.contents, /Do not edit/);
});

/**
 * The stylesheet owns the palette. The only colours here are the two the
 * browser chrome is painted from, which come from metadata rather than CSS —
 * anything else has leaked, and a palette in two places drifts.
 */
test("the web constants carry only the two chrome colours", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  const [, ts] = webFiles(brand, "/tmp/x");
  assert.match(ts.contents, /"name": "Gully Cricket"/);

  const colours = ts.contents.match(/#[0-9a-f]{6}/g) ?? [];
  assert.deepEqual(
    colours.sort(),
    [brand.dark.bg, brand.source.surface].sort(),
    "a colour other than the chrome pair leaked into the constants",
  );
});

/**
 * What /.well-known/assetlinks.json vouches for. A brand whose Play signing
 * key is not known carries none, and the site then serves nothing — never
 * another brand's key, which would be a statement that is simply false.
 */
test("the web constants carry each brand's own app and only the keys its file gives", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  const [, gullyTs] = webFiles(gully, "/tmp/x");
  assert.match(gullyTs.contents, /"androidPackage": "app\.gullycricket"/);
  assert.match(gullyTs.contents, /"F4:23:DC:22:69:66:1D:55:7C:E5:71:68:07:E5:C6:79:5A:99:A4:1F:D0:94:CE:90:99:50:BA:C7:6F:F2:0F:D9"/);

  const fishers = loadBrand(repoRoot, "fishers");
  const [, fishersTs] = webFiles(fishers, "/tmp/x");
  assert.match(fishersTs.contents, /"androidPackage": "com\.fishers\.app"/);
  assert.match(fishersTs.contents, /"androidCertSha256": \[\]/);
});

test("android resources are written under the flavour's own directory", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  const files = androidFiles(brand, repoRoot);
  // Everything under the flavour's own res/ — values for the strings and
  // colours, mipmap-* for the launcher icon.
  assert.ok(files.every((f) => f.path.includes("/src/gullycricket/res/")));
  assert.match(files[0].contents, /<string name="app_name">Gully Cricket<\/string>/);
  assert.ok(
    files.some((f) => f.path.endsWith("/mipmap-xxxhdpi/ic_launcher.png")),
    "the flavour has no launcher icon of its own",
  );
});

/**
 * The Android release build fell back to a host written into the source —
 * Fishers' — when CI passed none, so the Gully Cricket bundle would have signed
 * people into Fishers. The host has to arrive from the brand file, per brand.
 */
test("every brand's android app is given its own production host", () => {
  const brands = listBrands(repoRoot).map((id) => loadBrand(repoRoot, id));
  for (const brand of brands) {
    const strings = androidFiles(brand, repoRoot).find((f) => f.path.endsWith("/values/strings.xml"));
    assert.ok(strings, `${brand.id} has no strings.xml`);
    const host = strings.contents.match(/<string name="brand_api_host">([^<]+)<\/string>/)?.[1];
    assert.equal(host, brand.rings.prod, `${brand.id} is not pointed at its own host`);
  }
  const hosts = brands.map((b) => b.rings.prod);
  assert.equal(new Set(hosts).size, hosts.length, "two brands share a production host");
});

/**
 * A brand name is somebody's input. Unescaped it breaks the XML, and the
 * generated header used to carry it raw — which no amount of escaping the
 * element content would have saved.
 */
test("a brand name with xml characters in it cannot break the resources", () => {
  const brand = { ...loadBrand(repoRoot, "fishers"), name: "Tom & Jerry's <XI>" };
  const [strings] = androidFiles(brand, repoRoot);

  assert.match(strings.contents, /Tom &amp; Jerry&apos;s &lt;XI&gt;/);
  assert.ok(
    !/Tom & Jerry/.test(strings.contents),
    "the raw name appears somewhere, which would break the XML",
  );
  assert.ok(!/<XI>/.test(strings.contents), "an unescaped tag leaked through");
});

/** Machine-written headers name the file they came from, never free text. */
test("generated headers carry no brand name at all", () => {
  const brand = { ...loadBrand(repoRoot, "fishers"), name: "-- broken --" };
  for (const file of androidFiles(brand, repoRoot)) {
    if (Buffer.isBuffer(file.contents)) continue; // the icons, which say nothing
    const header = file.contents.split("\n").slice(0, 3).join("\n");
    assert.ok(!header.includes("broken"), `a name reached a header: ${header}`);
  }
});

test("an id with a doubled hyphen is refused, because XML comments forbid it", () => {
  const broken = READABLE
    .replace("id: test-brand", "id: test--brand")
    .replace("bundleId: test.example.app", "bundleId: test.example.app");
  withBrands({ "test--brand.yaml": broken }, (dir) => {
    assert.throws(() => loadBrand(dir, "test--brand"), /single-hyphen separated/);
  });
});

test("the iOS xcconfig carries the bundle id that makes it its own listing", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  const [xcconfig] = iosFiles(brand, repoRoot);
  assert.match(xcconfig.contents, /PRODUCT_BUNDLE_IDENTIFIER = app\.gullycricket/);
});

/**
 * The bug this guards: the host was generated into brand.xcconfig and read by
 * nothing, while project.yml and AppConfig.swift each wrote "www.fishers.cloud"
 * as a literal. GullyCricket's TestFlight build therefore signed into Fishers'
 * production database and showed Fishers' clubs — under GullyCricket's icon and
 * name, which made it look like a theming bug rather than the wrong server.
 *
 * Both halves are asserted here: that the brand still offers the host, and that
 * the iOS project reaches for it by name instead of naming a brand.
 */
test("a Release build points at its own brand's host, not a literal one", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const [xcconfig, swift] = iosFiles(brand, repoRoot);
    assert.match(
      xcconfig.contents,
      new RegExp(`^FISHERS_API_HOST = ${brand.rings.prod}$`, "m"),
      `${id}: brand.xcconfig does not carry its own prod host`,
    );
    assert.match(
      swift.contents,
      new RegExp(`static let apiHost = ${JSON.stringify(brand.rings.prod)}`),
      `${id}: Brand.apiHost is not its own prod host`,
    );
  }

  const project = readFileSync(join(repoRoot, "ios", "project.yml"), "utf8");
  for (const key of ["FISHERS_API_BASE_URL", "FISHERS_WEB_BASE_URL"]) {
    assert.match(
      project,
      new RegExp(`${key}: "https://\\$\\(FISHERS_API_HOST\\)"`),
      `Release ${key} must be https://$(FISHERS_API_HOST), so it follows the brand`,
    );
  }
  // The home-screen label: CFBundleDisplayName beats CFBundleName, so a literal
  // here put Fishers under every brand's icon.
  assert.match(project, /CFBundleDisplayName: "\$\(PRODUCT_NAME\)"/);

  // No brand's host written into the iOS sources as a value. Any of them
  // appearing is the same mistake again, whichever brand is the hardcoded one.
  // Comments are stripped first: the notes above explain the bug by naming the
  // host it used to be, which is documentation rather than a setting.
  const code = (file) =>
    readFileSync(join(repoRoot, "ios", file), "utf8")
      .split("\n")
      .filter((line) => !/^\s*(#|\/\/)/.test(line))
      .join("\n");
  for (const id of listBrands(repoRoot)) {
    const { domain } = loadBrand(repoRoot, id);
    for (const file of ["project.yml", "Fishers/Config/AppConfig.swift"]) {
      assert.doesNotMatch(
        code(file),
        new RegExp(domain.replace(/\./g, "\\.")),
        `ios/${file} names ${domain} — use FISHERS_API_HOST / Brand.apiHost`,
      );
    }
  }
});

/**
 * SwiftUI reaches for AccentColor without being asked, so a brand that did not
 * write one would be its own colour everywhere it named one and Fishers' sage
 * everywhere it did not — the hardest kind of wrong to see in a screenshot.
 */
test("the iOS accent colour is the brand's, in both appearances", () => {
  const files = iosFiles(loadBrand(repoRoot, "gullycricket"), repoRoot);
  const accent = files.find((f) => f.path.endsWith("AccentColor.colorset/Contents.json"));
  assert.ok(accent, "no AccentColor was generated");
  const { colors } = JSON.parse(accent.contents);
  const [light, dark] = colors;
  // #a54f18 — GullyCricket's primary600, the step that carries white text.
  assert.equal(light.color.components.red, (0xa5 / 255).toFixed(3));
  assert.equal(dark.appearances[0].value, "dark");
  assert.notDeepEqual(light.color.components, dark.color.components);
});

/**
 * The generated Swift is the whole palette, not a sample of it: a colour the
 * app cannot get from Brand is a colour somebody writes as a hex literal, and
 * a hex literal is where the last brand stayed.
 */
test("the generated Swift carries every ramp and dark colour", () => {
  const [, swift] = iosFiles(loadBrand(repoRoot, "gullycricket"), repoRoot);
  for (const name of ["primary600", "primary900", "accent700", "ink500"]) {
    assert.match(swift.contents, new RegExp(`static let ${name} = Color\\(hex:`));
  }
  for (const name of ["bg", "surface2", "fgMuted", "borderStrong"]) {
    assert.match(swift.contents, new RegExp(`static let ${name} = Color\\(hex:`));
  }
});

/**
 * Sign in with Apple checks the identity token's audience against this. The
 * token is minted by the brand's own iOS build, so it carries that brand's
 * bundle id — and the API falls back to com.fishers.app when APPLE_CLIENT_ID
 * is unset, which silently broke Apple sign-in on every brand but Fishers.
 */
test("every brand's Helm overlay names its own bundle id for Apple sign-in", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    for (const ring of Object.keys(brand.rings)) {
      assert.match(
        helmValues(brand, ring),
        new RegExp(`^  appleClientId: ${brand.mobile.bundleId.replace(/\./g, "\\.")}$`, "m"),
        `${id} ${ring}: appleClientId is not the brand's own bundle id`,
      );
    }
  }
});

/**
 * The release workflows append this straight to $GITHUB_ENV, and fastlane's
 * Appfile and Fastfile read both. A change to the shape here is a change to
 * which App Store listing a build is signed for.
 */
test("a brand's mobile identity is shell the workflows can append", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  assert.equal(brand.mobile.bundleId, "app.gullycricket");
  // The display name is two words; the id, which is a namespace and a Gradle
  // flavour, is one.
  assert.equal(brand.mobile.displayName, "Gully Cricket");
  assert.equal(brand.id, "gullycricket");
});

test("the helm overlay tells the API whose email it is sending", () => {
  const gully = parseYaml(helmValues(loadBrand(repoRoot, "gullycricket"), "prod"));
  assert.equal(gully.config.brandName, "Gully Cricket");
  assert.match(gully.config.brandColor, /^#[0-9a-f]{6}$/i);
  assert.equal(gully.config.brandSupportEmail, "hello@gullycricket.app");
  const fishers = parseYaml(helmValues(loadBrand(repoRoot, "fishers"), "prod"));
  assert.equal(fishers.config.brandName, "Fishers");
});

test("the helm overlay carries the brand and its host", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  const values = helmValues(brand, "int");
  assert.match(values, /hostname: int\.gullycricket\.app/);
  assert.match(values, /brand: gullycricket/);
});

/**
 * A gateway belongs to one brand: its Service lives in that brand's namespace.
 * A ring without one must say so, because naming a Service that is not there
 * does not fail the deploy — Traefik drops the paths and answers 404, which is
 * how GullyCricket's int came up with no /api, /swagger-ui or /health.
 */
test("the overlay turns Kong off for a brand with no gateway of its own", () => {
  assert.match(helmValues(loadBrand(repoRoot, "gullycricket"), "int"), /enabled: false/);
  assert.match(helmValues(loadBrand(repoRoot, "fishers"), "int"), /enabled: true/);
  // Fishers has it on int and nowhere else. A ring that quietly gained one
  // would send every browser call to the API through a gateway nobody sized.
  for (const ring of ["test", "acc", "prod"]) {
    assert.match(
      helmValues(loadBrand(repoRoot, "fishers"), ring),
      /enabled: false/,
      `fishers ${ring} has no gateway deployed`,
    );
  }
});

test("a gateway on a ring that does not exist is rejected, not deployed", () => {
  const brand = { ...loadBrand(repoRoot, "fishers"), gateway: ["stagng"] };
  assert.throws(() => validate(brand, "brands/x.yaml"), /not a ring/);
});

/**
 * The overlay is only what differs by brand. Repeating the ring's own values
 * is how two files drift until one ring is a version behind.
 */
test("the overlay does not repeat what the ring already decides", () => {
  const values = helmValues(loadBrand(repoRoot, "fishers"), "prod");
  for (const leaked of ["replicaCount", "image:", "resources:", "secretName"]) {
    assert.ok(!values.includes(leaked), `${leaked} does not belong in the overlay`);
  }
});

/**
 * Fishers' namespace is what it has always been. If this changes, an existing
 * deploy moves to a new namespace and leaves its database behind.
 */
test("fishers keeps the namespace it already has", () => {
  const brand = loadBrand(repoRoot, "fishers");
  assert.equal(namespaceFor(brand, "int"), "fishers-int");
  assert.equal(namespaceFor(brand, "prod"), "fishers-prod");
});

test("a new brand gets its own namespace, which is what separates the data", () => {
  const brand = loadBrand(repoRoot, "gullycricket");
  assert.equal(namespaceFor(brand, "int"), "gullycricket-int");
});

test("an unknown ring is refused by name, not with undefined", () => {
  const brand = loadBrand(repoRoot, "fishers");
  assert.throws(() => hostFor(brand, "staging"), /has no "staging" ring/);
  assert.throws(() => namespaceFor(brand, "staging"), /int, test, acc, prod/);
});

// ---- the edge ----

test("a ring's hosts come from the brand, and prod carries the apex", () => {
  const fishers = loadBrand(repoRoot, "fishers");
  assert.deepEqual(edgeHostsFor(fishers, "int"), ["int.fishers.cloud"]);
  assert.deepEqual(edgeHostsFor(fishers, "prod"), ["www.fishers.cloud", "fishers.cloud"]);
});

/**
 * The apex is an A record at the zone root. A CNAME cannot coexist with one,
 * so Cloudflare refuses the upsert and takes the whole deploy with it — the
 * apex needs the vhost, for its own certificate, and nothing else.
 */
test("the apex is left out of the CNAMEs", () => {
  const fishers = loadBrand(repoRoot, "fishers");
  assert.deepEqual(dnsHostsFor(fishers, "prod"), ["www.fishers.cloud"]);
  assert.ok(!dnsHostsFor(fishers, "prod").includes("fishers.cloud"));
});

test("a second brand registers in its own zone, not somebody else's", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  assert.equal(zoneFor(gully), "gullycricket.app");
  assert.deepEqual(edgeHostsFor(gully, "int"), ["int.gullycricket.app"]);
  assert.deepEqual(
    edgeHostsFor(gully, "prod"),
    ["www.gullycricket.app", "gullycricket.app"],
  );
});

test("no brand's hosts stray into another brand's zone", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    for (const ring of ["int", "test", "acc", "prod"]) {
      for (const host of edgeHostsFor(brand, ring)) {
        assert.ok(
          host === brand.domain || host.endsWith(`.${brand.domain}`),
          `${id} ${ring} registers ${host}, which is not in ${brand.domain}`,
        );
      }
    }
  }
});

// ---- assets ----

/**
 * A brand without its own mark is not ready, and a fallback here would mean
 * shipping somebody else's logo under a different name.
 */
test("a brand without its own icons is refused, by name", () => {
  const brand = { ...loadBrand(repoRoot, "fishers"), id: "no-such-brand" };
  assert.throws(
    () => webAssets(brand, repoRoot),
    /icon-192\.png.*brands\/no-such-brand/s,
  );
});

test("every brand in this repo supplies its own icons", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const files = webAssets(brand, repoRoot);
    assert.equal(files.length, 4, `${id} is missing an asset`);
    for (const f of files) {
      assert.ok(f.contents.length > 0, `${id}: ${f.path} is empty`);
    }
  }
});

/**
 * A brand drawn as vector and a brand whose logo arrived as artwork both have
 * to reach the header, and the component cannot guess which: a browser will
 * not render a PNG that is served as mark.svg. So whichever file the brand has
 * is the one copied, and the path it lands at is generated into
 * brand.generated.ts rather than written into the component.
 */
test("the header mark is served from the file the brand actually has", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const mark = webAssets(brand, repoRoot)
      .map((f) => f.path)
      .find((p) => /\/mark(-\d+)?\.(svg|png)$/.test(p));
    assert.ok(mark, `${id} copies no mark at all`);
    const name = mark.slice(mark.lastIndexOf("/") + 1);
    const ts = webFiles(brand, repoRoot).find((f) =>
      f.path.endsWith("brand.generated.ts"),
    );
    assert.ok(
      String(ts.contents).includes(`"markSrc": "/${name}"`),
      `${id}: brand.generated.ts does not point at ${name}`,
    );
  }
});

/**
 * An apex belongs to a domain, so it cannot live in a ring's values file. One
 * did: values-prod.yaml named a brand's bare domain outright, which gave every
 * brand's prod ingress that same apex. The brand that did not own it answered
 * 404 on its own domain, and two Ingresses in two namespaces claimed one
 * hostname with only Traefik to choose between them.
 */
test("every brand's prod ring carries its own apex and no one else's", () => {
  const brands = listBrands(repoRoot).map((id) => loadBrand(repoRoot, id));
  for (const brand of brands) {
    const prod = parseYaml(helmValues(brand, "prod"));
    assert.deepEqual(
      prod.ingress.redirectHosts,
      [brand.domain],
      `${brand.id} prod should redirect exactly its own apex`,
    );
    const theirs = brands.filter((b) => b.id !== brand.id).map((b) => b.domain);
    for (const other of theirs) {
      assert.ok(
        !prod.ingress.redirectHosts.includes(other),
        `${brand.id} prod claims ${other}`,
      );
    }
    // Only prod has a bare domain beside its www.
    for (const ring of Object.keys(brand.rings).filter((r) => r !== "prod")) {
      assert.deepEqual(
        parseYaml(helmValues(brand, ring)).ingress.redirectHosts,
        [],
        `${brand.id} ${ring} should carry no apex`,
      );
    }
  }
});

/**
 * The browser tab and the iOS home screen used to come from one icon.svg
 * committed under web/src/app, so every brand wore whichever brand drew it —
 * GullyCricket's tab showed Fishers' ball. They are generated per brand now,
 * and this is what keeps them that way.
 */
test("the tab and home-screen icons come from the brand's own artwork", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const files = webFiles(brand, repoRoot);
    for (const [out, src] of [
      ["icon.png", "icon-192.png"],
      ["apple-icon.png", "icon-512.png"],
    ]) {
      const written = files.find((f) => f.path.endsWith(`app/${out}`));
      assert.ok(written, `${id} generates no ${out}`);
      assert.ok(
        written.contents.equals(
          readFileSync(join(repoRoot, "brands", id, src)),
        ),
        `${id}: ${out} is not that brand's ${src}`,
      );
    }
  }
});

/**
 * A mark drawn for a light page has nothing to stand on when the page is dark:
 * GullyCricket's is navy on transparent, and in dark mode it was not faint, it
 * was absent. The dark one is the brand's full-bleed icon — and it has to be a
 * file the web build actually copies, or the fix is a 404 that only shows up
 * for people using dark mode.
 */
test("the dark mark points at a file the web build ships", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const shipped = webAssets(brand, repoRoot).map((f) =>
      f.path.slice(f.path.lastIndexOf("/") + 1),
    );
    const ts = String(
      webFiles(brand, repoRoot).find((f) =>
        f.path.endsWith("brand.generated.ts"),
      ).contents,
    );
    const named = ts.match(/"markSrcDark": "\/([^"]+)"/);
    assert.ok(named, `${id} has no markSrcDark`);
    assert.ok(
      shipped.includes(named[1]),
      `${id}: markSrcDark is /${named[1]}, which the web build does not copy`,
    );
  }
});

test("no two brands ship the same icon", () => {
  const seen = new Map();
  for (const id of listBrands(repoRoot)) {
    const [icon] = webAssets(loadBrand(repoRoot, id), repoRoot);
    const key = icon.contents.toString("base64");
    const owner = seen.get(key);
    assert.ok(!owner, `${id} ships ${owner}'s icon`);
    seen.set(key, id);
  }
});

/** The browser chrome is painted from metadata, not from the stylesheet. */
test("the chrome colours reach the typescript", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  const [, ts] = webFiles(gully, "/tmp/x");
  assert.match(ts.contents, /"themeLight": "#fdf7f2"/);
  assert.match(ts.contents, /"themeDark": "#1a1210"/);
});

// ---- themes: a new look behind a flag ----

const cssOf = (brand) =>
  String(webFiles(brand, repoRoot).find((f) => f.path.endsWith("brand.generated.css")).contents);

test("without a theme nothing of the new look is written, for any brand", () => {
  for (const id of listBrands(repoRoot)) {
    const css = cssOf(loadBrand(repoRoot, id));
    assert.ok(!css.includes("@font-face"), `${id} hosts a font it never had`);
    assert.ok(!/--brand-(?!dark-)/.test(css), `${id} overrides a shared value`);
    assert.ok(!css.includes("--brand-dark-alert"), `${id} overrides the shared red`);
  }
});

test("a brand without the theme is built exactly as it was", () => {
  assert.deepEqual(loadBrand(repoRoot, "fishers", "england"), loadBrand(repoRoot, "fishers"));
});

test("every theme is readable, and keeps the brand's identity", () => {
  for (const id of listBrands(repoRoot)) {
    for (const theme of listThemes(repoRoot, id)) {
      const plain = loadBrand(repoRoot, id);
      const themed = loadBrand(repoRoot, id, theme);
      assert.deepEqual(checkContrast(themed).failed, [], `${id}/${theme} has unreadable text`);
      for (const key of ["id", "name", "domain", "rings", "mobile", "support", "stores"]) {
        assert.deepEqual(themed[key], plain[key], `${id}/${theme} moved ${key}`);
      }
    }
  }
});

test("the england theme reaches the stylesheet, and every font it names is shipped", () => {
  const brand = loadBrand(repoRoot, "gullycricket", "england");
  const css = cssOf(brand);
  assert.match(css, /--sage-600: #12402f;/);
  assert.match(css, /--brand-alert: #9b1c31;/);
  assert.match(css, /--brand-radius-pill: 6px;/);
  const shipped = webAssets(brand, repoRoot).map((f) => f.path);
  const named = [...css.matchAll(/url\("(\/fonts\/[^"]+)"\)/g)].map((m) => m[1]);
  assert.equal(named.length, brand.type.faces.length);
  for (const url of named) {
    assert.ok(shipped.some((p) => p.endsWith(`public${url}`)), `${url} is not shipped`);
  }
});

test("a theme nobody has is refused rather than ignored", () => {
  assert.throws(() => loadBrand(repoRoot, "gullycricket", "englnd"), /No theme called "englnd".*england/s);
});

test("a theme cannot change who the brand is", () => {
  withBrands({ "test-brand.yaml": READABLE }, (root) => {
    mkdirSync(join(root, "brands", "test-brand"));
    writeFileSync(join(root, "brands", "test-brand", "theme-new.yaml"), "domain: elsewhere.test\n");
    assert.throws(() => loadBrand(root, "test-brand", "new"), /sets domain.*only the look/s);
  });
});

// ---- the edge vhost specs ----

/**
 * Fishers' specs are live and working. The generator has to reproduce them
 * exactly, or adopting it silently rewrites a working edge — which is the kind
 * of change that is only noticed when a certificate stops renewing.
 */
test("the generator reproduces the committed fishers specs byte for byte", () => {
  const brand = loadBrand(repoRoot, "fishers");
  for (const file of wslproxyFiles(brand, repoRoot)) {
    const committed = readFileSync(file.path, "utf8");
    assert.equal(
      JSON.stringify(JSON.parse(file.contents), null, 2),
      JSON.stringify(JSON.parse(committed), null, 2),
      `${file.path} would be rewritten`,
    );
  }
});

test("every hostname a brand answers on gets a spec", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  const paths = wslproxyFiles(gully, "/repo").map((f) => f.path);
  for (const host of ["int.gullycricket.app", "www.gullycricket.app", "gullycricket.app"]) {
    assert.ok(
      paths.some((p) => p.endsWith(`host-${host}.json`)),
      `${host} has no vhost spec`,
    );
  }
});

/** Let's Encrypt writes about expiring certificates; a customer must not land there. */
test("the certificate address is not the support address", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    assert.notEqual(
      brand.support.sslEmail,
      brand.support.email,
      `${id} points certificate mail at its support address`,
    );
  }
});

// ---- placement: a ring pinned to one node ----

import { placementValues } from "../src/helm.mjs";

test("a pinned ring renders nodeSelector, the edge toleration and local volumes; others render nothing", () => {
  const brand = loadBrand(join(import.meta.dirname, "..", "..", ".."), "gullycricket");
  const prod = parseYaml(placementValues(brand, "prod"));
  assert.deepEqual(prod.nodeSelector, { "kubernetes.io/hostname": "vps005" });
  assert.equal(prod.tolerations[0].key, "node-role.kubernetes.io/edge");
  assert.deepEqual(prod.localVolumes, { enabled: true, node: "vps005", path: "/var/lib/fishers/gullycricket-prod" });
  assert.deepEqual(parseYaml(placementValues(brand, "int")), {});
  assert.throws(() => placementValues(brand, "staging"), /no "staging" ring/);
});

test("placement must name a ring of the brand, a node and its address", () => {
  const brand = loadBrand(join(import.meta.dirname, "..", "..", ".."), "gullycricket");
  const bad = {
    ...brand,
    placement: { staging: { node: "vps005", address: "77.68.21.34" }, prod: { node: "Not A Node!" }, int: { node: "vps005", address: "77.68.21.340" } },
  };
  const problems = (() => {
    try {
      validate(bad, "brands/gullycricket.yaml");
      return [];
    } catch (e) {
      return String(e.message ?? e);
    }
  })();
  assert.match(String(problems), /placement\.staging/);
  assert.match(String(problems), /placement\.prod\.node/);
  assert.match(String(problems), /placement\.prod\.address/, "no address: the edge wouldn't know where to send it");
  assert.match(String(problems), /placement\.int\.address/);
  assert.doesNotMatch(String(problems), /placement\.staging\.address/);
});

/**
 * The home cluster's Traefik can't reach a pinned ring's pods, so the edge has
 * to send that ring's hosts — and only those — straight to the node.
 */
test("a pinned ring's hosts get a rule of their own, aimed at the node", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  const files = Object.fromEntries(wslproxyFiles(gully, "/repo").map((f) => [f.path.split("/").pop(), JSON.parse(f.contents)]));
  const rule = files["rule-gullycricket-prod-vps005.json"];
  assert.ok(rule, "no rule for the pinned ring");
  assert.equal(rule.id, "gullycricket-prod-vps005");
  assert.deepEqual(rule.match.response.backends.map((b) => b.address), ["77.68.21.34:80"]);
  assert.deepEqual(rule.servers, ["host:www.gullycricket.app", "host:gullycricket.app"]);
  assert.equal(files["host-www.gullycricket.app.json"].rules, "gullycricket-prod-vps005");
  assert.equal(files["host-gullycricket.app.json"].rules, "gullycricket-prod-vps005");
  for (const ring of ["int", "test", "acc"]) {
    assert.equal(files[`host-${ring}.gullycricket.app.json`].rules, "fishers-prod-default", `${ring} moved with prod`);
  }
});

/** What register-edge-vhost.yml imports is what the brand file says. */
test("the committed gullycricket specs, rule included, are what the generator writes", () => {
  const gully = loadBrand(repoRoot, "gullycricket");
  for (const file of wslproxyFiles(gully, repoRoot)) {
    assert.equal(readFileSync(file.path, "utf8"), file.contents, `${file.path} is stale: run brand generate gullycricket --wslproxy`);
  }
});

// ---- the look, in the apps ----

const inApp = (files) => Object.fromEntries(files.map((f) => [f.path.replace(/^\/out\//, ""), f.contents]));

test("without the look an app gets no fonts, no adaptive icon and no new colours", () => {
  for (const id of listBrands(repoRoot)) {
    const brand = loadBrand(repoRoot, id);
    const android = Object.keys(inApp(androidFiles(brand, repoRoot, "/out")));
    assert.deepEqual(android.filter((p) => /^(font|raw|drawable|mipmap-anydpi|values-night)/.test(p)), [], id);
    const ios = inApp(iosFiles(brand, repoRoot, "/out"));
    assert.deepEqual(Object.keys(ios).filter((p) => /Fonts|dark|tinted/i.test(p)), [], id);
    assert.match(ios["Brand.generated.swift"], /static let name = ""/, id);
  }
});

test("with the look both apps get the same three fonts, whole", () => {
  const brand = loadBrand(repoRoot, "gullycricket", "england");
  const android = inApp(androidFiles(brand, repoRoot, "/out"));
  const ios = inApp(iosFiles(brand, repoRoot, "/out"));
  for (const [role, { file }] of Object.entries(brand.type.app)) {
    const font = readFileSync(join(repoRoot, file));
    assert.equal(font.readUInt32BE(0), 0x00010000, `${file} is not a TrueType font`);
    assert.ok(font.equals(android[`font/brand_${role.toLowerCase()}.ttf`]), `android ${role}`);
    assert.ok(font.equals(ios[`Fonts/${file.split("/").pop()}`]), `ios ${role}`);
  }
});

test("with the look the phone can cut and tint the icon, and opens on the page colour", () => {
  const brand = loadBrand(repoRoot, "gullycricket", "england");
  const android = inApp(androidFiles(brand, repoRoot, "/out"));
  assert.match(android["mipmap-anydpi-v26/ic_launcher.xml"], /<monochrome /);
  assert.ok(android["values/brand_window.xml"].includes(brand.source.surface));
  assert.ok(android["values-night/brand_window.xml"].includes(brand.dark.bg));
  const ios = inApp(iosFiles(brand, repoRoot, "/out"));
  const icon = JSON.parse(ios["Assets.xcassets/AppIcon.appiconset/Contents.json"]);
  assert.deepEqual(icon.images.map((i) => i.appearances?.[0].value ?? "any").sort(), ["any", "dark", "tinted"]);
  for (const { filename } of icon.images) assert.ok(ios[`Assets.xcassets/AppIcon.appiconset/${filename}`], filename);
});

test("going back to a brand without the look clears the fonts it left", () => {
  assert.deepEqual(iosStale(repoRoot, "/out"), ["/out/Fonts"]);
});
