import { api, button, check, click, newSession, openSession, say, sleep, text, until } from "../helpers";

export default async function ({ sockets }: { sockets: WebSocket[] }) {
  // Installing for real would download an engine.
  const realFetch = window.fetch as any;
  const requests: string[] = [];
  let answer = { status: 202, body: {} as object };
  globalThis.fetch = window.fetch = ((path: string, init: RequestInit = {}) => {
    if (!/\/api\/engines\/.*\/install/.test(path)) return realFetch(path, init);
    requests.push(path);
    return Promise.resolve(new Response(JSON.stringify(answer.body), { status: answer.status }));
  }) as any;
  const log = (line: string, done = false, error: string | null = null) =>
    sockets.filter((s) => s.readyState === 1 && /events/.test(s.url)).pop()!
      .onmessage!({ data: JSON.stringify({ type: "pkg_log", job_id: "x", line, done, error }) } as MessageEvent);

  const item = (title: string) =>
    [...document.querySelectorAll<HTMLElement>(".set-item")].find((e) => e.querySelector(".set-row-title")?.textContent === title);
  const tabs = () => document.querySelector(".settings-tabs");
  const toggle = (title: string) => item(title)!.querySelector<HTMLElement>(".set-row-main")!.click();
  const problem = (title: string) => item(title)?.querySelector(".error-banner")?.textContent ?? "";
  const open = async () => {
    await click("Settings");
    await until(() => document.querySelectorAll(".set-item").length > 5);
  };
  const close = async () => {
    document.querySelector<HTMLElement>('.modal-settings [aria-label="Close"]')!.click();
    await until(() => !document.querySelector(".modal-settings"));
  };

  await open();
  check("there are four tabs", ["Engines", "API keys", "Tools", "System"].every((t) => button(t, tabs())));
  const codex = (await api("/api/engines/status")).find((e: any) => e.id === "codex").name;
  answer = { status: 202, body: { job_id: "x" } };
  await click("Install", () => item(codex));
  check("Install asks once", !!(await until(() => requests.length === 1)) && /codex/.test(requests[0]), requests.join());
  await until(() => /Starting/.test(item(codex)!.textContent!));
  log("Downloading 12 MB");
  check("progress shows with the engine", !!(await until(() => /Downloading 12 MB/.test(item(codex)!.textContent!) && button("Installing…", item(codex)))));
  const others = [...document.querySelectorAll(".set-item")].filter((x) => x !== item(codex)).map((x) => button("Install", x)).filter(Boolean);
  check("other installs wait", others.length > 0 && others.every((b) => b!.disabled));
  await close();
  log("Unpacking");
  await open();
  check("progress survives closing Settings", !!(await until(() => /Unpacking/.test(item(codex)!.textContent!))), item(codex)?.textContent);
  await click("Tools", tabs);
  check("Tools shows the job too", !!(await until(() => /Unpacking/.test(document.querySelector(".modal-settings")!.textContent!))));
  await click("Engines", tabs);
  await until(() => item(codex));
  log("Failed: no space left", true, "no space left");
  toggle(codex);
  check("a failure shows its reason", !!(await until(() => problem(codex) === "no space left")), item(codex)?.textContent);
  answer = { status: 400, body: { error: "refused" } };
  await click("Install", () => item(codex));
  check("a refused install shows its reason", !!(await until(() => /refused/.test(problem(codex)))), item(codex)?.textContent);
  check("Install can be tried again", !!(await until(() => button("Install", item(codex))?.disabled === false)));

  await click("API keys", tabs);
  await until(() => item("DeepSeek"));
  check("a key names its engines", /Works with.*OpenCode/.test(item("DeepSeek")!.textContent!), item("DeepSeek")!.textContent);
  toggle("DeepSeek");
  const input = (await until(() => item("DeepSeek")!.querySelector("input")))!;
  Object.getOwnPropertyDescriptor((window as any).HTMLInputElement.prototype, "value")!.set!.call(input, "sk-test-12345678");
  input.dispatchEvent(new Event("input", { bubbles: true }));
  await sleep(100);
  await click("Save", () => item("DeepSeek"));
  check("a saved key is shortened", !!(await until(() => /sk-t\.\.\.5678/.test(item("DeepSeek")!.textContent!))), item("DeepSeek")!.textContent);
  check("the key itself is not shown", !text().includes("sk-test-12345678") && !JSON.stringify(await api("/api/secrets")).includes("sk-test-12345678"));
  await click("API keys", tabs);
  if (!item("DeepSeek")!.querySelector(".set-body")) toggle("DeepSeek");
  await click("Remove", () => item("DeepSeek"));
  await click(/Tap again/, () => item("DeepSeek"));
  check("a key can be removed", !!(await until(() => /Not set/.test(item("DeepSeek")!.textContent!))), item("DeepSeek")!.textContent);
  await close();

  const session = await newSession("Key session", { agent_kind: "direct_llm", provider: "openrouter", model: "x" });
  await openSession("Key session");
  await say(session, "hello");
  await click("Add API key");
  check("a missing key leads to its setting", !!(await until(() => item("OpenRouter")?.classList.contains("open"))));
}
