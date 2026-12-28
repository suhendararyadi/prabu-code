// Runs the flows in tests/flows, each against a daemon of its own with a stand-in for Claude Code.
// Usage: bun tests/run.ts [flow...]   (needs `cargo build -p prabu-daemon` first)
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "fs";
import { createServer } from "net";
import { tmpdir } from "os";
import { join, resolve } from "path";

const here = import.meta.dir;
const daemon = resolve(process.env.PRABU_DAEMON ?? join(here, "../../target/debug/prabu-daemon"));
if (!existsSync(daemon)) {
  console.error(`No daemon at ${daemon}. Run "cargo build -p prabu-daemon" first.`);
  process.exit(1);
}
const all = readdirSync(join(here, "flows")).map((f) => f.replace(/\.ts$/, "")).sort();
const flows = process.argv.length > 2 ? process.argv.slice(2) : all;

const freePort = () =>
  new Promise<number>((done) => {
    const server = createServer().listen(0, "127.0.0.1", () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });

async function run(flow: string) {
  const root = realpathSync(mkdtempSync(join(tmpdir(), `prabu-ui-${flow}-`)));
  const prefix = join(root, "prefix");
  const home = join(prefix, "home");
  const project = join(root, "project");
  for (const dir of [join(prefix, "bin"), home, project, join(root, "data"), join(root, "web"), join(root, "tmp")]) {
    mkdirSync(dir, { recursive: true });
  }
  const claude = join(prefix, "bin/claude");
  copyFileSync(join(here, "fake-claude.sh"), claude);
  // Android has no /bin/sh.
  writeFileSync(claude, readFileSync(claude, "utf8").replace(/^#!.*/, `#!${Bun.which("sh")}`));
  chmodSync(claude, 0o755);

  const port = await freePort();
  const serverPort = await freePort();
  const token = "b".repeat(64);
  const { PATH, LD_PRELOAD, LD_LIBRARY_PATH } = process.env;
  const env = {
    PATH, LD_PRELOAD, LD_LIBRARY_PATH,
    PREFIX: prefix, HOME: home, TMPDIR: join(root, "tmp"),
    PRABU_HOST_TOKEN: token, FAKE_SERVER_PORT: String(serverPort),
    GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "Test", GIT_AUTHOR_EMAIL: "test@example.com",
    GIT_COMMITTER_NAME: "Test", GIT_COMMITTER_EMAIL: "test@example.com",
  };
  const log = join(root, "daemon.log");
  const server = Bun.spawn(
    [daemon, "--port", String(port), "--data-dir", join(root, "data"), "--prefix-dir", prefix, "--web-dir", join(root, "web")],
    { cwd: root, env, stdin: "ignore", stdout: Bun.file(log), stderr: Bun.file(log) },
  );
  const started = Date.now();
  let output = "";
  let code = 1;
  try {
    const url = `http://127.0.0.1:${port}`;
    const up = () => fetch(`${url}/api/info`, { headers: { Authorization: `Bearer ${token}` } }).then((r) => r.ok, () => false);
    while (!(await up())) {
      if (server.exitCode !== null || Date.now() - started > 20_000) throw new Error("the daemon did not start");
      await Bun.sleep(100);
    }
    const page = Bun.spawn([process.execPath, join(here, "page.tsx"), flow], {
      cwd: join(here, ".."),
      env: { ...process.env, TEST_URL: url, TEST_TOKEN: token, TEST_PROJECT: project, TEST_HOME: home, TEST_SERVER_PORT: String(serverPort) },
      stdout: "pipe", stderr: "pipe",
      timeout: 90_000,
    });
    const [out, err] = await Promise.all([new Response(page.stdout).text(), new Response(page.stderr).text()]);
    code = (await page.exited) || page.exitCode ? 1 : 0;
    if (page.signalCode) code = 1;
    output = out + (code ? err : "");
  } catch (error) {
    output += String(error);
  }
  server.kill();
  await server.exited;
  if (code) output += `\nLast lines of the daemon:\n${readFileSync(log, "utf8").split("\n").slice(-30).join("\n")}`;
  rmSync(root, { recursive: true, force: true });
  console.log(`${code ? "FAIL" : "ok  "} ${flow} (${((Date.now() - started) / 1000).toFixed(1)} s)`);
  if (code || process.env.VERBOSE) console.log(output.replace(/^/gm, "     "));
  return code;
}

const codes = await Promise.all(flows.map(run));
process.exit(codes.some(Boolean) ? 1 : 0);
