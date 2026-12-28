let failed = 0;
export const failures = () => failed;

/** Reports one expectation. `detail` is shown when it does not hold. */
export function check(what: string, holds: boolean, detail: unknown = "") {
  if (!holds) failed++;
  console.log(holds ? `ok   ${what}` : `FAIL ${what}\n     ${detail}`);
}

export const sleep = (ms: number) => new Promise((done) => setTimeout(done, ms));

/** Waits for `find` to give something. Null when that takes too long. */
export async function until<T>(find: () => T | Promise<T>, ms = 15_000): Promise<T | null> {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try {
      const found = await find();
      if (found) return found;
    } catch {
      // Not on the page yet.
    }
    await sleep(40);
  }
  return null;
}

export async function api(path: string, method = "GET", body?: unknown): Promise<any> {
  const init = { method, headers: { "Content-Type": "application/json" }, body: body ? JSON.stringify(body) : undefined };
  return (await fetch(path, init)).json();
}

export const text = () => document.body.textContent ?? "";

type Root = Element | Document | null | undefined;

export const button = (label: string | RegExp, root: Root = document) =>
  [...(root?.querySelectorAll("button") ?? [])].find((b) => {
    const own = b.textContent!.trim();
    return typeof label === "string" ? own === label : label.test(own);
  });

/** Clicks a button as soon as it is there and can be used. */
export async function click(label: string | RegExp, root: () => Root = () => document) {
  const found = await until(() => {
    const b = button(label, root());
    return b && !b.disabled && b;
  });
  if (!found) throw new Error(`no button ${label}`);
  found.click();
}

export const newSession = async (title: string, more: object = { agent_kind: "claude_bridge", command: "native_glibc" }) => {
  const [project] = await api("/api/projects");
  const [worktree] = await api(`/api/projects/${project.id}/worktrees`);
  return api("/api/sessions", "POST", { project_id: project.id, worktree_id: worktree.id, title, ...more });
};

export async function openSession(title: string) {
  const row = await until(() => [...document.querySelectorAll<HTMLElement>("*")].filter((e) => !e.children.length && e.textContent === title).pop());
  if (!row) throw new Error(`no session ${title}`);
  row.click();
  await sleep(300);
}

export const say = (session: { id: string }, prompt: string, more = {}) =>
  api(`/api/sessions/${session.id}/turns`, "POST", { prompt, ...more });
