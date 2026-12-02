import test from "node:test";
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";

const DIST = resolve(import.meta.dirname, "../dist");

test("production web build emits chunk-split bundles, assets, and stays within main-chunk budget", () => {
  assert.ok(existsSync(resolve(DIST, "index.html")), "Run `npm run build:web` before verifying production bundle E2E");

  const html = readFileSync(resolve(DIST, "index.html"), "utf8");
  assert.match(html, /<script type="module" crossorigin src="\.?\/assets\/index-[A-Za-z0-9_-]+\.js"><\/script>/);
  assert.match(html, /href="\.?\/assets\/index-[A-Za-z0-9_-]+\.css"/);

  const assets = readdirSync(resolve(DIST, "assets"));
  const indexJs = assets.find((f) => /^index-.*\.js$/.test(f));
  const vendorReact = assets.find((f) => /^vendor-react-.*\.js$/.test(f));
  const vendorThree = assets.find((f) => /^vendor-three-.*\.js$/.test(f));
  const lazyScreens = assets.find((f) => /^Screens-.*\.js$/.test(f));

  assert.ok(indexJs, "Expected main index-*.js chunk");
  assert.ok(vendorReact, "Expected split vendor-react-*.js chunk");
  assert.ok(vendorThree, "Expected split vendor-three-*.js chunk");
  assert.ok(lazyScreens, "Expected lazy-loaded Screens-*.js chunk");

  const mainBytes = statSync(resolve(DIST, "assets", indexJs)).size;
  assert.ok(mainBytes < 250_000, `Main index chunk too large (${mainBytes} bytes >= 250 kB)`);

  assert.ok(assets.some((f) => f.endsWith(".woff2")), "Expected bundled font .woff2 assets");
  assert.ok(!assets.some((f) => f.endsWith(".mp4")), "Legacy character video assets should not be emitted");
});
