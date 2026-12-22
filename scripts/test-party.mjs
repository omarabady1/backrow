// Opens two copies of the app for trying a party on one PC: "you" (your normal data) and a
// friend (its own downloads and settings in %APPDATA%\BackRow-friend). Both use a local room
// server on port 8794, started here unless one is already running, so the live one is untouched.
// Builds first, so the windows run the code as it is now. Closing both windows ends it.
//   npm run test:party      (or double-click "Test party.bat")
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, openSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const PORT = 8794;
const origin = `http://localhost:${PORT}`;
const root = fileURLToPath(new URL("..", import.meta.url));
const electron = createRequire(join(root, "desktop", "package.json"))("electron");

function run(command) {
  console.log(`> ${command}`);
  if (spawnSync(command, { cwd: root, stdio: "inherit", shell: true }).status !== 0) {
    console.error(`Failed: ${command}`);
    process.exit(1);
  }
}

async function serverUp() {
  try {
    await fetch(origin, { signal: AbortSignal.timeout(1000) });
    return true;
  } catch {
    return false;
  }
}

/** Windows doesn't stop a shell's children with it, so the whole process tree goes. */
function stop(child) {
  spawnSync("taskkill", ["/pid", String(child.pid), "/t", "/f"], { stdio: "ignore" });
}

run("npm run build");
run("npm run build -w desktop");

let server = null;
if (await serverUp()) {
  console.log(`Using the room server already running on ${origin}`);
} else {
  console.log(`Starting a local room server on ${origin}`);
  server = spawn(`npx wrangler dev --port ${PORT} --ip 127.0.0.1`, {
    cwd: join(root, "server"),
    stdio: "ignore",
    shell: true,
  });
  const deadline = Date.now() + 60_000;
  while (!(await serverUp())) {
    if (Date.now() > deadline) {
      console.error("The room server didn't start within a minute.");
      stop(server);
      process.exit(1);
    }
    await new Promise((r) => setTimeout(r, 500));
  }
}

/** Each window's messages go to test-party.log in its data folder, new each time. */
function open(name, dataDir, env) {
  mkdirSync(dataDir, { recursive: true });
  const log = openSync(join(dataDir, "test-party.log"), "w");
  const child = spawn(electron, ["."], {
    cwd: join(root, "desktop"),
    stdio: ["ignore", log, log],
    env: { ...process.env, BACKROW_SERVER_ORIGIN: origin, ...env },
  });
  console.log(`Opened ${name}`);
  return new Promise((resolve) => child.on("exit", resolve));
}

const appData = process.env.APPDATA ?? "";
const friendData = join(appData, "BackRow-friend");
await Promise.all([
  open("your window", join(appData, "BackRow"), {}),
  open("the friend's window", friendData, { BACKROW_DATA_DIR: friendData }),
]);

if (server) stop(server);
console.log("Both windows closed.");
