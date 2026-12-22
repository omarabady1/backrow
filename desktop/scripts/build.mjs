// Builds the desktop app into dist/: main.cjs (the app), preload.cjs (the window's bridge)
// and renderer/ (the web app from client/dist, which must be built first).
import { build } from "esbuild";
import { cp, rm, stat } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const path = (p) => fileURLToPath(new URL(p, import.meta.url));
const stub = (name) => path(`../stubs/${name}.js`);

const common = {
  bundle: true,
  platform: "node",
  format: "cjs",
  target: "node22",
  logLevel: "warning",
  external: ["electron"],
};

// The OpenSubtitles API key comes from desktop/.env (git ignores it) and is built into the app.
try {
  process.loadEnvFile(path("../.env"));
} catch {
  // No .env: subtitle search says it isn't set up.
}
const openSubtitlesKey = process.env.BACKROW_OPENSUBTITLES_KEY ?? "";
if (!openSubtitlesKey) console.warn("No BACKROW_OPENSUBTITLES_KEY in desktop/.env: subtitle search uses only Stremio's addon");

// Start clean: everything in dist/ ships in the installer.
await rm(path("../dist"), { recursive: true, force: true });

await build({
  ...common,
  entryPoints: [path("../src/main.ts")],
  outfile: path("../dist/main.cjs"),
  // WebRTC and uTP need native modules; the app uses plain TCP peers instead.
  alias: { "webrtc-polyfill": stub("webrtc-polyfill"), "utp-native": stub("utp-native") },
  define: { "import.meta.url": "__importMetaUrl", __OPENSUBTITLES_KEY__: JSON.stringify(openSubtitlesKey) },
  banner: { js: "const __importMetaUrl = require('node:url').pathToFileURL(__filename).href;" },
});
await build({ ...common, entryPoints: [path("../src/preload.ts")], outfile: path("../dist/preload.cjs") });

const client = path("../../client/dist/");
if (!(await stat(path("../../client/dist/index.html")).catch(() => null))) {
  throw new Error("Build the web app first: npm run build -w client");
}
await cp(client, path("../dist/renderer"), { recursive: true });
console.log("Built desktop/dist");
